//! Optional inference engines over the bundled llama.cpp core.
//!
//! The bundled sidecar (Vulkan on Linux/Windows, Metal on Apple Silicon)
//! is the universal zero-setup default. Heavier backends that only help
//! specific hardware - the CUDA build for NVIDIA GPUs first - are
//! downloaded on demand as optional components and resolved here, so the
//! base install stays lean.
//!
//! Only the CHAT server (and its device probes) follows the active
//! backend; the embedding and utility servers are CPU-only by design and
//! always run the bundled binary.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

/// The llama.cpp release tag this app is built against. MUST match
/// `RELEASE_TAG` in `.github/workflows/build-release.yml` - the
/// installer build fails when they disagree. Optional engine downloads
/// use the same tag, so the bundled engine and any downloaded backend
/// stay version-locked.
pub const LLAMA_ENGINE_TAG: &str = "llama-v1.1.1";

/// Repo whose `llama-<tag>` releases hold the bundled binaries AND the
/// optional engine zips (built by build-llama-binaries.yml).
const ENGINE_RELEASE_REPO: &str = "WeAreFlowsta/Your-Own-AI";

/// sha256 of each CUDA engine zip on the pinned release, by target triple
/// (GitHub's asset digests: `gh api repos/<repo>/releases/tags/<tag>
/// --jq '.assets[] | .name + " " + .digest'`). A downloaded zip that does
/// not match is deleted, never installed: the engine is an executable, and
/// the release page is the only thing standing between a download and a
/// swapped binary otherwise. Update WITH every LLAMA_ENGINE_TAG bump.
const CUDA_ZIP_SHA256: &[(&str, &str)] = &[
    ("x86_64-unknown-linux-gnu", "acf162d562a8e80d3f6c85736d92a4eb752c270946a503754008b7c2aa921e0b"),
    ("x86_64-pc-windows-msvc", "30f978c22e372642ad870865a2058fda3b86975fe029639859c6bf9ee77f5434"),
];

/// Size in bytes of each CUDA engine zip on the pinned release (GitHub's
/// asset sizes: `gh release view <tag> --repo <repo> --json assets`). The
/// offer and Settings say this number - the tray counts the same bytes.
/// Update WITH every LLAMA_ENGINE_TAG bump, beside the checksums.
const CUDA_ZIP_BYTES: &[(&str, u64)] = &[
    ("x86_64-unknown-linux-gnu", 955_571_259),
    ("x86_64-pc-windows-msvc", 830_940_329),
];

/// The pinned engine as release manifests name it: (target, version, size,
/// sha256) for each platform with a build. `parts.json` must say the same.
#[cfg(test)]
pub(crate) fn pinned_parts() -> Vec<(String, String, u64, String)> {
    CUDA_ZIP_SHA256
        .iter()
        .map(|(t, h)| (t.to_string(), tag_version().to_string(), CUDA_ZIP_BYTES.iter().find(|(bt, _)| bt == t).map(|(_, b)| *b).unwrap_or(0), h.to_string()))
        .collect()
}

fn cuda_zip_bytes() -> Option<u64> {
    let triple = cuda_triple()?;
    CUDA_ZIP_BYTES.iter().find(|(t, _)| *t == triple).map(|(_, b)| *b)
}

fn cuda_zip_expected_sha256() -> Option<&'static str> {
    let triple = cuda_triple()?;
    CUDA_ZIP_SHA256.iter().find(|(t, _)| *t == triple).map(|(_, h)| *h)
}

fn sha256_file(path: &std::path::Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(path).map_err(|e| format!("cannot read the engine zip: {e}"))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut f, &mut hasher).map_err(|e| format!("cannot hash the engine zip: {e}"))?;
    Ok(hex::encode(hasher.finalize()))
}

/// Which backend powers the chat server.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Bundled,
    Cuda,
}

/// The version part of the tag ("llama-b10435" -> "b10435").
fn tag_version() -> &'static str {
    LLAMA_ENGINE_TAG
        .strip_prefix("llama-")
        .unwrap_or(LLAMA_ENGINE_TAG)
}

/// Target triple of this platform's CUDA engine build, if one exists
/// (Windows/Linux x64 only today).
fn cuda_triple() -> Option<&'static str> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    return Some("x86_64-unknown-linux-gnu");
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    return Some("x86_64-pc-windows-msvc");
    #[allow(unreachable_code)]
    None
}

fn server_binary_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}

/// Downloaded engines live under their own versioned dirs, NOT the models
/// dir (models are data; these are executables).
fn engines_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("No app data dir: {}", e))?
        .join("engines"))
}

/// Install dir for the CUDA engine at the app's pinned tag. Versioned so
/// an app update cleanly offers a re-download instead of running a
/// mismatched binary.
pub fn cuda_engine_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(engines_dir(app)?.join(format!("cuda-{}", tag_version())))
}

/// Path to the installed CUDA llama-server for THIS app version, if present.
pub fn cuda_engine_binary(app: &AppHandle) -> Option<PathBuf> {
    let p = cuda_engine_dir(app).ok()?.join(server_binary_name());
    p.exists().then_some(p)
}

/// Is any OTHER version of the CUDA engine installed (stale after an app
/// update)? Drives the "update available" state on the engine card.
fn other_cuda_version_installed(app: &AppHandle) -> bool {
    let Ok(dir) = engines_dir(app) else { return false };
    let current = format!("cuda-{}", tag_version());
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    entries.flatten().any(|e| {
        e.file_name()
            .to_str()
            .map(|n| n.starts_with("cuda-") && n != current)
            .unwrap_or(false)
    })
}

/// Arch floor of our CUDA builds - CMAKE_CUDA_ARCHITECTURES "61;70;75;80;86;89"
/// in build-llama-binaries.yml and rebuild-llama-windows-cuda.yml (keep in
/// sync). Below this floor the engine contains no code the GPU can execute,
/// and every model load dies instantly with "no kernel image is available"
/// (seen in the field on a GTX 960M, Maxwell = 5.0). CUDA 12.2 could build
/// Maxwell (50;52) if a legacy engine is ever green-lit - the gate here
/// distinguishes "below OUR floor" from "no NVIDIA at all" for exactly that.
const CUDA_MIN_COMPUTE_CAP: f32 = 6.1;

/// The GPU's CUDA compute capability, queried once per session from
/// nvidia-smi (ships with every NVIDIA driver). None = no NVIDIA GPU, no
/// driver, or the query failed - callers must NOT gate on None (the
/// load-time device detection still protects them).
static COMPUTE_CAP: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();

