//! Your Own AI's own updates: checked on start and every few hours, downloaded
//! in the background, installed at "Restart to update" or on quit.
//!
//! Two signatures stand behind an update. Tauri's updater signature on the
//! file (the release build's key) is checked by the plugin as it downloads.
//! The release manifest, signed by Team Flowsta in the Vault, names the
//! version, the channel and every file's SHA-256, and is checked here with
//! `flowsta-update-check` before anything is downloaded; the download is
//! then checked against it. Both checks are local. The requests are plain
//! GETs of two public files and carry nothing about this install.

use flowsta_update_check::{check, check_file, compare_versions, Installed, Refused, Release, Trust};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

const APP_ID: &str = "com.solar.yourowai";
/// The identities whose signature on a release manifest this build accepts:
/// Team Flowsta, as for the node manifests.
const SIGNERS: &[&str] = &["did:flowsta:uhCAkWuA-Ehm9EVzcsPE2Wo_vpc9ImljHN8NMMEXpbtG5BdooOV9a"];
const RELEASES: &str = "https://github.com/WeAreFlowsta/Your-Own-AI/releases";
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(90);
const CHECK_EVERY: Duration = Duration::from_secs(4 * 60 * 60);

/// The channels this copy follows, decided by what was installed, not by a
/// setting: a beta (a pre-release version, installed by hand) follows the
/// betas and takes the stable release when it comes; a stable copy sees
/// stable releases only.
fn channels_for(version: &str) -> &'static [&'static str] {
    if version.contains('-') {
        &["beta", "stable"]
    } else {
        &["stable"]
    }
}

/// Where a channel's two files live: one fixed pre-release per channel,
/// whose two files each release of that channel replaces, so no release page
/// carries them (the page people download from shows the installers).
fn channel_base(channel: &str) -> String {
    if channel == "beta" {
        format!("{RELEASES}/download/yoai-beta")
    } else {
        format!("{RELEASES}/download/yoai-stable")
    }
}

pub(crate) fn latest_json_url(channel: &str) -> String {
    format!("{}/latest.json", channel_base(channel))
}

pub(crate) fn manifest_url(channel: &str) -> String {
    format!("{}/release-manifest.json", channel_base(channel))
}

/// This build's platform, in the Tauri updater's names.
fn platform() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Some("darwin-aarch64"),
        ("macos", "x86_64") => Some("darwin-x86_64"),
        ("windows", "x86_64") => Some("windows-x86_64"),
        ("linux", "x86_64") => Some("linux-x86_64"),
        _ => None,
    }
}

/// The package this copy was installed from: an update replaces it with the
/// same kind. None for a copy run from a build folder (no updates).
fn kind() -> Option<&'static str> {
    use tauri::utils::config::BundleType as B;
    match tauri::utils::platform::bundle_type()? {
        B::App => Some("app-tarball"),
        B::Nsis => Some("nsis"),
        B::Msi => Some("msi"),
        B::Deb => Some("deb"),
        B::Rpm => Some("rpm"),
        _ => None,
    }
}

/// What the updater keeps on disk: the person's choice, the newest
/// manifest sequence accepted per channel (no replay of an older one), the
/// rollout ticket (a number made once, never sent), and the version this
/// copy was updated from (said once after the restart).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct Saved {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    auto: Option<bool>,
    #[serde(default)]
    last_sequence: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rollout_ticket: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updated_from: Option<UpdatedFrom>,
    /// An update put in place on an image-based system (see `image_based`):
    /// it takes effect when the computer next starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    awaits_restart: Option<AwaitsRestart>,
}

/// The version that waits for the computer's restart, and the start of the
/// computer it was installed in (`boot_id`): another start with this copy
/// still the old one means the install did not hold, and it is offered again.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct AwaitsRestart {
    version: String,
    boot: String,
}

/// An image-based Linux (Fedora Silverblue, Kinoite, Bazzite and the like):
/// the system is read-only and a package is layered onto the next start's
/// image with `rpm-ostree`. `rpm -U` can never install there ("can't create
/// transaction lock ... Read-only file system"; a field report, 2026-12-22,
/// then run on Fedora CoreOS 45 by `.github/workflows/linux-package-smoke.yml`).
fn image_based() -> bool {
    cfg!(target_os = "linux") && Path::new("/run/ostree-booted").exists()
}

/// This start of the computer, as the kernel names it; empty when it
/// cannot be read.
fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").map(|s| s.trim().to_string()).unwrap_or_default()
}

/// What to do about an update that was put in place for the computer's
/// next start: `Done` (this copy IS that version: forget it), `Waiting`
/// (the computer has not been restarted since), `DidNotHold` (it has, and
/// this copy is still the old one: offer the update again).
#[derive(Debug, PartialEq)]
enum Restart {
    Done,
    Waiting,
    DidNotHold,
}

fn restart_state(awaits: &AwaitsRestart, running: &str, boot: &str) -> Restart {
    if awaits.version == running {
        Restart::Done
    } else if !boot.is_empty() && awaits.boot == boot {
        Restart::Waiting
    } else {
        Restart::DidNotHold
    }
}