fn query_compute_cap() -> Option<f32> {
    let mut cmd = std::process::Command::new("nvidia-smi");
    cmd.args(["--query-gpu=compute_cap", "--format=csv,noheader"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW - no console flash
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    // One line per GPU; take the best card (matches our discrete-GPU pick).
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().parse::<f32>().ok())
        .fold(None, |best: Option<f32>, c| Some(best.map_or(c, |b| b.max(c))))
}

/// Prime the cached compute-cap query off the startup path (called from
/// setup; the query is a subprocess and must not block a spawn decision).
pub fn prime_compute_cap() {
    let _ = COMPUTE_CAP.set(query_compute_cap());
}

/// Can this machine's NVIDIA GPU run our CUDA builds? True when unknown -
/// gating may only ever act on a POSITIVE "too old" reading.
pub fn cuda_gpu_supported() -> bool {
    match COMPUTE_CAP.get() {
        Some(Some(cap)) => *cap >= CUDA_MIN_COMPUTE_CAP,
        _ => true,
    }
}

/// Which backend the chat server should use right now: the downloaded CUDA
/// engine when installed at the current tag AND not laddered out by GPU
/// safe mode AND the GPU's generation can actually execute it; else the
/// bundled sidecar. The generation check protects people who installed the
/// CUDA engine before the gate existed (or pressed Update on a stale one).
pub fn active_backend(app: &AppHandle) -> Backend {
    if cuda_engine_binary(app).is_some()
        && crate::gpu_safety::cuda_allowed(app)
        && cuda_gpu_supported()
    {
        Backend::Cuda
    } else {
        Backend::Bundled
    }
}

/// Default download URL for this platform's CUDA engine zip.
fn cuda_download_url() -> Option<String> {
    Some(format!(
        "https://github.com/{}/releases/download/{}/llama-server-cuda-{}-{}.zip",
        ENGINE_RELEASE_REPO,
        LLAMA_ENGINE_TAG,
        tag_version(),
        cuda_triple()?
    ))
}

#[derive(Serialize)]
pub struct EngineStatus {
    /// A CUDA build exists for this platform.
    pub supported: bool,
    /// This machine's NVIDIA GPU generation can execute our CUDA build
    /// (true when unknown - only a positive too-old reading gates).
    pub gpu_supported: bool,
    /// The CUDA engine is installed at the app's pinned tag.
    pub installed: bool,
    /// An older CUDA engine version is on disk (update available).
    pub stale_version_installed: bool,
    /// The pinned engine is being fetched by the app itself after an
    /// update: there is nothing to press.
    pub arriving: bool,
    /// What the NEXT chat-server spawn will use.
    pub active_backend: Backend,
    /// What the bundled engine runs models on, on THIS platform: "metal"
    /// (Apple Silicon), "processor" (Intel Macs - the bundled Intel build has
    /// no graphics path) or "vulkan" (Windows, Linux).
    pub bundled_runs_on: &'static str,
    /// What the RUNNING chat server was actually spawned with, if one runs -
    /// the card says "powering your chats" only when this says so.
    pub running_backend: Option<String>,
    pub tag: String,
    pub download_url: Option<String>,
    /// The CUDA download's size on this platform, in bytes (None where
    /// there is no CUDA build).
    pub download_bytes: Option<u64>,
}

#[tauri::command]
pub async fn engine_status(
    app: AppHandle,
    state: tauri::State<'_, crate::llm::LLMState>,
) -> Result<EngineStatus, String> {
    let running_backend = if *state.first().is_server_running.lock().await {
        state.first().spawned_backend.lock().await.clone()
    } else {
        None
    };
    Ok(EngineStatus {
        supported: cuda_triple().is_some(),
        gpu_supported: cuda_gpu_supported(),
        installed: cuda_engine_binary(&app).is_some(),
        stale_version_installed: other_cuda_version_installed(&app),
        arriving: arriving(),
        active_backend: active_backend(&app),
        bundled_runs_on: if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            "metal"
        } else if cfg!(target_os = "macos") {
            "processor"
        } else {
            "vulkan"
        },
        running_backend,
        tag: LLAMA_ENGINE_TAG.to_string(),
        download_url: cuda_download_url(),
        download_bytes: cuda_zip_bytes(),
    })
}

/// Download + install the CUDA engine. Reuses the model downloader's
/// transport (resume, retry, `model-download-progress` events keyed by the
/// zip filename), then extracts into the versioned engine dir and removes
/// the zip.
#[tauri::command]
pub async fn download_cuda_engine(
    app: AppHandle,
    state: tauri::State<'_, crate::llm::LLMState>,
) -> Result<(), String> {
    install_pinned(&app, state, false).await
}

/// Test builds only: the engine zip from another address, with its own
/// fingerprint (`e2e/engine-update-live.sh` serves this machine's installed
/// engine, so the test needs no 800 MB download). A release build has no
/// such door: its only source is the pinned release.
#[cfg(debug_assertions)]
fn test_source() -> Option<(String, String)> {
    let url = std::env::var("YOAI_TEST_CUDA_ZIP_URL").ok()?;
    let sha = std::env::var("YOAI_TEST_CUDA_ZIP_SHA256").ok()?;
    log::warn!("[Engine] TEST: the engine zip comes from {url}");
    Some((url, sha))
}

#[cfg(not(debug_assertions))]
fn test_source() -> Option<(String, String)> {
    None
}

/// The pinned engine's zip, as the download is named on disk.
fn cuda_zip_name() -> String {
    format!("llama-server-cuda-{}.zip", tag_version())
}

/// `quiet`: fetched by the app itself after an update (`fetch_due_update`).
/// A failure then raises no error; it is logged and the offer card stands.
async fn install_pinned(
    app: &AppHandle,
    state: tauri::State<'_, crate::llm::LLMState>,
    quiet: bool,
) -> Result<(), String> {
    // The URL is derived from the pin, never taken from the caller: an
    // engine is an executable, and the only source is the pinned release.
    let url = cuda_download_url().ok_or("unsupported_platform")?;
    let expected = cuda_zip_expected_sha256().ok_or("unsupported_platform")?.to_string();
    let (url, expected) = test_source().unwrap_or((url, expected));
    let zip_name = cuda_zip_name();
    crate::llm::download_model(app.clone(), url, zip_name.clone(), Some(quiet)).await?;
    let zip_path = crate::llm::get_models_dir(app)?.join(&zip_name);
    let result = match sha256_file(&zip_path) {
        Ok(actual) if actual == expected => install_cuda_zip(app, &zip_name),
        Ok(actual) => {
            log::warn!("[Engine] CUDA zip checksum mismatch: expected {expected}, got {actual} - not installed");
            Err("The engine download did not match its published checksum, so it was not installed. Try again later.".to_string())
        }
        Err(e) => Err(e),
    };
    // The zip is an installer artifact, not a model - clean it up either way.
    if let Ok(models) = crate::llm::get_models_dir(app) {
        let _ = std::fs::remove_file(models.join(&zip_name));
    }
    // The page that started this may be gone (the download outlives the
    // webview route); the outcome goes out as an event so any page can
    // reflect it - the offer card and Settings both listen.
    if let Err(e) = &result {
        if !quiet {
            let _ = app.emit("engine-install-failed", e.clone());
        }
    }
    result?;
    // No load waits on it any more, and the next one finds it in place.
    ARRIVING.store(false, Ordering::SeqCst);
    let _ = app.emit("engine-installed", LLAMA_ENGINE_TAG);
    // Older versions are superseded the moment the new one is in place.
    remove_stale_cuda_versions(app);
    log::info!("[Engine] CUDA engine installed ({})", LLAMA_ENGINE_TAG);
    // Applies now: the loaded model moves onto the new engine.
    if let Err(e) = crate::llm::reload_for_engine_change(app.clone(), state, None, None).await {
        log::warn!("[Engine] reload after CUDA install failed: {}", e);
    }
    Ok(())
}

// --- The engine as an update's last step ---------------------------------
//
// An app update that pins a newer engine leaves the installed NVIDIA engine
// behind: `cuda_engine_binary` looks only at the pinned version. Someone who
// chose the NVIDIA engine keeps it across updates with nothing to press: the
// pinned one is fetched as the app starts, and a model asked for meanwhile
// loads when it arrives (bounded: `hold_decision`), so the first replies
// after an update are not slower than the ones before it.

/// The pinned engine is on its way after an update.
static ARRIVING: AtomicBool = AtomicBool::new(false);
/// A load already stopped waiting for this arrival: later loads do not
/// wait again, and the model moves across when the engine lands.
static GAVE_UP: AtomicBool = AtomicBool::new(false);
/// The download so far: when it began, and the first and latest percent
/// seen (the first is not zero when it resumes a partial file).
static PROGRESS: Mutex<Option<Arrival>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Arrival {
    began: std::time::Instant,
    first: Option<(f64, f64)>, // (seconds since `began`, percent)
    latest: f64,
}

/// The longest a model load waits for the engine.
const HOLD_MAX_SECS: f64 = 180.0;
/// How long the download is watched before its pace is judged.
const HOLD_JUDGE_AFTER_SECS: f64 = 15.0;

#[derive(Debug, PartialEq)]
enum Hold {
    Wait,
    GiveUp,
}

/// Should a model load keep waiting for the engine? It waits while the
/// download's pace says the engine lands inside `HOLD_MAX_SECS` of its
/// start, and gives up as soon as it says otherwise: nobody waits three
/// minutes for a download that needs ten.
fn hold_decision(elapsed: f64, first: Option<(f64, f64)>, latest: f64) -> Hold {
    if elapsed >= HOLD_MAX_SECS {
        return Hold::GiveUp;
    }
    if elapsed < HOLD_JUDGE_AFTER_SECS {
        return Hold::Wait;
    }
    let Some((t0, p0)) = first else { return Hold::GiveUp }; // nothing has moved
    let (dt, dp) = (elapsed - t0, latest - p0);
    if dt <= 0.0 || dp <= 0.0 {
        return Hold::GiveUp;
    }
    let left = (100.0 - latest).max(0.0) / (dp / dt);
    if elapsed + left <= HOLD_MAX_SECS { Hold::Wait } else { Hold::GiveUp }
}

/// Is an update of the installed NVIDIA engine due: another version is on
/// disk (the person chose it and did not remove it), the pinned one is
/// not, and this machine can use it?
pub fn update_due(app: &AppHandle) -> bool {
    cuda_triple().is_some()
        && cuda_engine_binary(app).is_none()
        && other_cuda_version_installed(app)
        && cuda_gpu_supported()
        && !crate::llm::downloads_blocked()
}

pub fn arriving() -> bool {
    ARRIVING.load(Ordering::SeqCst)
}

// --- Fetched ahead of an update ------------------------------------------
//
// A release's signed manifest names the engine the new version needs
// (`parts`). The version doing the updating fetches it before it offers the
// restart, into that engine's own versioned folder: this version ignores
// the folder, and the new one finds its engine in place at its first start.

/// The part's name in a release manifest.
pub(crate) const PART_NAME: &str = "nvidia-engine";
/// In an engine folder fetched ahead of an update, until the version that
/// pins it starts.
const AHEAD_MARK: &str = "fetched-ahead";

/// Should this install fetch the named engine ahead of the update? Only for
/// someone who has an NVIDIA engine installed, on a card that can run it,
/// when it is another version than this one's and not there already.
pub(crate) fn wants_ahead(app: &AppHandle, target: &str, version: &str) -> bool {
    cuda_triple() == Some(target)
        && version != tag_version()
        && (cuda_engine_binary(app).is_some() || other_cuda_version_installed(app))
        && cuda_gpu_supported()
        && !engines_dir(app).map(|d| d.join(format!("cuda-{version}")).join(server_binary_name()).exists()).unwrap_or(true)
}

/// Fetch the named engine version, check it against the hash the signed
/// manifest gives, and unpack it into its own folder. Quiet.
pub(crate) async fn fetch_ahead(app: &AppHandle, version: &str, sha256: &str) -> Result<(), String> {
    let triple = cuda_triple().ok_or("unsupported_platform")?;
    // The address is built here from the version alone (plain words only,
    // checked by the manifest's reader): the manifest cannot name another.
    let url = format!("https://github.com/{ENGINE_RELEASE_REPO}/releases/download/llama-{version}/llama-server-cuda-{version}-{triple}.zip");
    // Test builds: the zip from the test's own address (the hash is still
    // the one the caller names).
    let url = test_source().map(|(u, _)| u).unwrap_or(url);
    let zip_name = format!("llama-server-cuda-{version}.zip");
    crate::llm::download_model(app.clone(), url, zip_name.clone(), Some(true)).await?;
    let zip_path = crate::llm::get_models_dir(app)?.join(&zip_name);
    let result = match sha256_file(&zip_path) {
        Ok(actual) if actual == sha256 => install_cuda_zip_as(app, &zip_name, version),
        Ok(actual) => Err(format!("the engine download's SHA-256 is {actual}, the manifest names {sha256}: not installed")),
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&zip_path);
    let result = result.and_then(|()| {
        let dir = engines_dir(app)?.join(format!("cuda-{version}"));
        std::fs::write(dir.join(AHEAD_MARK), b"").map_err(|e| format!("could not mark the engine folder: {e}"))
    });
    // The download showed a row in the tray; it is told how this ended, or
    // it reads "Installing..." until the app is closed (seen in
    // e2e/specs/engine/parts-ahead, 2026-12-23).
    match &result {
        Ok(()) => {
            log::info!("[Engine] the NVIDIA engine {} is in place for the update", version);
            let _ = app.emit("engine-fetched-ahead", serde_json::json!({ "filename": zip_name }));
        }
        Err(_) => {
            let _ = app.emit("model-download-put-off", serde_json::json!({ "filename": zip_name }));
        }
    }
    result
}

/// At start: the pinned engine was fetched ahead by the version before this
/// one. It is this version's engine now, and the earlier ones go.
fn settle_fetched_ahead(app: &AppHandle) {
    let Ok(dir) = cuda_engine_dir(app) else { return };
    let mark = dir.join(AHEAD_MARK);
    if cuda_engine_binary(app).is_some() && mark.exists() {
        let _ = std::fs::remove_file(&mark);
        log::info!("[Engine] the NVIDIA engine for this version was fetched before the update: in place");
        remove_other_cuda_versions(app, false);
    }
}

/// In setup, before the page can ask for a model: note that the engine is
/// on its way, so the first load waits for it. `fetch_due_update` follows
/// once the graphics card's generation has been read.
pub fn expect_due_update(app: &AppHandle) {
    settle_fetched_ahead(app);
    if !update_due(app) || ARRIVING.swap(true, Ordering::SeqCst) {
        return;
    }
    GAVE_UP.store(false, Ordering::SeqCst);
    *PROGRESS.lock().unwrap() = Some(Arrival { began: std::time::Instant::now(), first: None, latest: 0.0 });
}

/// At start: fetch the pinned engine when an update of it is due. Returns
/// at once; the fetch runs on its own. A failure is quiet (the offer card
/// with its Update button stands, and the next start tries again).
pub fn fetch_due_update(app: &AppHandle) {
    // Marked in `expect_due_update`; the graphics card's generation is
    // known by now, and an engine it cannot run is not fetched.
    if !arriving() {
        return;
    }
    if !update_due(app) {
        ARRIVING.store(false, Ordering::SeqCst);
        return;
    }
    log::info!("[Engine] the installed NVIDIA engine is from before this update: fetching {} now", LLAMA_ENGINE_TAG);
    let _ = app.emit("engine-arriving", LLAMA_ENGINE_TAG);
    // The download's pace, for the loads that wait on it.
    {
        use tauri::Listener as _;
        let zip = cuda_zip_name();
        app.listen("model-download-progress", move |event| {
            if !arriving() {
                return;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(event.payload()) else { return };
            if v.get("filename").and_then(|f| f.as_str()) != Some(zip.as_str()) {
                return;
            }
            let Some(percent) = v.get("percent").and_then(|p| p.as_f64()) else { return };
            if let Some(a) = PROGRESS.lock().unwrap().as_mut() {
                if a.first.is_none() {
                    a.first = Some((a.began.elapsed().as_secs_f64(), percent));
                }
                a.latest = percent;
            }
        });
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<crate::llm::LLMState>();
        let result = install_pinned(&app, state, true).await;
        ARRIVING.store(false, Ordering::SeqCst);
        if let Err(e) = result {
            log::warn!("[Engine] the NVIDIA engine was not fetched (the Update button stands; the next start tries again): {}", e);
            let _ = app.emit("engine-install-put-off", ());
        }
    });
}