fn restart_notice(version: &str) -> String {
    format!("Your Own AI {version} is installed. Restart your computer to finish.")
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct UpdatedFrom {
    pub version: String,
    pub to: String,
    pub notes_url: String,
}

impl Saved {
    fn auto(&self) -> bool {
        self.auto.unwrap_or(true)
    }
}

/// The updater's state: one per install, in the device's own folder (every
/// profile on it is the same installed app).
fn updates_path(device_root: &Path) -> std::path::PathBuf {
    device_root.join("updates.json")
}

fn load(data_dir: &Path) -> Saved {
    std::fs::read(updates_path(data_dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(data_dir: &Path, saved: &Saved) {
    let path = updates_path(data_dir);
    match serde_json::to_vec_pretty(saved) {
        Ok(bytes) => {
            if let Err(e) = std::fs::write(&path, bytes) {
                log::warn!("[update] {} not written: {}", path.display(), e);
            }
        }
        Err(e) => log::warn!("[update] state not serialized: {}", e),
    }
}

/// The rollout ticket, made on first use and kept.
fn ticket(data_dir: &Path, saved: &mut Saved) -> u8 {
    if let Some(t) = saved.rollout_ticket {
        return t;
    }
    let t = rand::random::<u8>() % 100;
    saved.rollout_ticket = Some(t);
    save(data_dir, saved);
    t
}

/// An update downloaded and checked, waiting for "Restart to update" or quit.
struct Ready {
    update: tauri_plugin_updater::Update,
    bytes: Vec<u8>,
    version: String,
    notes_url: String,
    changes_line: bool,
    channel: String,
    sequence: u64,
}

static READY: Mutex<Option<Ready>> = Mutex::new(None);
/// The update is kept but its parts are still being fetched: the restart is
/// not offered yet.
static PARTS_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// How long the restart waits for the new version's parts.
const PARTS_WAIT: Duration = Duration::from_secs(10 * 60);
/// Something the person should know that the updater cannot do for them
/// (install another version first, an MSI install).
static NOTICE: Mutex<Option<String>> = Mutex::new(None);
/// The newest release found while automatic updates are off: said in
/// Settings, beside the switch, and never downloaded.
static OUT_WHILE_OFF: Mutex<Option<String>> = Mutex::new(None);

/// A newer release this copy has seen and not downloaded yet: the download
/// waits for the computer (a metered connection, memory short).
static WAITING: Mutex<Option<WaitingInfo>> = Mutex::new(None);
/// Set by "Download now": somebody is waiting on the download, so it starts.
static DOWNLOAD_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct WaitingInfo {
    pub version: String,
    /// What the download waits for, in the machine check's words.
    pub why: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct UpdateStatus {
    pub auto: bool,
    /// The channel this copy follows first (beta for a beta install).
    pub channel: String,
    pub version: String,
    /// A downloaded, checked update waiting for a restart.
    pub ready: Option<ReadyInfo>,
    /// A newer release whose download waits for the computer.
    pub waiting: Option<WaitingInfo>,
    pub notice: Option<String>,
    /// A newer version that is out while automatic updates are off (never
    /// set while they are on): Settings says so beside the switch.
    pub out_while_off: Option<String>,
    /// Set once after an update: what this copy was updated from.
    pub updated: Option<UpdatedFrom>,
    /// Whether this copy can update itself (installed from a package).
    pub can_update: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ReadyInfo {
    pub version: String,
    pub notes_url: String,
    pub changes_line: bool,
    /// Whether installing it asks for the computer's password (Linux).
    pub asks_password: bool,
    /// Whether it takes effect at the computer's next start, with the app
    /// left open meanwhile (an image-based Linux).
    pub at_computer_restart: bool,
}

impl ReadyInfo {
    fn of(r: &Ready) -> Self {
        ReadyInfo { version: r.version.clone(), notes_url: r.notes_url.clone(), changes_line: r.changes_line, asks_password: INSTALLS_FIRST, at_computer_restart: kind() == Some("rpm") && image_based() }
    }
}

/// Linux installs a waiting update before the conductors stop: its password
/// prompt can be cancelled, and a cancel then leaves Your Own AI as it was.
/// Windows cannot replace files in use, so there (and on macOS, where
/// nothing asks) the conductors stop first.
const INSTALLS_FIRST: bool = cfg!(target_os = "linux");

/// A channel's release manifest; None when there is none yet, or offline.
async fn fetch_manifest(client: &reqwest::Client, channel: &str) -> Option<Vec<u8>> {
    match client.get(manifest_url(channel)).send().await {
        Ok(r) if r.status().is_success() => match r.bytes().await {
            Ok(b) => Some(b.to_vec()),
            Err(e) => {
                log::info!("[update] the {} manifest was not read: {}", channel, e);
                None
            }
        },
        Ok(r) => {
            log::debug!("[update] no {} manifest ({})", channel, r.status());
            None
        }
        Err(e) => {
            log::debug!("[update] the {} manifest was not fetched: {}", channel, e);
            None
        }
    }
}

/// Check once: the manifests, then (only if one passes) the download. Says
/// what it found in one line, so every check shows in the log (field logs
/// could not tell a quiet updater from one that never ran): Ok for the
/// info level, Err for warn (it found something that did not verify).
async fn check_once(app: &tauri::AppHandle, data_dir: &Path) -> Result<String, String> {
    let mut saved = load(data_dir);
    // Off means nothing is downloaded or installed. The check itself still
    // runs (two public files, read without saying anything about this
    // copy), so Settings can say that a newer version is out.
    let auto = saved.auto();
    if READY.lock().unwrap().is_some() {
        return Ok("an update is already waiting to install".into());
    }
    if let Some(awaits) = saved.awaits_restart.clone() {
        match restart_state(&awaits, env!("CARGO_PKG_VERSION"), &boot_id()) {
            Restart::Waiting => {
                *NOTICE.lock().unwrap() = Some(restart_notice(&awaits.version));
                return Ok(format!("{} is installed and takes effect when the computer restarts", awaits.version));
            }
            Restart::Done => {
                saved.awaits_restart = None;
                save(data_dir, &saved);
            }
            Restart::DidNotHold => {
                log::warn!("[update] {} was installed for the computer's next start, the computer has started since, and this is still {}: offered again", awaits.version, env!("CARGO_PKG_VERSION"));
                saved.awaits_restart = None;
                saved.updated_from = None;
                save(data_dir, &saved);
            }
        }
    }
    let Some(platform) = platform() else {
        return Ok("not checked: there are no release packages for this platform".into());
    };
    let Some(kind) = kind() else {
        return Ok("not checked: this copy was not installed from a release package".into());
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("not checked: no HTTP client: {}", e))?;
    let rollout_ticket = ticket(data_dir, &mut saved);
    let version = env!("CARGO_PKG_VERSION");
    let channels = channels_for(version);
    // The newest release any of this copy's channels offers.
    let mut best: Option<(&str, Release)> = None;
    let (mut read, mut verified, mut rolling_out) = (0, 0, false);
    let mut install_first = None;
    for &channel in channels {
        let Some(manifest) = fetch_manifest(&client, channel).await else {
            continue;
        };
        read += 1;
        let installed = Installed { version, last_sequence: saved.last_sequence.get(channel).copied(), rollout_ticket };
        match check(&manifest, &Trust { app: APP_ID, channel, signers: SIGNERS }, &installed) {
            Ok(r) => {
                verified += 1;
                if best.as_ref().map_or(true, |(_, b)| compare_versions(&r.version, &b.version) == std::cmp::Ordering::Greater) {
                    best = Some((channel, r));
                }
            }
            Err(Refused::NotNewer { .. }) | Err(Refused::Replayed { .. }) => verified += 1,
            Err(Refused::NotYet { .. }) => {
                verified += 1;
                rolling_out = true;
            }
            Err(Refused::InstallFirst(first)) => {
                verified += 1;
                install_first = Some(first.clone());
                *NOTICE.lock().unwrap() = Some(format!("A newer Your Own AI is out, and it updates from {first} or later. Install {first} from the Your Own AI releases page first; this copy then updates itself again."));
            }
            Err(e) => log::warn!("[update] the {} manifest was refused: {}", channel, e),
        }
    }
    let Some((channel, release)) = best else {
        *OUT_WHILE_OFF.lock().unwrap() = None;
        let on = channels.join(", ");
        return if let Some(first) = install_first {
            Ok(format!("a newer release updates only from {} or later: install that one first", first))
        } else if read == 0 {
            Ok(format!("no release manifest could be read ({}): offline, or none published yet", on))
        } else if verified == 0 {
            Err(format!("no release manifest verified ({}): nothing to install", on))
        } else if rolling_out {
            Ok(format!("up to date for now ({}; {}): a newer release is rolling out and reaches this copy later", version, on))
        } else {
            Ok(format!("up to date ({}; {})", version, on))
        };
    };
    if !auto {
        *OUT_WHILE_OFF.lock().unwrap() = Some(release.version.to_string());
        return Ok(format!("{} is out; automatic updates are off, so it is not downloaded", release.version));
    }
    *OUT_WHILE_OFF.lock().unwrap() = None;
    let channel = channel.to_string();
    let Some(file) = release.file(platform, kind).cloned() else {
        return Ok(format!("{} {} has no {} for {}", APP_ID, release.version, kind, platform));
    };
    if kind == "msi" {
        // An MSI install is managed by whoever deployed it: say so, never replace it.
        *NOTICE.lock().unwrap() = Some(format!("Your Own AI {} is out. This copy was installed with the Windows Installer (MSI), so it does not update itself: get it from the Your Own AI releases page.", release.version));
        return Ok(format!("{} is out; an MSI install does not update itself", release.version));
    }
    let endpoint = url::Url::parse(&latest_json_url(&channel)).map_err(|e| format!("bad endpoint: {}", e))?;
    let updater = match app.updater_builder().endpoints(vec![endpoint]).and_then(|b| b.build()) {
        Ok(updater) => updater,
        Err(e) => {
            // A newer release is out and this copy cannot fetch it: say so,
            // as an MSI install does, so the person is not left waiting.
            *NOTICE.lock().unwrap() = Some(format!("Your Own AI {} is out. This copy cannot update itself on this computer: get it from the Your Own AI releases page.", release.version));
            return Err(format!("the updater did not start: {}", e));
        }
    };
    let update = match updater.check().await {
        Ok(Some(u)) => u,
        Ok(None) => return Err(format!("the signed manifest offers {} but the {} version file nothing newer", release.version, channel)),
        Err(e) => return Ok(format!("the {} version file was not read: {}", channel, e)),
    };
    if update.version != release.version {
        return Err(format!("the version file names {} but the signed manifest {}: not downloaded", update.version, release.version));
    }
    // A download nobody is waiting on (machine.rs): light work on an
    // unmetered connection, on mains power or on battery (it waits only while
    // memory is short); heavy work on a metered one (it waits for mains power,
    // the person away and a calm computer).
    DOWNLOAD_NOW.store(false, std::sync::atomic::Ordering::Relaxed);
    let mut said_waiting: Option<String> = None;
    'wait: loop {
        let work = download_class(crate::machine::reading().as_ref());
        if crate::machine::may_run(work, UPDATE_DOWNLOAD_JOB) {
            break;
        }
        // Say which version is out and what its download waits for, in the
        // log and where updates are shown, each time the reason changes.
        let why = crate::machine::held_reason(UPDATE_DOWNLOAD_JOB).unwrap_or("the computer").to_string();
        if said_waiting.as_deref() != Some(why.as_str()) {
            log::info!("[update] {} {} is out; its download waits: {}", APP_ID, release.version, why);
            let info = WaitingInfo { version: release.version.clone(), why: why.clone() };
            *WAITING.lock().unwrap() = Some(info.clone());
            let _ = app.emit("update-waiting", Some(info));
            said_waiting = Some(why);
        }
        for _ in 0..60 {
            if DOWNLOAD_NOW.swap(false, std::sync::atomic::Ordering::Relaxed) {
                log::info!("[update] downloading now, as asked");
                crate::machine::done(UPDATE_DOWNLOAD_JOB);
                break 'wait;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
    if WAITING.lock().unwrap().take().is_some() {
        let _ = app.emit("update-waiting", Option::<WaitingInfo>::None);
    }
    log::info!("[update] downloading {} {} ({} bytes)", APP_ID, release.version, file.size);
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| format!("the download failed or its updater signature did not verify: {}", e))?;
    check_file(&file, &bytes).map_err(|e| format!("the download is not the file the manifest names: {}", e))?;
    let parts = release.parts.clone();
    let said = format!("{} ready: installs at \"Restart to update\"{}", release.version, if INSTALLS_FIRST { "" } else { " or on quit" });
    let ready = Ready {
        update,
        bytes,
        version: release.version,
        notes_url: release.notes_url,
        changes_line: release.changes_line,
        channel,
        sequence: release.sequence,
    };
    let info = ReadyInfo::of(&ready);
    // The parts the new version needs (its NVIDIA engine, its Projects
    // helper), for someone who has them: fetched now, so the new version
    // starts complete. The update is kept from this moment (a quit installs
    // it), and the restart is offered when the parts are in place, or after
    // `PARTS_WAIT` if they are slow: the fetch then carries on by itself and
    // the new version finishes whatever is missing at its first start.
    PARTS_PENDING.store(!parts.is_empty(), std::sync::atomic::Ordering::SeqCst);
    *READY.lock().unwrap() = Some(ready);
    if !parts.is_empty() {
        let fetch_app = app.clone();
        let fetch = tauri::async_runtime::spawn(async move { crate::parts::fetch_ahead(&fetch_app, &parts).await });
        match tokio::time::timeout(PARTS_WAIT, fetch).await {
            Ok(Ok(n)) if n > 0 => log::info!("[update] {} part(s) of the new version are in place", n),
            Ok(_) => {}
            Err(_) => log::info!("[update] the new version's parts are still downloading after {} min: the restart is offered now", PARTS_WAIT.as_secs() / 60),
        }
        PARTS_PENDING.store(false, std::sync::atomic::Ordering::SeqCst);
    }
    let _ = app.emit("update-ready", info);
    Ok(said)
}

/// The machine check's name for the download.
const UPDATE_DOWNLOAD_JOB: &str = "update download";

/// "Download now": the waiting download starts at once. False when no
/// download is waiting.
#[tauri::command]
pub fn download_update_now() -> bool {
    let waiting = WAITING.lock().unwrap().is_some();
    if waiting {
        DOWNLOAD_NOW.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    waiting
}

/// How the machine check weighs the update download: light work on an
/// unmetered connection, whether on mains power or on battery (the file is
/// small next to what a battery holds), heavy work on a metered one, where
/// the download can cost the person money.
fn download_class(r: Option<&crate::machine::Reading>) -> crate::machine::Work {
    if r.is_some_and(|r| r.metered) {
        crate::machine::Work::Heavy
    } else {
        crate::machine::Work::Light
    }
}

/// Check on start and every few hours, while this run of Your Own AI lasts.
pub fn spawn(app: tauri::AppHandle, data_dir: std::path::PathBuf) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_AFTER).await;
        loop {
            match check_once(&app, &data_dir).await {
                Ok(said) => log::info!("[update] checked: {}", said),
                Err(said) => log::warn!("[update] checked: {}", said),
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

/// Install the waiting update; returns whether one was installed. The
/// sequence and the "updated from" line are kept first, and put back with
/// the update if the install fails, so the same update is offered again.
/// The conductors stop cleanly (which protects the databases) before the
/// install or, on Linux, after it (`INSTALLS_FIRST`). `stage` hears each
/// step as it starts: "password" or "installing", then "restarting".
pub fn install_ready(app: &tauri::AppHandle, data_dir: &Path, stage: &dyn Fn(&str)) -> Result<bool, String> {
    let Some(ready) = READY.lock().unwrap().take() else {
        return Ok(false);
    };
    let before = load(data_dir);
    let mut saved = before.clone();
    saved.last_sequence.insert(ready.channel.clone(), ready.sequence);
    saved.updated_from = Some(UpdatedFrom { version: env!("CARGO_PKG_VERSION").into(), to: ready.version.clone(), notes_url: ready.notes_url.clone() });
    save(data_dir, &saved);
    if INSTALLS_FIRST {
        stage("password");
    } else {
        stage("installing");
        stop_conductors(app);
    }
    log::info!("[update] installing {}{}", ready.version, if ready.changes_line { " (it moves the data to another Holochain line on its first start)" } else { "" });
    if kind() == Some("rpm") && image_based() {
        // Layered onto the next start's image: this copy keeps running, so
        // nothing is stopped and nothing restarts. The update is not
        // offered again meanwhile (`check_once`).
        return match install_package(&ready.bytes, layered_args, "rpm-ostree") {
            Ok(()) => {
                log::info!("[update] {} is layered with rpm-ostree: it takes effect when the computer restarts", ready.version);
                // The release's sequence is not kept yet: this copy has
                // not become that version, and if the install does not
                // hold the same release must be taken up again.
                let mut kept = before.clone();
                kept.updated_from = saved.updated_from.clone();
                kept.awaits_restart = Some(AwaitsRestart { version: ready.version.clone(), boot: boot_id() });
                save(data_dir, &kept);
                *NOTICE.lock().unwrap() = Some(restart_notice(&ready.version));
                Ok(false)
            }
            Err(e) => {
                save(data_dir, &before);
                *READY.lock().unwrap() = Some(ready);
                Err(format!("the update did not install: {}", match e {
                    RpmInstall::NoPkexec => "this system has no pkexec to ask for the password with".to_string(),
                    RpmInstall::Refused(why) => why,
                }))
            }
        };
    }
    let installed = match kind() {
        // An rpm goes in by our own step (see `install_rpm`); when the
        // system has no pkexec, the library's own ways of asking remain.
        Some("rpm") => match install_rpm(&ready.bytes) {
            Err(RpmInstall::NoPkexec) => ready.update.install(&ready.bytes).map_err(|e| e.to_string()),
            Err(RpmInstall::Refused(why)) => Err(why),
            Ok(()) => Ok(()),
        },
        _ => ready.update.install(&ready.bytes).map_err(|e| e.to_string()),
    };
    if let Err(e) = installed {
        save(data_dir, &before);
        *READY.lock().unwrap() = Some(ready);
        return Err(format!("the update did not install: {e}"));
    }
    stage("restarting");
    if INSTALLS_FIRST {
        stop_conductors(app);
    }
    Ok(true)
}

/// Why our own rpm step did not install.
#[derive(Debug, PartialEq)]
enum RpmInstall {
    /// No pkexec on this system: nothing was asked, nothing was tried.
    NoPkexec,
    /// It ran and the package was not installed; the words say why.
    Refused(String),
}

/// What is handed to pkexec for an rpm. `--nosignature`: RPM 6 (Fedora 45)
/// refuses a package that carries no signature ("does not verify: no
/// signature"), and so every update failed there with the library's plain
/// `rpm -U` (field report 2026-12-22). The package's own digests are still
/// checked by rpm, and these bytes were already checked against the signed
/// release manifest and the updater's signature before this point.
/// `.github/workflows/linux-package-smoke.yml` runs the same arguments.
// `--oldpackage`: which version is newer was decided from the signed
// release list before the file was fetched. rpm's own ranking must not
// overrule it: betas up to 0.9.8-beta.1 carried a version rpm ranks above
// their own stable ("0.9.8-beta.1" against "0.9.8"), and a beta written
// the right way ("0.9.8~beta.2") ranks below those.
fn rpm_args(package: &Path) -> Vec<std::ffi::OsString> {
    vec!["rpm".into(), "-U".into(), "--nosignature".into(), "--oldpackage".into(), package.as_os_str().to_owned()]
}

/// The app's package as the system's package list names it.
const PACKAGE_NAME: &str = "your-own-ai";

/// What is handed to pkexec on an image-based system: the layered copy of
/// the app goes and the new package takes its place, in one step (a plain
/// `rpm-ostree install` of a newer file answers "is already layered").
/// `.github/workflows/linux-package-smoke.yml` runs the same arguments.
fn layered_args(package: &Path) -> Vec<std::ffi::OsString> {
    vec!["rpm-ostree".into(), "install".into(), "-y".into(), format!("--uninstall={PACKAGE_NAME}").into(), package.as_os_str().to_owned()]
}

/// Why pkexec's run of rpm ended without an install, in words for the log.
/// pkexec itself answers 126 when the password dialog is dismissed and 127
/// when the person is not allowed; anything else is rpm's own answer, whose
/// last line says what it refused.
fn rpm_refusal(code: Option<i32>, stderr: &str) -> String {
    refusal("rpm", code, stderr)
}

/// The same for any package tool run through pkexec.
fn refusal(tool: &str, code: Option<i32>, stderr: &str) -> String {
    let last = stderr.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("");
    match code {
        Some(126) => "the password was not given".into(),
        Some(127) => format!("the system did not allow the install{}", if last.is_empty() { String::new() } else { format!(" ({last})") }),
        _ if last.is_empty() => format!("{tool} ended with {}", code.map_or("no status".to_string(), |c| format!("status {c}"))),
        _ => format!("{tool} refused the package: {last}"),
    }
}

/// Install an rpm update: the package is written beside nothing else in a
/// folder of its own and given to `pkexec rpm` (the system's password
/// dialog). Takes the place of the updater library's step for rpm only.
fn install_rpm(bytes: &[u8]) -> Result<(), RpmInstall> {
    install_package(bytes, rpm_args, "rpm")
}

/// The package written to a folder of its own and handed, with `args`, to
/// pkexec.
fn install_package(bytes: &[u8], args: fn(&Path) -> Vec<std::ffi::OsString>, tool: &str) -> Result<(), RpmInstall> {
    // A new folder each time: `create_dir` fails on a name that exists, so
    // nothing already there (a link left by another program) is written into.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("yourowai_rpm_update_{}_{stamp}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| RpmInstall::Refused(format!("no folder to put the package in: {e}")))?;
    let package = dir.join("package.rpm");
    let ran = std::fs::write(&package, bytes)
        .map_err(|e| RpmInstall::Refused(format!("the package could not be written: {e}")))
        .and_then(|()| match std::process::Command::new("pkexec").args(args(&package)).output() {
            Ok(out) if out.status.success() => Ok(()),
            Ok(out) => Err(RpmInstall::Refused(refusal(tool, out.status.code(), &String::from_utf8_lossy(&out.stderr)))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(RpmInstall::NoPkexec),
            Err(e) => Err(RpmInstall::Refused(format!("pkexec did not start: {e}"))),
        });
    let _ = std::fs::remove_dir_all(&dir);
    ran
}

/// Everything the app runs stops: the engines and agents, then the
/// conductors (each asked and given its grace).
fn stop_conductors(app: &tauri::AppHandle) {
    crate::stop_everything(app);
}

/// On quit: install a waiting update where that needs no one (Windows,
/// macOS). Linux asks for a password, so it installs at the button or the
/// next start's prompt instead.
pub fn install_on_quit(app: &tauri::AppHandle, data_dir: &Path) {
    if cfg!(target_os = "linux") {
        return;
    }
    if let Err(e) = install_ready(app, data_dir, &|_| {}) {
        log::warn!("[update] {}", e);
    }
}

/// The version to name in Settings: only while automatic updates are off.
fn out_while_off(auto: bool, found: Option<String>) -> Option<String> {
    if auto { None } else { found }
}

fn status_of(data_dir: &Path) -> UpdateStatus {
    let saved = load(data_dir);
    let updated = saved.updated_from.clone().filter(|u| u.to == env!("CARGO_PKG_VERSION"));
    UpdateStatus {
        auto: saved.auto(),
        channel: channels_for(env!("CARGO_PKG_VERSION"))[0].into(),
        version: env!("CARGO_PKG_VERSION").into(),
        ready: READY.lock().unwrap().as_ref().filter(|_| !PARTS_PENDING.load(std::sync::atomic::Ordering::SeqCst)).map(ReadyInfo::of),
        waiting: WAITING.lock().unwrap().clone(),
        notice: NOTICE.lock().unwrap().clone(),
        out_while_off: out_while_off(saved.auto(), OUT_WHILE_OFF.lock().unwrap().clone()),
        updated,
        can_update: platform().is_some() && matches!(kind(), Some(k) if k != "msi"),
    }
}

/// The updater's folder: the device's own (every profile on it is the same
/// installed app).
fn device_root(app: &tauri::AppHandle) -> std::path::PathBuf {
    crate::profile::device_root(app).unwrap_or_else(|_| std::env::temp_dir())
}

#[tauri::command]
pub fn update_status(app: tauri::AppHandle) -> UpdateStatus {
    status_of(&device_root(&app))
}

/// The person's choice: automatic updates on or off.
#[tauri::command]
pub fn set_update_prefs(app: tauri::AppHandle, auto: bool) -> UpdateStatus {
    let data_dir = device_root(&app);
    let mut saved = load(&data_dir);
    saved.auto = Some(auto);
    save(&data_dir, &saved);
    if !auto {
        // Off: nothing is downloaded from here on (the check goes on and
        // only says what is out); a download already waiting is dropped.
        *READY.lock().unwrap() = None;
    }
    status_of(&data_dir)
}

/// After the "updated" line has been seen.
#[tauri::command]
pub fn dismiss_updated(app: tauri::AppHandle) {
    let data_dir = device_root(&app);
    let mut saved = load(&data_dir);
    if saved.updated_from.take().is_some() {
        save(&data_dir, &saved);
    }
}

/// How long "Restart to update" waits for the Vault backup before it: a
/// long-used profile's backup takes minutes, and one already running when
/// the button is pressed is waited for too.
const BACKUP_BEFORE_INSTALL: Duration = Duration::from_secs(15 * 60);

/// A complete backup pass this recent, with nothing written since it
/// started, is not repeated before the install.
const BACKUP_IS_CURRENT_FOR: Duration = Duration::from_secs(10 * 60);

/// A complete backup with nothing written on this computer since counts for
/// this long, also across restarts of the app. A week, not for ever: what
/// only another device wrote is listed by a pass here too.
const BACKUP_IS_SETTLED_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// "Restart to update". The install runs off the main thread, so the window
/// keeps drawing (and says each step, as `update-stage`) while the
/// conductors stop and the package installs.
#[tauri::command]
pub async fn restart_to_update(app: tauri::AppHandle, without_backup: Option<bool>) -> Result<(), String> {
    // A Vault backup first, for a person who uses the Vault: without the
    // Vault it ends at once (no app needs the Vault to update). A backup
    // already running is waited for, then ours runs: the install stops the
    // conductors, and a backup cut off there fails its reads and leaves no
    // backup of this moment. Bounded, so a backup that hangs never blocks
    // an update for good.
    // A debug build's live test (e2e/locked-live.sh) runs the backup step
    // alone: no update is waiting there, and nothing is installed.
    let backup_only = cfg!(debug_assertions) && std::env::var_os("YOAI_TEST_UPDATE_BACKUP_ONLY").is_some();
    if backup_only || READY.lock().unwrap().is_some() {
        let _ = app.emit("update-stage", "backup");
        let backup = async {
            let mut waited_for_another = false;
            loop {
                // A pass that finished moments ago with nothing written
                // since IS the backup of this moment: a second one would
                // read every conversation again to write nothing. That
                // includes the pass this loop just waited for.
                if let Some(age) = crate::vault_escrow::current_backup_age_secs(BACKUP_IS_CURRENT_FOR.as_secs()) {
                    log::info!("[update] the Vault backup is current (a pass finished {age} s ago and nothing was written since): not repeated");
                    break Ok(serde_json::json!({ "current": true }));
                }
                // Nothing written on this computer since the last complete
                // backup, whenever that was: the Vault holds this moment.
                if let Some(age) = crate::vault_escrow::settled_backup_age_secs(&app, BACKUP_IS_SETTLED_FOR.as_secs()) {
                    log::info!("[update] the Vault backup is complete (a pass finished {} min ago and nothing was written on this computer since): not repeated", age / 60);
                    break Ok(serde_json::json!({ "current": true }));
                }
                // The person's own moment: the manifest's ten-minute hold
                // does not apply (unchanged objects are still not rewritten).
                match crate::vault_escrow::write_full_backup_with(&app, true).await {
                    Err(e) if e == "backup_in_progress" => {
                        if !waited_for_another {
                            waited_for_another = true;
                            log::info!("[update] a Vault backup is running: the install waits for it");
                            let _ = app.emit("update-stage", "backup-running");
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                    other => break other,
                }
            }
        };
        match tokio::time::timeout(BACKUP_BEFORE_INSTALL, backup).await {
            Ok(Ok(v)) if v.get("current").is_some() => {}
            Ok(Ok(_)) => log::info!("[update] backed up to the Vault before the install"),
            // A person who backs up to the Vault is never updated without
            // their backup and without a word: the Vault is locked (and not
            // syncing, or from before it took backups locked) or not
            // running. They unlock or open it and ask again, or say to go
            // on without one.
            Ok(Err(e)) if (e == "vault_locked" || e == "vault_unavailable") && !without_backup.unwrap_or(false) => {
                log::info!("[update] not installed yet: no Vault backup could be made ({e}), and the person has not said to go on without one");
                return Err(format!("no_backup:{e}"));
            }
            Ok(Err(e)) => log::info!("[update] no Vault backup before the install ({e}){}", if without_backup.unwrap_or(false) { ": the person said to go on without one" } else { "" }),
            Err(_) => log::warn!("[update] the Vault backup took over {} min: installing without waiting for it", BACKUP_BEFORE_INSTALL.as_secs() / 60),
        }
    }
    if backup_only {
        // The same test build can make the install itself fail, so the
        // notice's words for that are seen without stopping a conductor
        // (e2e/specs/locked/vault-closed.e2e.ts).
        if std::env::var_os("YOAI_TEST_UPDATE_INSTALL_FAILS").is_some() {
            log::warn!("[update] the install failed (the test build was asked to fail it)");
            return Err("the install failed (the test build was asked to fail it)".into());
        }
        return Ok(());
    }
    let data_dir = device_root(&app);
    let worker = app.clone();
    let installed = tauri::async_runtime::spawn_blocking(move || {
        install_ready(&worker, &data_dir, &|stage| {
            let _ = worker.emit("update-stage", stage);
        })
    })
    .await
    .map_err(|e| format!("the install did not run: {e}"))?;
    match installed {
        Ok(true) => app.restart(),
        Ok(false) => Ok(()),
        Err(e) => {
            log::warn!("[update] {}", e);
            if !INSTALLS_FIRST {
                // The conductors stopped before the install: a restart brings
                // them back, and the update downloads again at its next check.
                app.restart();
            }
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's lookup of the app's own file is ours (vendor/README.md): with
    /// the published one, a copy on a Windows drive the system does not list
    /// never updates. A Tauri update that moves to another version would
    /// leave the copy unused without a word.
    #[test]
    fn the_app_is_built_with_our_copy_of_the_lookup_of_its_own_file() {
        let lock = include_str!("../Cargo.lock").replace("\r\n", "\n");
        let entries: Vec<&str> = lock.split("[[package]]").filter(|p| p.contains("name = \"tauri-utils\"\n")).collect();
        assert_eq!(entries.len(), 1, "more than one tauri-utils: some of Tauri does not use our copy");
        assert!(!entries[0].contains("source = "), "tauri-utils comes from the registry again: see src-tauri/vendor/README.md");
    }

    #[test]
    fn an_rpm_update_is_installed_without_the_signature_check_rpm_6_fails_it_on() {
        let args = rpm_args(Path::new("/tmp/x/package.rpm"));
        let said: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(said, ["rpm", "-U", "--nosignature", "--oldpackage", "/tmp/x/package.rpm"]);
    }

    #[test]
    fn on_an_image_based_system_the_layered_copy_is_replaced_in_one_step() {
        let said: Vec<String> = layered_args(Path::new("/tmp/x/package.rpm")).iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(said, ["rpm-ostree", "install", "-y", "--uninstall=your-own-ai", "/tmp/x/package.rpm"]);
        assert_eq!(
            refusal("rpm-ostree", Some(1), "error: Updating deployment: GDBus.Error: not allowed for user\n"),
            "rpm-ostree refused the package: error: Updating deployment: GDBus.Error: not allowed for user"
        );
    }

    #[test]
    fn an_update_layered_for_the_next_start_waits_for_it_and_is_offered_again_if_it_did_not_hold() {
        let awaits = AwaitsRestart { version: "0.9.8".into(), boot: "boot-a".into() };
        // The computer has not been restarted: say so, offer nothing.
        assert_eq!(restart_state(&awaits, "0.9.7", "boot-a"), Restart::Waiting);
        // Restarted, and this copy is the new one: done.
        assert_eq!(restart_state(&awaits, "0.9.8", "boot-b"), Restart::Done);
        assert_eq!(restart_state(&awaits, "0.9.8", "boot-a"), Restart::Done);
        // Restarted, and this copy is still the old one: it did not hold.
        assert_eq!(restart_state(&awaits, "0.9.7", "boot-b"), Restart::DidNotHold);
        // A start that cannot be told apart is never read as "waiting" for good.
        assert_eq!(restart_state(&awaits, "0.9.7", ""), Restart::DidNotHold);
        assert_eq!(restart_notice("0.9.8"), "Your Own AI 0.9.8 is installed. Restart your computer to finish.");
        // The marker survives a save and an older file reads without it.
        let saved = Saved { awaits_restart: Some(awaits.clone()), ..Default::default() };
        let back: Saved = serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(back.awaits_restart, Some(awaits));
        assert_eq!(serde_json::from_str::<Saved>("{}").unwrap().awaits_restart, None);
    }

    #[test]
    fn a_failed_rpm_install_says_why_in_the_log() {
        assert_eq!(rpm_refusal(Some(126), "Error executing command as another user: Request dismissed\n"), "the password was not given");
        assert_eq!(
            rpm_refusal(Some(1), "\tpackage your-own-ai-0:0.9.7-1.x86_64 does not verify: no signature\n\n"),
            "rpm refused the package: package your-own-ai-0:0.9.7-1.x86_64 does not verify: no signature"
        );
        assert_eq!(rpm_refusal(Some(127), ""), "the system did not allow the install");
        assert_eq!(rpm_refusal(Some(1), ""), "rpm ended with status 1");
        assert_eq!(rpm_refusal(None, ""), "rpm ended with no status");
    }

    #[test]
    fn a_release_found_while_updates_are_off_is_named_only_while_they_are_off() {
        assert_eq!(out_while_off(false, Some("0.9.2".into())), Some("0.9.2".into()));
        assert_eq!(out_while_off(true, Some("0.9.2".into())), None);
        assert_eq!(out_while_off(false, None), None);
    }

    /// The updater compares versions by semver, where a pre-release part
    /// that mixes letters and digits is compared as text: "beta10" sorts
    /// below "beta9", and no install on beta9 takes it. A pre-release is
    /// written as a word, a dot and a number ("beta.10", "rc.1").
    #[test]
    fn this_builds_pre_release_number_is_a_part_of_its_own() {
        let version = env!("CARGO_PKG_VERSION");
        if let Some((_, pre)) = version.split_once('-') {
            let (word, number) = pre.split_once('.').unwrap_or((pre, ""));
            assert!(
                !word.is_empty() && word.chars().all(|c| c.is_ascii_lowercase()) && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()),
                "{version}: write the pre-release as a word, a dot and a number (beta.10), or installed copies will not see it as newer"
            );
        }
    }

    #[test]
    fn the_download_is_heavy_work_only_on_a_metered_connection() {
        use crate::machine::{Reading, Work};
        let mains = Reading { others_cpu_pct: Some(5.0), memory_short: false, on_battery: false, metered: false, away_secs: Some(0) };
        assert_eq!(download_class(Some(&mains)), Work::Light);
        assert_eq!(download_class(Some(&Reading { metered: true, ..mains.clone() })), Work::Heavy);
        assert_eq!(download_class(Some(&Reading { on_battery: true, ..mains.clone() })), Work::Light, "on battery the download still runs");
        assert_eq!(download_class(None), Work::Light, "before the first reading: light work, which waits only for memory");
    }

    #[test]
    fn each_channel_reads_its_own_two_files() {
        assert_eq!(latest_json_url("stable"), "https://github.com/WeAreFlowsta/Your-Own-AI/releases/download/yoai-stable/latest.json");
        assert_eq!(manifest_url("stable"), "https://github.com/WeAreFlowsta/Your-Own-AI/releases/download/yoai-stable/release-manifest.json");
        assert_eq!(manifest_url("beta"), "https://github.com/WeAreFlowsta/Your-Own-AI/releases/download/yoai-beta/release-manifest.json");
    }

    #[test]
    fn a_beta_install_follows_betas_and_the_stable_release_a_stable_one_stable_only() {
        assert_eq!(channels_for("0.9.1-beta.1"), &["beta", "stable"]);
        assert_eq!(channels_for("0.9.1"), &["stable"]);
    }

    #[test]
    fn the_saved_choice_defaults_to_automatic() {
        let dir = tempfile::tempdir().unwrap();
        let mut saved = load(dir.path());
        assert!(saved.auto());
        // The ticket is made once and kept.
        let t = ticket(dir.path(), &mut saved);
        assert!(t < 100);
        assert_eq!(load(dir.path()).rollout_ticket, Some(t));
        let mut again = load(dir.path());
        assert_eq!(ticket(dir.path(), &mut again), t);
    }

    #[test]
    fn the_signer_list_holds_team_flowsta() {
        assert_eq!(SIGNERS, &["did:flowsta:uhCAkWuA-Ehm9EVzcsPE2Wo_vpc9ImljHN8NMMEXpbtG5BdooOV9a"]);
    }
}