/// A model load waits here while the engine is on its way, so it starts on
/// the engine the person chose. Bounded by `hold_decision`. Not when safe
/// mode holds models off the graphics card: the engine is still fetched,
/// but no load would use it.
pub async fn wait_while_arriving(app: &AppHandle) {
    if !arriving() || GAVE_UP.load(Ordering::SeqCst) || !crate::gpu_safety::cuda_allowed(app) {
        return;
    }
    log::info!("[Engine] the model loads when the NVIDIA engine is in place (it is downloading)");
    loop {
        if !arriving() {
            log::info!("[Engine] the wait for the NVIDIA engine is over");
            return;
        }
        let snapshot = *PROGRESS.lock().unwrap();
        let Some(a) = snapshot else { return };
        let elapsed = a.began.elapsed().as_secs_f64();
        if hold_decision(elapsed, a.first, a.latest) == Hold::GiveUp {
            GAVE_UP.store(true, Ordering::SeqCst);
            log::info!(
                "[Engine] the NVIDIA engine is not close enough ({:.0}% after {:.0} s): the model loads on the standard engine and moves across when it lands",
                a.latest, elapsed
            );
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

/// Extract the downloaded zip (flat: binary + CUDA runtime libraries) into
/// the versioned engine dir and mark the server binary executable.
/// Extraction is ATOMIC: everything lands in a `.partial` sibling first and
/// only a complete, verified extract is renamed into place - so an app
/// killed mid-extract can never leave a half-engine that the presence check
/// would activate.
fn install_cuda_zip(app: &AppHandle, zip_name: &str) -> Result<(), String> {
    install_cuda_zip_as(app, zip_name, tag_version())
}

/// The same, into the folder of a named engine version (`fetch_ahead`).
fn install_cuda_zip_as(app: &AppHandle, zip_name: &str, version: &str) -> Result<(), String> {
    let zip_path = crate::llm::get_models_dir(app)?.join(zip_name);
    let file = std::fs::File::open(&zip_path)
        .map_err(|e| format!("engine zip missing after download: {}", e))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("bad engine zip: {}", e))?;

    let final_dir = engines_dir(app)?.join(format!("cuda-{}", version));
    let dir = final_dir
        .parent()
        .ok_or("engine dir has no parent")?
        .join(format!("cuda-{}.partial", version));
    let _ = std::fs::remove_dir_all(&dir); // stale partial from a killed run
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create engine dir: {}", e))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("bad zip entry: {}", e))?;
        if entry.is_dir() {
            continue;
        }
        // Flat archive: take the basename only - never join archive paths
        // (zip-slip). Our zips are built with `zip -j`.
        let Some(name) = entry
            .name()
            .ok()
            .and_then(|n| std::path::Path::new(n.as_ref()).file_name().and_then(|f| f.to_str()).map(String::from))
        else {
            continue;
        };
        let out_path = dir.join(&name);
        let mut out = std::fs::File::create(&out_path)
            .map_err(|e| format!("cannot write {}: {}", name, e))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("extract failed: {}", e))?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join(server_binary_name());
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("cannot mark engine executable: {}", e))?;
    }

    if !dir.join(server_binary_name()).exists() {
        return Err("engine zip did not contain llama-server".into());
    }

    // Complete + verified: move into place in one step.
    let _ = std::fs::remove_dir_all(&final_dir);
    std::fs::rename(&dir, &final_dir)
        .map_err(|e| format!("could not finalize engine install: {}", e))?;
    Ok(())
}

fn remove_stale_cuda_versions(app: &AppHandle) {
    remove_other_cuda_versions(app, true)
}

/// Every engine folder but the pinned one goes. `keep_ahead`: except one
/// fetched ahead for a version of the app that is not installed yet.
fn remove_other_cuda_versions(app: &AppHandle, keep_ahead: bool) {
    let Ok(dir) = engines_dir(app) else { return };
    let current = format!("cuda-{}", tag_version());
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(n) = name.to_str() else { continue };
        if keep_ahead && e.path().join(AHEAD_MARK).exists() {
            continue;
        }
        // A folder being unpacked belongs to the install that is writing it
        // (which clears its own leftover before it starts): never taken from
        // under it. Found live: this removed an engine being fetched ahead.
        if n.ends_with(".partial") {
            continue;
        }
        if n.starts_with("cuda-") && n != current {
            let _ = std::fs::remove_dir_all(e.path());
            log::info!("[Engine] removed stale CUDA engine {}", n);
        }
    }
}

/// Remove the CUDA engine (all versions). Stops the chat server first so
/// Windows can delete the binary (no unlink-while-running), and so the next
/// start resolves back to the bundled engine.
#[tauri::command]
pub async fn remove_cuda_engine(
    app: AppHandle,
    state: tauri::State<'_, crate::llm::LLMState>,
) -> Result<(), String> {
    let _ = crate::llm::stop_llama_server(state).await;
    let Ok(dir) = engines_dir(&app) else { return Ok(()) };
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name().to_str().map(|n| n.starts_with("cuda-")).unwrap_or(false) {
                std::fs::remove_dir_all(e.path())
                    .map_err(|e| format!("could not remove engine: {}", e))?;
            }
        }
    }
    log::info!("[Engine] CUDA engine removed - back on the bundled engine");
    Ok(())
}

// ── External engine (connect-mode) ─────────────────────────────────────
// The user can point YOAI at any OpenAI-compatible server they run
// themselves (a llama.cpp on another box, a vLLM box, a Mac cluster).
// Chat requests for `external:<id>` models post straight to it - no
// billing, the user's own hardware, and the server's access key when it
// asks for one (another Your Own AI with External access on; a llama.cpp
// or vLLM started with `--api-key`). The URL is user-chosen by design;
// chat content goes wherever they point it. The need for a key was raised,
// with a working change, by AlchemicalSpiralizer (pull request 5).

const EXTERNAL_ENGINE_FILE: &str = "external-engine.json";

/// Trim a pasted base URL to scheme://host[:port][/path], dropping a
/// trailing slash and a trailing /v1 (we add /v1/... ourselves).
fn normalize_base_url(url: &str) -> String {
    let mut u = url.trim().trim_end_matches('/').to_string();
    if u.to_lowercase().ends_with("/v1") {
        u.truncate(u.len() - 3);
        u = u.trim_end_matches('/').to_string();
    }
    u
}

fn external_engine_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|d| d.join(EXTERNAL_ENGINE_FILE))
}

/// The configured external engine's base URL, if any.
pub fn external_engine_url(app: &AppHandle) -> Option<String> {
    let raw = std::fs::read_to_string(external_engine_path(app)?).ok()?;
    serde_json::from_str::<serde_json::Value>(&raw).ok()?["url"]
        .as_str()
        .map(String::from)
}

/// The access key saved for the person's own server, if any. It lives
/// beside the address (as `lan-access.json` keeps this app's own External
/// access key), goes to that server only, and is never logged and never
/// returned to the window.
pub fn external_engine_key(app: &AppHandle) -> Option<String> {
    let raw = std::fs::read_to_string(external_engine_path(app)?).ok()?;
    key_from(&serde_json::from_str::<serde_json::Value>(&raw).ok()?)
}

fn key_from(v: &serde_json::Value) -> Option<String> {
    v["key"].as_str().map(str::trim).filter(|k| !k.is_empty()).map(String::from)
}

fn clean_key(key: Option<String>) -> Option<String> {
    key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

/// The key, when there is one, the way an OpenAI-compatible server reads
/// it: `Authorization: Bearer <key>`. Every request to the person's server
/// goes through here.
pub fn with_external_key(rb: reqwest::RequestBuilder, key: Option<&str>) -> reqwest::RequestBuilder {
    match key {
        Some(k) => rb.bearer_auth(k),
        None => rb,
    }
}

/// Why a server turned a request away, when the reason is the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyProblem {
    /// It asks for a key and none was given.
    Needed,
    /// It did not accept the key that was given.
    Refused,
}

impl KeyProblem {
    pub fn words(self) -> &'static str {
        match self {
            KeyProblem::Needed => "This server asks for an access key.",
            KeyProblem::Refused => "This server did not accept the access key.",
        }
    }
}

/// A 401 or 403 is about the key: missing when none was sent, wrong when one was.
pub fn key_problem(status: reqwest::StatusCode, sent_key: bool) -> Option<KeyProblem> {
    (status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN)
        .then_some(if sent_key { KeyProblem::Refused } else { KeyProblem::Needed })
}

/// What a chat is told when the person's server turns it away over the
/// key: the cause and where to put it right.
pub fn key_problem_in_chat(problem: KeyProblem) -> String {
    match problem {
        KeyProblem::Needed => "Your server asks for an access key. Enter it under Settings › Engines › Your own server.".to_string(),
        KeyProblem::Refused => "Your server did not accept the access key. Enter the current one under Settings › Engines › Your own server.".to_string(),
    }
}

/// The host and port of a server address ("http://user@Host:8000/v1" →
/// ("host", 8000)); the port is the scheme's own when none is written.
fn host_and_port(base: &str) -> (String, u16) {
    let (scheme, rest) = base.split_once("://").unwrap_or(("http", base));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (h, after) = v6.split_once(']').unwrap_or((v6, ""));
        (h, after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        }
    };
    let default = if scheme.eq_ignore_ascii_case("https") { 443 } else { 80 };
    (host.to_ascii_lowercase(), port.and_then(|p| p.parse().ok()).unwrap_or(default))
}

/// An address on the person's own network (or this computer): a private or
/// link-local range, or the range Tailscale uses.
fn own_network_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        std::net::IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => own_network_ip(std::net::IpAddr::V4(v4)),
            None => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80,
        },
    }
}

/// Read from the address as written, with no lookup: an own-network number,
/// or a name with no public ending. `None` for any other name: where it
/// leads is only known by looking it up.
fn on_own_network_as_written(base: &str) -> Option<bool> {
    let (host, _) = host_and_port(base);
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return Some(own_network_ip(ip));
    }
    if host.is_empty() {
        return Some(false);
    }
    (host == "localhost"
        || !host.contains('.')
        || [".local", ".lan", ".home", ".internal", ".home.arpa", ".ts.net"].iter().any(|s| host.ends_with(s)))
    .then_some(true)
}

/// A looked-up name is on the person's own network when every address it
/// leads to is: one public address among them is enough to say no.
fn all_on_own_network(found: &[std::net::IpAddr]) -> bool {
    !found.is_empty() && found.iter().all(|ip| own_network_ip(*ip))
}

/// How what is sent to an address travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    /// https, or plain http that stays on the person's own network.
    Private,
    /// Plain http across the internet: readable by whoever carries it.
    Open,
    /// Plain http to a name that leads nowhere just now.
    NameNotFound,
}

/// Where an address leads. A name with a public ending is looked up, so
/// "ai.example.com" that points at a machine at home is treated as the
/// home address it is.
async fn reach_of(base: &str, budget: std::time::Duration) -> Reach {
    if !base.starts_with("http://") {
        return Reach::Private;
    }
    if let Some(own) = on_own_network_as_written(base) {
        return if own { Reach::Private } else { Reach::Open };
    }
    let (host, port) = host_and_port(base);
    let looked_up = tokio::time::timeout(budget, tokio::net::lookup_host(format!("{host}:{port}")))
        .await
        .ok()
        .and_then(|r| r.ok())
        .map(|found| found.map(|a| a.ip()).collect::<Vec<std::net::IpAddr>>());
    match looked_up {
        Some(found) => {
            if found.is_empty() {
                Reach::NameNotFound
            } else if all_on_own_network(&found) {
                Reach::Private
            } else {
                Reach::Open
            }
        }
        None => Reach::NameNotFound,
    }
}

const NOT_PRIVATE: &str = "This address is not private: what you send to it can be read on the way. Use its https address.";
const NAME_NOT_FOUND: &str = "unreachable: no address was found for that name";

/// The rule for what goes to an address that is not private: nothing, with
/// one exception. A server connected before this rule keeps working (the
/// person's setup does not break on an update), and the card says it is
/// not private. A key is never sent to one.
fn may_send(reach: Reach, open_allowed: bool, has_key: bool) -> Result<(), &'static str> {
    match reach {
        Reach::Private => Ok(()),
        Reach::Open if open_allowed && !has_key => Ok(()),
        Reach::Open => Err(NOT_PRIVATE),
        Reach::NameNotFound => Err(NAME_NOT_FOUND),
    }
}

/// Whether the saved server may be used though its address is not private.
/// A config written before the rule has no such field: that server was
/// connected when any address was taken, so it is allowed.
fn open_allowed_from(v: &serde_json::Value) -> bool {
    v["open_allowed"].as_bool().unwrap_or(true)
}

fn saved_open_allowed(app: &AppHandle) -> bool {
    external_engine_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .map(|v| open_allowed_from(&v))
        .unwrap_or(false)
}

/// What is kept when the config is written again: the allowance stays only
/// while the address is in fact not private, so a server on the person's
/// own network never carries one.
fn open_allowed_to_save(was: bool, reach: Reach) -> bool {
    was && reach == Reach::Open
}

/// Before a chat goes to the saved server: the words to show when nothing
/// may be sent to its address, `None` when it may.
pub async fn external_send_refusal(app: &AppHandle) -> Option<String> {
    let url = external_engine_url(app)?;
    let reach = reach_of(&url, std::time::Duration::from_secs(3)).await;
    match may_send(reach, saved_open_allowed(app), external_engine_key(app).is_some()) {
        Ok(()) => None,
        Err(w) if w == NOT_PRIVATE => Some("Your server's address is not private, so nothing was sent to it. Connect its https address under Settings › Engines › Your own server.".to_string()),
        Err(_) => Some("Your server could not be found on the network.".to_string()),
    }
}

/// A probe that failed: the words for the person, and the key trouble when that is the cause.
struct ProbeFailure {
    words: String,
    key: Option<KeyProblem>,
}

/// Probe an OpenAI-compatible server: GET /v1/models, return its model ids.
async fn probe_external(base: &str, key: Option<&str>, open_allowed: bool) -> Result<Vec<String>, ProbeFailure> {
    let plain = |words: String| ProbeFailure { words, key: None };
    let reach = reach_of(base, std::time::Duration::from_secs(3)).await;
    may_send(reach, open_allowed, key.is_some()).map_err(|w| plain(w.to_string()))?;
    let resp = with_external_key(reqwest::Client::new().get(format!("{}/v1/models", base)), key)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| plain(format!("unreachable: {}", e)))?;
    if !resp.status().is_success() {
        return Err(match key_problem(resp.status(), key.is_some()) {
            Some(k) => ProbeFailure { words: k.words().to_string(), key: Some(k) },
            None => plain(format!("HTTP {}", resp.status())),
        });
    }
    let v: serde_json::Value = resp
        .json()
        .await
        .map_err(|_| plain("not an OpenAI-compatible /v1/models response".to_string()))?;
    let models = v["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m["id"].as_str().map(String::from))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(models)
}

/// What we can learn about one external model without running it: whether
/// its id matches a family in the capability registry (llama.cpp reports
/// GGUF filenames; vLLM/Ollama ids usually carry the family name). Unknown
/// families rank conservatively when routing ever considers them.
#[derive(Serialize, Clone)]
pub struct ExternalModelInfo {
    pub id: String,
    /// Overall capability score when the family is recognized; null = unknown.
    pub overall: Option<u8>,
}

fn scan_models(ids: &[String]) -> Vec<ExternalModelInfo> {
    ids.iter()
        .map(|id| ExternalModelInfo {
            id: id.clone(),
            overall: crate::model_caps::known_caps(id).map(|c| c.overall),
        })
        .collect()
}

/// One timed mini-generation against the server → tokens/sec. llama.cpp
/// responses carry exact `timings`; otherwise wall-clock over the usage
/// counts. `None` when the server can't generate (still connectable - the
/// speed just stays unknown).
async fn bench_external(base: &str, model_id: &str, key: Option<&str>) -> Option<f64> {
    let started = std::time::Instant::now();
    let resp = with_external_key(reqwest::Client::new().post(format!("{}/v1/chat/completions", base)), key)
        .timeout(std::time::Duration::from_secs(60))
        .json(&serde_json::json!({
            "model": model_id,
            "messages": [{"role": "user", "content": "Reply with the single word: ready"}],
            "max_tokens": 24,
            "stream": false,
        }))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: serde_json::Value = resp.json().await.ok()?;
    if let Some(tps) = v["timings"]["predicted_per_second"].as_f64() {
        return Some(tps);
    }
    let toks = v["usage"]["completion_tokens"].as_f64()?;
    let secs = started.elapsed().as_secs_f64();
    (toks > 0.0 && secs > 0.0).then(|| toks / secs)
}

#[derive(Serialize)]
pub struct ExternalEngineInfo {
    pub url: Option<String>,
    pub healthy: bool,
    /// The server's context window per slot, when it reports one
    /// (llama.cpp `/props`); None for engines that do not say.
    pub ctx: Option<u64>,
    pub models: Vec<String>,
    /// Per-model capability match from the registry (same order as `models`).
    pub models_info: Vec<ExternalModelInfo>,
    /// Measured generation speed from the connect-time bench, if any.
    pub tps: Option<f64>,
    pub error: Option<String>,
    /// An access key is saved for this server. The key itself never goes to the window.
    pub has_key: bool,
    /// The server turned the request away over the key: the window then
    /// shows the key field ("needed": none was sent; "refused": the saved
    /// or typed one was not accepted).
    pub key_problem: Option<KeyProblem>,
    /// Plain http across the internet, on a server connected before such
    /// addresses were turned away: it works, and the card says so.
    pub open: bool,
}

/// What the config file holds: the address, the key when there is one, and
/// what routing reads without a network call.
fn external_config(url: &str, key: Option<&str>, tps: Option<f64>, models: &[String], ctx: Option<u64>, open_allowed: bool) -> String {
    serde_json::json!({ "url": url, "key": key, "tps": tps, "models": models, "ctx": ctx, "open_allowed": open_allowed }).to_string()
}

/// Connect an external engine: probe it, run the one-shot capability scan
/// (registry match per model + a timed mini-generation for tokens/sec),
/// and only save on success. The bench runs ONCE here, not on every status
/// read - its result is cached in the config file.
///
/// A server that turns the probe away over the key is not an error to
/// show and forget: the answer carries `key_problem`, nothing is saved,
/// and the window asks for the key.
#[tauri::command]
pub async fn set_external_engine(app: AppHandle, url: String, key: Option<String>) -> Result<ExternalEngineInfo, String> {
    let base = normalize_base_url(&url);
    if !base.starts_with("http://") && !base.starts_with("https://") {
        return Err("URL must start with http:// or https://".into());
    }
    let key = clean_key(key);
    // A new connection is only made to a private address.
    let models = match probe_external(&base, key.as_deref(), false).await {
        Ok(m) => m,
        Err(f) if f.key.is_some() => {
            return Ok(ExternalEngineInfo {
                url: None, healthy: false, ctx: None, models: vec![], models_info: vec![], tps: None,
                error: Some(f.words), has_key: false, key_problem: f.key, open: false,
            });
        }
        Err(f) => return Err(f.words),
    };
    let tps = match models.first() {
        Some(first) => bench_external(&base, first, key.as_deref()).await,
        None => None,
    };
    let ctx = probe_external_ctx(&base, key.as_deref()).await;
    let path = external_engine_path(&app).ok_or("no app data dir")?;
    // Models are cached alongside the url so ROUTING can consider the
    // server without a network probe per request; the status read
    // refreshes this cache whenever the server answers.
    std::fs::write(&path, external_config(&base, key.as_deref(), tps, &models, ctx, false))
        .map_err(|e| format!("could not save: {}", e))?;
    log::info!(
        "[Engine] external engine connected: {} ({} models{}{})",
        base,
        models.len(),
        tps.map(|t| format!(", ~{:.0} tok/s", t)).unwrap_or_default(),
        ctx.map(|c| format!(", {}k window", c / 1024)).unwrap_or_default()
    );
    let models_info = scan_models(&models);
    Ok(ExternalEngineInfo { url: Some(base), healthy: true, ctx, models, models_info, tps, error: None, has_key: key.is_some(), key_problem: None, open: false })
}

/// A new key for the server that is already connected (its key changed, or
/// it began to ask for one): tried first, and saved only when the server
/// accepts it. An empty key removes the saved one the same way.
#[tauri::command]
pub async fn set_external_engine_key(app: AppHandle, key: Option<String>) -> Result<ExternalEngineInfo, String> {
    let url = external_engine_url(&app).ok_or("No server is connected.")?;
    let key = clean_key(key);
    let open_allowed = saved_open_allowed(&app);
    if let Err(f) = probe_external(&url, key.as_deref(), open_allowed).await {
        if f.key.is_none() {
            return Err(f.words);
        }
        // Not accepted: the saved key stays as it was, and the window says so.
        return Ok(ExternalEngineInfo {
            url: Some(url), healthy: false, ctx: external_ctx_cached(&app), models: vec![], models_info: vec![],
            tps: stored_external_tps(&app), error: Some(f.words), has_key: external_engine_key(&app).is_some(), key_problem: f.key, open: false,
        });
    }
    let (models, tps) = external_models_cached(&app);
    let path = external_engine_path(&app).ok_or("no app data dir")?;
    let reach = reach_of(&url, std::time::Duration::from_secs(3)).await;
    std::fs::write(&path, external_config(&url, key.as_deref(), tps, &models, external_ctx_cached(&app), open_allowed_to_save(open_allowed, reach)))
        .map_err(|e| format!("could not save: {}", e))?;
    EXTERNAL_FAILED_AT.store(0, std::sync::atomic::Ordering::SeqCst);
    log::info!("[Engine] your server's access key was {}", if key.is_some() { "saved" } else { "removed" });
    Ok(external_engine_info(app).await)
}

/// The server's context window per slot, from llama.cpp's `/props`
/// (`default_generation_settings.n_ctx`). Other engines say nothing.
async fn probe_external_ctx(base: &str, key: Option<&str>) -> Option<u64> {
    let resp = with_external_key(reqwest::Client::new().get(format!("{}/props", base)), key)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: serde_json::Value = resp.json().await.ok()?;
    v["default_generation_settings"]["n_ctx"].as_u64().filter(|c| *c > 0)
}

/// The cached window of the connected server (routing reads this; no network).
pub fn external_ctx_cached(app: &AppHandle) -> Option<u64> {
    let raw = std::fs::read_to_string(external_engine_path(app)?).ok()?;
    serde_json::from_str::<serde_json::Value>(&raw).ok()?["ctx"].as_u64().filter(|c| *c > 0)
}

/// Cached bench result from the connect-time scan.
fn stored_external_tps(app: &AppHandle) -> Option<f64> {
    let raw = std::fs::read_to_string(external_engine_path(app)?).ok()?;
    serde_json::from_str::<serde_json::Value>(&raw).ok()?["tps"].as_f64()
}

/// Status of the configured external engine: fresh model probe + registry
/// scan each call, bench speed from the connect-time cache (no generation
/// cost on settings opens).
#[tauri::command]
pub async fn external_engine_info(app: AppHandle) -> ExternalEngineInfo {
    let Some(url) = external_engine_url(&app) else {
        return ExternalEngineInfo {
            url: None, healthy: false, ctx: None, models: vec![], models_info: vec![], tps: None, error: None, has_key: false, key_problem: None, open: false,
        };
    };
    let tps = stored_external_tps(&app);
    let key = external_engine_key(&app);
    let has_key = key.is_some();
    let open_allowed = saved_open_allowed(&app);
    match probe_external(&url, key.as_deref(), open_allowed).await {
        Ok(models) => {
            let open = open_allowed_to_save(open_allowed, reach_of(&url, std::time::Duration::from_secs(3)).await);
            let ctx = probe_external_ctx(&url, key.as_deref()).await.or_else(|| external_ctx_cached(&app));
            // Keep the routing cache current with what the server reports;
            // the saved key stays with it.
            if let Some(p) = external_engine_path(&app) {
                let _ = std::fs::write(&p, external_config(&url, key.as_deref(), tps, &models, ctx, open));
            }
            let models_info = scan_models(&models);
            ExternalEngineInfo { url: Some(url), healthy: true, ctx, models, models_info, tps, error: None, has_key, key_problem: None, open }
        }
        Err(f) => ExternalEngineInfo {
            url: Some(url), healthy: false, ctx: external_ctx_cached(&app), models: vec![], models_info: vec![], tps,
            error: Some(f.words), has_key, key_problem: f.key, open: false,
        },
    }
}

/// Quick reachability check on the connected external server - a short
/// probe so routing can fall back to a local model instead of handing a
/// chat to a server that's off. Two-second budget: routing latency matters.
/// The window a session is told for a server-served model. Not every engine
/// reports its own; a llama.cpp overflow answer is caught by the harness's
/// compact-and-resubmit path, so a generous default is safe.
pub const EXTERNAL_CTX_DEFAULT: u64 = 32_768;

static EXTERNAL_FAILED_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A request to the server failed: it is set aside for a minute, so the
/// next routes use this computer without waiting on a probe.
pub fn mark_external_failed() {
    EXTERNAL_FAILED_AT.store(now_secs(), std::sync::atomic::Ordering::SeqCst);
    log::warn!("[Engine] your server did not answer - set aside for a minute");
}

fn external_recently_failed() -> bool {
    let t = EXTERNAL_FAILED_AT.load(std::sync::atomic::Ordering::SeqCst);
    t > 0 && now_secs().saturating_sub(t) < 60
}

pub async fn external_reachable(app: &AppHandle) -> bool {
    let Some(url) = external_engine_url(app) else { return false };
    if external_recently_failed() {
        return false;
    }
    let key = external_engine_key(app);
    // The lookup shares the two seconds routing allows for this check.
    let reach = reach_of(&url, std::time::Duration::from_millis(1_000)).await;
    if may_send(reach, saved_open_allowed(app), key.is_some()).is_err() {
        return false;
    }
    with_external_key(reqwest::Client::new().get(format!("{}/v1/models", url)), key.as_deref())
        .timeout(std::time::Duration::from_secs(2))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// The cached external-engine state for ROUTING: (model ids, measured tps).
/// Reads the connect-time cache - no network. Empty when nothing connected.
pub fn external_models_cached(app: &AppHandle) -> (Vec<String>, Option<f64>) {
    let Some(p) = external_engine_path(app) else { return (vec![], None) };
    let Ok(raw) = std::fs::read_to_string(p) else { return (vec![], None) };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return (vec![], None) };
    let models = v["models"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| m.as_str().map(String::from)).collect())
        .unwrap_or_default();
    (models, v["tps"].as_f64())
}

#[tauri::command]
pub fn remove_external_engine(app: AppHandle) {
    if let Some(p) = external_engine_path(&app) {
        let _ = std::fs::remove_file(p);
    }
    log::info!("[Engine] external engine removed");
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_pinned_cuda_zip_has_a_size() {
        for (triple, _) in super::CUDA_ZIP_SHA256 {
            assert!(super::CUDA_ZIP_BYTES.iter().any(|(t, b)| t == triple && *b > 100_000_000), "no size pinned for {triple}");
        }
    }

    use super::*;

    #[test]
    fn a_saved_key_is_read_trimmed_and_an_empty_one_is_none() {
        use serde_json::json;
        assert_eq!(key_from(&json!({ "url": "http://h", "key": " yoai-abc " })).as_deref(), Some("yoai-abc"));
        assert_eq!(key_from(&json!({ "url": "http://h", "key": "" })), None);
        assert_eq!(key_from(&json!({ "url": "http://h", "key": null })), None);
        // A config saved before keys existed has no key field.
        assert_eq!(key_from(&json!({ "url": "http://h" })), None);
        assert_eq!(clean_key(Some("  ".into())), None);
        assert_eq!(clean_key(Some(" k ".into())).as_deref(), Some("k"));
    }

    #[test]
    fn the_config_keeps_the_key_with_the_address_and_what_routing_reads() {
        let saved: serde_json::Value = serde_json::from_str(&external_config("http://h:1", Some("k"), Some(12.5), &["m".to_string()], Some(4096), false)).unwrap();
        assert_eq!(saved, serde_json::json!({ "url": "http://h:1", "key": "k", "tps": 12.5, "models": ["m"], "ctx": 4096, "open_allowed": false }));
        let none: serde_json::Value = serde_json::from_str(&external_config("http://h:1", None, None, &[], None, false)).unwrap();
        assert_eq!(key_from(&none), None);
    }

    #[test]
    fn the_key_goes_as_a_bearer_header_and_no_key_sends_none() {
        let c = reqwest::Client::new();
        let with = with_external_key(c.get("http://h/v1/models"), Some("yoai-abc")).build().unwrap();
        assert_eq!(with.headers().get(reqwest::header::AUTHORIZATION).unwrap(), "Bearer yoai-abc");
        let without = with_external_key(c.get("http://h/v1/models"), None).build().unwrap();
        assert!(without.headers().get(reqwest::header::AUTHORIZATION).is_none());
    }

    #[test]
    fn a_refusal_says_whether_a_key_is_missing_or_wrong() {
        use reqwest::StatusCode as S;
        assert_eq!(key_problem(S::UNAUTHORIZED, false), Some(KeyProblem::Needed));
        assert_eq!(key_problem(S::FORBIDDEN, false), Some(KeyProblem::Needed));
        assert_eq!(key_problem(S::UNAUTHORIZED, true), Some(KeyProblem::Refused));
        assert_eq!(key_problem(S::NOT_FOUND, true), None);
        assert_eq!(key_problem(S::OK, false), None);
        assert_eq!(serde_json::to_value(KeyProblem::Needed).unwrap(), "needed");
        assert_eq!(serde_json::to_value(KeyProblem::Refused).unwrap(), "refused");
        assert!(key_problem_in_chat(KeyProblem::Refused).contains("Settings › Engines › Your own server"));
    }

    #[test]
    fn an_address_as_written_is_own_network_away_or_a_name_to_look_up() {
        for own in [
            "http://192.168.1.20:8000", "http://10.0.0.5", "http://172.16.4.4:8080/v1", "http://127.0.0.1:8080", "http://localhost:8080",
            "http://169.254.10.1", "http://100.101.102.103:11434", "http://[::1]:8080", "http://[fd12:3456::1]:8000", "http://[fe80::1]:8000",
            "http://spark:8000", "http://spark.local:8000", "http://box.lan", "http://dgx.tail1234.ts.net:8000", "http://nas.home.arpa",
            "http://[::ffff:192.168.1.20]:8000",
        ] {
            assert_eq!(on_own_network_as_written(own), Some(true), "{own} is on the person's own network");
        }
        for away in ["http://8.8.8.8:8000", "http://172.32.0.1", "http://100.128.0.1", "http://[2001:db8::1]:8000", "http://[::ffff:8.8.8.8]:8000", "http://"] {
            assert_eq!(on_own_network_as_written(away), Some(false), "{away} is not on the person's own network");
        }
        // A name with a public ending says nothing by itself: it is looked up.
        for name in ["http://example.com:8000", "http://user@ai.example.com", "http://box.localdomain"] {
            assert_eq!(on_own_network_as_written(name), None, "{name}");
        }
    }

    #[test]
    fn the_host_and_port_are_read_from_any_form_of_address() {
        assert_eq!(host_and_port("http://Spark.Example.com:8000/v1"), ("spark.example.com".to_string(), 8000));
        assert_eq!(host_and_port("http://user:pw@example.com/v1?x=1"), ("example.com".to_string(), 80));
        assert_eq!(host_and_port("https://example.com"), ("example.com".to_string(), 443));
        assert_eq!(host_and_port("http://[fd12::1]:8000"), ("fd12::1".to_string(), 8000));
        assert_eq!(host_and_port("http://[::1]"), ("::1".to_string(), 80));
    }

    #[test]
    fn a_looked_up_name_is_own_network_only_when_every_address_is() {
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        assert!(all_on_own_network(&[ip("192.168.1.20")]));
        assert!(all_on_own_network(&[ip("192.168.1.20"), ip("fd12::1")]));
        assert!(!all_on_own_network(&[ip("192.168.1.20"), ip("8.8.8.8")]));
        assert!(!all_on_own_network(&[ip("8.8.8.8")]));
        assert!(!all_on_own_network(&[]));
    }

    #[tokio::test]
    async fn https_is_private_anywhere_and_plain_http_only_at_home() {
        let t = std::time::Duration::from_secs(1);
        assert_eq!(reach_of("https://example.com", t).await, Reach::Private);
        assert_eq!(reach_of("http://192.168.1.20:8000", t).await, Reach::Private);
        assert_eq!(reach_of("http://spark.local:8000", t).await, Reach::Private);
        assert_eq!(reach_of("http://8.8.8.8:8000", t).await, Reach::Open);
        // A name that leads nowhere is neither: nothing is sent to it.
        assert_eq!(reach_of("http://no-such-host.invalid:8000", t).await, Reach::NameNotFound);
    }

    #[test]
    fn nothing_goes_to_an_address_that_is_not_private_except_from_a_setup_older_than_the_rule() {
        // Private: with or without a key, whatever the config says.
        for (allowed, key) in [(false, false), (false, true), (true, false), (true, true)] {
            assert_eq!(may_send(Reach::Private, allowed, key), Ok(()));
        }
        // Not private: a new connection is turned away, key or no key.
        assert_eq!(may_send(Reach::Open, false, false), Err(NOT_PRIVATE));
        assert_eq!(may_send(Reach::Open, false, true), Err(NOT_PRIVATE));
        // A server connected before the rule keeps working, but never with a key.
        assert_eq!(may_send(Reach::Open, true, false), Ok(()));
        assert_eq!(may_send(Reach::Open, true, true), Err(NOT_PRIVATE));
        assert_eq!(may_send(Reach::NameNotFound, true, false), Err(NAME_NOT_FOUND));
    }

    #[test]
    fn only_a_config_older_than_the_rule_is_allowed_an_open_address() {
        use serde_json::json;
        // Written before the rule: no field.
        assert!(open_allowed_from(&json!({ "url": "http://example.com:8000", "tps": 12.5, "models": ["m"], "ctx": 4096 })));
        // Written since: what it says. A new connection always says no.
        let new: serde_json::Value = serde_json::from_str(&external_config("http://h:1", None, None, &[], None, false)).unwrap();
        assert!(!open_allowed_from(&new));
        // Kept on a rewrite only while the address is in fact not private.
        assert!(open_allowed_to_save(true, Reach::Open));
        assert!(!open_allowed_to_save(true, Reach::Private));
        assert!(!open_allowed_to_save(false, Reach::Open));
        let kept: serde_json::Value = serde_json::from_str(&external_config("http://h:1", None, None, &[], None, true)).unwrap();
        assert!(open_allowed_from(&kept));
    }

    #[test]
    fn a_load_waits_for_the_engine_only_while_it_is_close() {
        // The first seconds: wait, whatever the download says yet.
        assert_eq!(hold_decision(3.0, None, 0.0), Hold::Wait);
        assert_eq!(hold_decision(14.0, Some((1.0, 0.0)), 1.0), Hold::Wait);
        // Nothing has moved by the time it is judged.
        assert_eq!(hold_decision(15.0, None, 0.0), Hold::GiveUp);
        assert_eq!(hold_decision(20.0, Some((2.0, 40.0)), 40.0), Hold::GiveUp);
        // 2% a second: lands about a minute in. Wait.
        assert_eq!(hold_decision(20.0, Some((0.0, 0.0)), 40.0), Hold::Wait);
        // 0.2% a second: eight minutes. Not waited for.
        assert_eq!(hold_decision(20.0, Some((0.0, 0.0)), 4.0), Hold::GiveUp);
        // A resumed download is judged on what moved since, not on where
        // it started: 60% already there, 1% in 19 s is slow.
        assert_eq!(hold_decision(20.0, Some((1.0, 60.0)), 61.0), Hold::GiveUp);
        // ...and quick when it moves quickly.
        assert_eq!(hold_decision(20.0, Some((1.0, 60.0)), 90.0), Hold::Wait);
        // Never past the cap.
        assert_eq!(hold_decision(180.0, Some((0.0, 0.0)), 99.0), Hold::GiveUp);
    }

    #[test]
    fn tag_version_strips_prefix() {
        // Derived from the pin, never a literal: a bump must not trip this.
        assert_eq!(tag_version(), LLAMA_ENGINE_TAG.trim_start_matches("llama-"));
        // A llama.cpp release ("v1.1.0") or one of its numbered builds ("b12359").
        let v = tag_version();
        let release = v.strip_prefix('v').is_some_and(|n| n.split('.').count() == 3 && n.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())));
        let build = v.strip_prefix('b').is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        assert!(release || build, "{v}: the engine is pinned to a llama.cpp release or a numbered build");
        assert!(!tag_version().contains("llama-"));
    }

    #[test]
    fn base_url_normalization() {
        assert_eq!(normalize_base_url("http://192.168.1.20:8000/v1/"), "http://192.168.1.20:8000");
        assert_eq!(normalize_base_url("http://host:8000/v1"), "http://host:8000");
        assert_eq!(normalize_base_url("https://my.box/llm/"), "https://my.box/llm");
        assert_eq!(normalize_base_url("  http://host:11434  "), "http://host:11434");
    }

    #[test]
    fn cuda_zip_checksums_cover_every_cuda_platform() {
        for triple in ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"] {
            let h = CUDA_ZIP_SHA256.iter().find(|(t, _)| *t == triple).map(|(_, h)| *h).expect(triple);
            assert_eq!(h.len(), 64, "{triple}: not a sha256 hex");
            assert!(h.chars().all(|c| c.is_ascii_hexdigit()), "{triple}: not hex");
        }
    }

    #[test]
    fn download_url_is_release_asset_shaped() {
        if let Some(url) = cuda_download_url() {
            // Shape only, derived from the pin - a bump must not trip this.
            let expected = format!(
                "https://github.com/WeAreFlowsta/Your-Own-AI/releases/download/{}/llama-server-cuda-{}-",
                LLAMA_ENGINE_TAG,
                tag_version()
            );
            assert!(url.starts_with(&expected), "{url} should start with {expected}");
            assert!(url.ends_with(".zip"));
        }
    }
}
