//! The machine check every background job asks, so background work never
//! takes more of the person's computer than it can spare.
//!
//! It reads the WHOLE machine, other programs included: how busy the
//! processor is with programs other than ours, whether memory is short (the
//! give-back watch in `llm.rs`), whether the computer runs on battery, and
//! how long the person has been away from the keyboard and mouse anywhere on
//! the computer. One reading every 10 s, shared by every caller. It also
//! reads whether the connection is metered, for the update download.
//!
//! - **Light** work (syncs, small backups, checks) runs unless memory is short.
//! - **Heavy** work (memory tidying, folder indexing, re-embedding, the import
//!   learner, file hashing, document cards) runs only when the machine is
//!   calm: other programs under 30 % of the processor over two minutes,
//!   memory not short, mains power, and the person away for three minutes.
//!   A heavy job asks again between its units and stops at the next one
//!   when the answer changes.
//!
//! Settings › "Do background work only when my computer is idle" (on by
//! default). Off: heavy work waits only for our own app to be idle and the
//! computer to be on mains power, as before.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;

/// Other programs' share of the whole processor above which heavy work waits.
const HEAVY_OTHERS_CPU_PCT: f32 = 30.0;
/// How long the person must have been away before heavy work starts.
const HEAVY_AWAY_SECS: u64 = 180;
/// The window the processor figure is averaged over (12 readings, 10 s apart).
const CPU_WINDOW: usize = 12;
const TICK: Duration = Duration::from_secs(10);
/// The old rule, when the setting is off: our own app idle this long.
const OWN_IDLE_SECS: i64 = 10 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// Syncs, small backups, checks: runs unless memory is short.
    Light,
    /// Minutes of processor, graphics or disk: runs only on a calm machine.
    Heavy,
    /// Heavy work taken a little at a time (the caller paces itself, a
    /// unit every ten seconds): on mains power, with memory not short and
    /// other programs under the same bar, even while the person is at the
    /// computer.
    HeavySlowly,
}

/// One reading of the machine.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Reading {
    /// Other programs' share of the whole processor, averaged over two
    /// minutes (0-100). None until the first two readings.
    pub others_cpu_pct: Option<f32>,
    /// The give-back watch's verdict (free memory or kernel pressure).
    pub memory_short: bool,
    pub on_battery: bool,
    /// The connection in use is metered (a phone's hotspot, a capped plan,
    /// macOS's Low Data Mode), where the system says; unknown reads as not.
    /// Only the update download weighs it (updater.rs): background work
    /// itself sends nothing.
    pub metered: bool,
    /// Seconds since the person's last input anywhere on the computer.
    /// None where this system does not say (the check then falls back on our
    /// own app's idle).
    pub away_secs: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Go,
    /// Wait, and why, in the words the Activity tray can show.
    Wait(&'static str),
}

/// The rule itself, apart from the readers so it can be tested.
pub fn decide(work: Work, r: &Reading, only_when_idle: bool, own_idle_secs: i64) -> Verdict {
    if r.memory_short {
        return Verdict::Wait("memory is short");
    }
    if work == Work::Light {
        return Verdict::Go;
    }
    if r.on_battery {
        return Verdict::Wait("on battery");
    }
    if work == Work::HeavySlowly {
        return if r.others_cpu_pct.is_some_and(|p| p >= HEAVY_OTHERS_CPU_PCT) { Verdict::Wait("other programs are busy") } else { Verdict::Go };
    }
    if !only_when_idle {
        return if own_idle_secs >= OWN_IDLE_SECS { Verdict::Go } else { Verdict::Wait("in use") };
    }
    if r.others_cpu_pct.is_some_and(|p| p >= HEAVY_OTHERS_CPU_PCT) {
        return Verdict::Wait("other programs are busy");
    }
    match r.away_secs {
        Some(s) if s < HEAVY_AWAY_SECS => Verdict::Wait("the computer is in use"),
        // A question asked in the app shows the person is here even when
        // the keyboard and mouse are still (asked by voice, or sent from
        // another program).
        Some(_) if own_idle_secs < HEAVY_AWAY_SECS as i64 => Verdict::Wait("the computer is in use"),
        Some(_) => Verdict::Go,
        // Unknown on this system: our own app's idle stands in for it.
        None if own_idle_secs < HEAVY_AWAY_SECS as i64 => Verdict::Wait("the computer is in use"),
        None => Verdict::Go,
    }
}

static READING: Mutex<Option<Reading>> = Mutex::new(None);
/// Settings › "Do background work only when my computer is idle", read at
/// every tick so a job deep in any module can ask without an app handle.
static ONLY_WHEN_IDLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Jobs held right now and why: what the Activity tray shows.
static HELD: Mutex<BTreeMap<String, &'static str>> = Mutex::new(BTreeMap::new());

/// The latest reading (a calm default until the first one: a job asked in
/// the first seconds of a session waits for the first tick instead).
pub fn reading() -> Option<Reading> {
    READING.lock().ok().and_then(|r| r.clone())
}

/// A test's own reading of the machine (None: no reading, as before the
/// first one).
#[cfg(test)]
pub(crate) fn set_reading_for_test(r: Option<Reading>) {
    *READING.lock().unwrap_or_else(|e| e.into_inner()) = r;
}

fn only_when_idle(app: &AppHandle) -> bool {
    use tauri_plugin_store::StoreExt;
    app.store("settings.json")
        .ok()
        .and_then(|s| s.get("backgroundOnlyWhenIdle"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

/// May `job` run now? Records the answer so the Activity tray can say what
/// waits and why. Before the first reading, heavy work waits.
pub fn may_run(work: Work, job: &str) -> bool {
    let only = ONLY_WHEN_IDLE.load(std::sync::atomic::Ordering::Relaxed);
    let verdict = match reading() {
        Some(r) => decide(work, &r, only, own_idle_for_the_rule()),
        None if work == Work::Light => Verdict::Go,
        None => Verdict::Wait("checking the computer"),
    };
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    match verdict {
        Verdict::Go => {
            held.remove(job);
            true
        }
        Verdict::Wait(why) => {
            if held.insert(job.to_string(), why) != Some(why) {
                log::info!("[machine] {job} waits: {why}");
            }
            false
        }
    }
}

/// The same answer without recording the job as held: for upkeep the person
/// never sees (the 0.7 conductor's memory restart), which must not put a
/// line in the Activity tray.
pub fn would_run(work: Work) -> bool {
    let only = ONLY_WHEN_IDLE.load(std::sync::atomic::Ordering::Relaxed);
    match reading() {
        Some(r) => decide(work, &r, only, own_idle_for_the_rule()) == Verdict::Go,
        None => work == Work::Light,
    }
}

/// Why `job` is waiting, when it is.
pub fn held_reason(job: &str) -> Option<&'static str> {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).get(job).copied()
}

/// A job that finished or gave up is no longer held.
pub fn done(job: &str) {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).remove(job);
}

/// The same question from the front end's own background jobs (the import
/// learner, document cards, memory from earlier conversations).
#[tauri::command]
pub fn machine_may_run(heavy: bool, job: String) -> bool {
    may_run(if heavy { Work::Heavy } else { Work::Light }, &job)
}

#[tauri::command]
pub fn machine_done(job: String) {
    done(&job);
}

#[derive(serde::Serialize)]
pub struct MachineStatus {
    pub reading: Option<Reading>,
    /// (job, why) for each job waiting for the computer.
    pub held: Vec<(String, String)>,
}

/// For the Activity tray: what waits for the computer, and the reading.
#[tauri::command]
pub fn machine_status() -> MachineStatus {
    let held = HELD.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(j, w)| (j.to_string(), w.to_string())).collect();
    MachineStatus { reading: reading(), held }
}

/// Start the reading loop (once, at launch).
pub fn start(app: &AppHandle) {
    // A session starts "in use": our own idle clock counts from launch, not
    // from the first chat (before, the app read as idle 30 min after launch
    // with the person reading or typing).
    note_activity();
    let app = app.clone();
    std::thread::Builder::new()
        .name("machine-check".into())
        .spawn(move || {
            let mut cpu = CpuSampler::new();
            let mut input = InputIdle::new();
            let mut battery_at: Option<std::time::Instant> = None;
            let mut battery = false;
            let mut metered = false;
            let mut said: Option<(bool, bool)> = None;
            loop {
                let others = cpu.sample();
                let away = input.away_secs();
                // Battery spawns a program on macOS and Windows: once a minute,
                // with the connection's cost.
                if battery_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
                    battery = on_battery();
                    metered = connection_metered();
                    battery_at = Some(std::time::Instant::now());
                    // One line at the start and at each change: what this
                    // system's readers say.
                    if said != Some((battery, metered)) {
                        log::info!("[machine] on battery: {battery}, metered connection: {metered}, away from the computer: {away:?} s");
                        said = Some((battery, metered));
                    }
                }
                let r = Reading { others_cpu_pct: others, memory_short: crate::llm::machine_short_now(), on_battery: battery, metered, away_secs: away };
                if let Ok(mut slot) = READING.lock() {
                    *slot = Some(r);
                }
                ONLY_WHEN_IDLE.store(only_when_idle(&app), std::sync::atomic::Ordering::Relaxed);
                std::thread::sleep(TICK);
            }
        })
        .ok();
}

/// Other programs' share of the whole processor: the machine's busy share
/// minus our own process tree's (the app, its engines, conductors and key
/// stores), averaged over `CPU_WINDOW` readings. Ours is left out so a heavy
/// job of ours never reads as "the machine is busy" and stops itself.
struct CpuSampler {
    sys: sysinfo::System,
    window: std::collections::VecDeque<f32>,
    primed: bool,
}

impl CpuSampler {
    fn new() -> Self {
        Self { sys: sysinfo::System::new(), window: Default::default(), primed: false }
    }

    fn sample(&mut self) -> Option<f32> {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate};
        self.sys.refresh_cpu_usage();
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu());
        if !self.primed {
            // The first refresh has no interval to measure over.
            self.primed = true;
            return None;
        }
        let cores = self.sys.cpus().len().max(1) as f32;
        let me = sysinfo::Pid::from_u32(std::process::id());
        let ours: f32 = self
            .sys
            .processes()
            .values()
            .filter(|p| p.pid() == me || descends_from(&self.sys, p, me))
            .map(|p| p.cpu_usage())
            .sum::<f32>()
            / cores;
        let others = (self.sys.global_cpu_usage() - ours).clamp(0.0, 100.0);
        self.window.push_back(others);
        while self.window.len() > CPU_WINDOW {
            self.window.pop_front();
        }
        Some(self.window.iter().sum::<f32>() / self.window.len() as f32)
    }
}

/// Whether `p` is a child, grandchild... of `root` (bounded: a cycle or a
/// deep tree stops the walk).
fn descends_from(sys: &sysinfo::System, p: &sysinfo::Process, root: sysinfo::Pid) -> bool {
    let mut cur = p.parent();
    for _ in 0..8 {
        match cur {
            Some(pid) if pid == root => return true,
            Some(pid) => cur = sys.process(pid).and_then(|q| q.parent()),
            None => return false,
        }
    }
    false
}

/// Seconds since the person's last keyboard or mouse input anywhere on the
/// computer, where the system says. Linux keeps one session-bus connection
/// across readings (made again after an error).
struct InputIdle {
    #[cfg(target_os = "linux")]
    bus: Option<zbus::blocking::Connection>,
}

impl InputIdle {
    fn new() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            bus: None,
        }
    }

    fn away_secs(&mut self) -> Option<u64> {
        // The UI harness tests the background work a person at the computer
        // holds back (the full pass and the 0.6 stop): a debug build may be
        // told how long nobody has touched it. A release build never reads it.
        #[cfg(debug_assertions)]
        if let Some(s) = std::env::var("YOAI_TEST_AWAY_SECS").ok().and_then(|v| v.trim().parse::<u64>().ok()) {
            return Some(s);
        }
        #[cfg(target_os = "linux")]
        {
            if self.bus.is_none() {
                self.bus = zbus::blocking::Connection::session().ok();
            }
            let got = self.bus.as_ref().and_then(linux_away_secs);
            if got.is_none() {
                self.bus = None;
            }
            got
        }
        #[cfg(not(target_os = "linux"))]
        {
            away_secs()
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn away_secs() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        macos_away_secs()
    }
    #[cfg(target_os = "windows")]
    {
        windows_away_secs()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// GNOME (Wayland or X11) answers on its idle monitor, in milliseconds; KDE
/// and others answer on the freedesktop screensaver interface, in seconds.
#[cfg(target_os = "linux")]
fn linux_away_secs(conn: &zbus::blocking::Connection) -> Option<u64> {
    if let Ok(reply) = conn.call_method(
        Some("org.gnome.Mutter.IdleMonitor"),
        "/org/gnome/Mutter/IdleMonitor/Core",
        Some("org.gnome.Mutter.IdleMonitor"),
        "GetIdletime",
        &(),
    ) {
        if let Ok(ms) = reply.body().deserialize::<u64>() {
            return Some(ms / 1000);
        }
    }
    let reply = conn
        .call_method(Some("org.freedesktop.ScreenSaver"), "/org/freedesktop/ScreenSaver", Some("org.freedesktop.ScreenSaver"), "GetSessionIdleTime", &())
        .ok()?;
    reply.body().deserialize::<u32>().ok().map(u64::from)
}

#[cfg(target_os = "macos")]
fn macos_away_secs() -> Option<u64> {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }
    // kCGEventSourceStateHIDSystemState = 1, kCGAnyInputEventType = !0.
    // SAFETY: a pure query with plain arguments.
    let s = unsafe { CGEventSourceSecondsSinceLastEventType(1, u32::MAX) };
    (s.is_finite() && s >= 0.0).then_some(s as u64)
}

#[cfg(target_os = "windows")]
fn windows_away_secs() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: the struct is sized as the call requires.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    // Both are milliseconds since boot, wrapping together at 49.7 days.
    let now = unsafe { GetTickCount() };
    Some(u64::from(now.wrapping_sub(info.dwTime)) / 1000)
}

/// Whether the connection in use is metered, where this system says.
fn connection_metered() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux_metered()
    }
    #[cfg(target_os = "windows")]
    {
        windows_metered()
    }
    #[cfg(target_os = "macos")]
    {
        mac_path::metered()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        false
    }
}

/// NetworkManager's verdict for the connection in use; no NetworkManager
/// reads as not metered.
#[cfg(target_os = "linux")]
fn linux_metered() -> bool {
    let Ok(bus) = zbus::blocking::Connection::system() else { return false };
    let Ok(nm) = zbus::blocking::Proxy::new(&bus, "org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager", "org.freedesktop.NetworkManager") else {
        return false;
    };
    nm.get_property::<u32>("Metered").is_ok_and(nm_metered)
}

/// NetworkManager's `NMMetered`: 1 yes and 3 guessed yes are metered; 0
/// unknown, 2 no and 4 guessed no are not.
#[cfg(any(target_os = "linux", test))]
fn nm_metered(v: u32) -> bool {
    matches!(v, 1 | 3)
}

/// The internet connection's cost: a fixed or variable plan, roaming, or
/// over its data limit.
#[cfg(target_os = "windows")]
fn windows_metered() -> bool {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    let Ok(cost) = NetworkInformation::GetInternetConnectionProfile().and_then(|p| p.GetConnectionCost()) else {
        return false;
    };
    let kind = cost.NetworkCostType().unwrap_or(NetworkCostType::Unknown);
    kind == NetworkCostType::Fixed || kind == NetworkCostType::Variable || cost.Roaming().unwrap_or(false) || cost.OverDataLimit().unwrap_or(false)
}

/// macOS says whether the path in use is expensive (a phone's hotspot,
/// cellular) or constrained (Low Data Mode). One monitor for the life of the
/// app; the system calls it when the path changes.
#[cfg(target_os = "macos")]
mod mac_path {
    use std::ffi::{c_char, c_void};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Once;

    static METERED: AtomicBool = AtomicBool::new(false);
    static START: Once = Once::new();

    #[link(name = "Network", kind = "framework")]
    extern "C" {
        fn nw_path_monitor_create() -> *mut c_void;
        fn nw_path_monitor_set_queue(monitor: *mut c_void, queue: *mut c_void);
        fn nw_path_monitor_set_update_handler(monitor: *mut c_void, handler: &block2::Block<dyn Fn(*mut c_void)>);
        fn nw_path_monitor_start(monitor: *mut c_void);
        fn nw_path_is_expensive(path: *mut c_void) -> bool;
        fn nw_path_is_constrained(path: *mut c_void) -> bool;
    }
    extern "C" {
        fn dispatch_queue_create(label: *const c_char, attr: *mut c_void) -> *mut c_void;
    }

    pub fn metered() -> bool {
        START.call_once(|| {
            // SAFETY: plain Network.framework and libdispatch calls; the
            // monitor, its queue and its handler live as long as the app.
            unsafe {
                let monitor = nw_path_monitor_create();
                if monitor.is_null() {
                    return;
                }
                let queue = dispatch_queue_create(c"net.yourownai.network-path".as_ptr(), std::ptr::null_mut());
                let handler = block2::RcBlock::new(|path: *mut c_void| {
                    // SAFETY: the system hands the handler a live path.
                    let m = unsafe { nw_path_is_expensive(path) || nw_path_is_constrained(path) };
                    METERED.store(m, Ordering::Relaxed);
                });
                nw_path_monitor_set_queue(monitor, queue);
                nw_path_monitor_set_update_handler(monitor, &handler);
                std::mem::forget(handler);
                nw_path_monitor_start(monitor);
            }
        });
        METERED.load(Ordering::Relaxed)
    }
}

// ── The app's own idle clock, and the battery ─────────────────────────

static LAST_ACTIVITY_MS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Called on every chat turn (in-app and over :11435): the app is busy.
pub fn note_activity() {
    LAST_ACTIVITY_MS.store(clock_ms(), std::sync::atomic::Ordering::Relaxed);
}

fn clock_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// On battery, not plugged in: background work waits. Best effort per
/// platform; unknown = plugged in.
pub fn on_battery() -> bool {
    // The UI harness tests what a computer on battery holds back: a debug
    // build may be told it is on one. A release build never reads it.
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("YOAI_TEST_ON_BATTERY") {
        return v.trim() == "1";
    }
    #[cfg(target_os = "linux")]
    {
        let Ok(rd) = std::fs::read_dir("/sys/class/power_supply") else { return false };
        let read = |p: &std::path::Path, f: &str| std::fs::read_to_string(p.join(f)).unwrap_or_default().trim().to_string();
        let supplies: Vec<LinuxSupply> = rd
            .flatten()
            .map(|e| {
                let p = e.path();
                LinuxSupply { kind: read(&p, "type"), scope: read(&p, "scope"), status: read(&p, "status"), online: read(&p, "online") }
            })
            .collect();
        linux_on_battery(&supplies)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("pmset")
            .args(["-g", "batt"])
            .output()
            .ok()
            .map(|o| pmset_on_battery(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or(false)
    }
    #[cfg(target_os = "windows")]
    {
        // Once a minute for the life of the app: without the no-window flag
        // this is a console window on the screen every minute.
        crate::mcp::quiet(std::process::Command::new("powershell").args(["-NoProfile", "-Command", "(Get-CimInstance Win32_Battery).BatteryStatus"]))
            .output()
            .ok()
            .map(|o| windows_battery_status_discharging(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or(false)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// `/sys/class/power_supply/BAT*/status`: "Discharging" means on battery.
pub fn linux_status_discharging(status: &str) -> bool {
    status.trim().eq_ignore_ascii_case("discharging")
}

/// One entry of `/sys/class/power_supply`, as its files read (empty where
/// the entry has no such file).
#[derive(Debug, Clone, Default)]
pub struct LinuxSupply {
    pub kind: String,
    pub scope: String,
    pub status: String,
    pub online: String,
}

/// On battery, from every entry of `/sys/class/power_supply`. The
/// computer's own battery draining counts only while no charger is
/// connected: a battery held at a charge limit reads "Discharging" with the
/// charger in (a field report, 2026-12-23: a tablet kept between 55 and 60
/// percent never read its conversations). A mouse's or a headset's battery
/// (scope "Device") is not the computer's and says nothing.
pub fn linux_on_battery(supplies: &[LinuxSupply]) -> bool {
    let charger_in = supplies.iter().any(|s| s.kind != "Battery" && s.scope != "Device" && s.online.trim() == "1");
    let draining = supplies.iter().any(|s| s.kind == "Battery" && s.scope != "Device" && linux_status_discharging(&s.status));
    draining && !charger_in
}

/// `pmset -g batt`: "Now drawing from 'Battery Power'" means on battery.
pub fn pmset_on_battery(out: &str) -> bool {
    out.contains("'Battery Power'")
}

/// `Win32_Battery.BatteryStatus`: 1 = discharging; anything else (2 = AC,
/// 3-11 charging states, no battery) counts as plugged in.
pub fn windows_battery_status_discharging(out: &str) -> bool {
    out.lines().any(|l| l.trim() == "1")
}

/// Our own app's idle seconds, for the machine check's fallback where the
/// system does not say how long the person has been away.
pub(crate) fn own_idle_secs() -> i64 {
    idle_for_secs()
}

/// The same, for the rule above. A debug build told how long nobody has
/// touched the computer (the UI harness) is told the same about the app.
/// A release build never reads it.
fn own_idle_for_the_rule() -> i64 {
    #[cfg(debug_assertions)]
    if let Some(s) = std::env::var("YOAI_TEST_AWAY_SECS").ok().and_then(|v| v.trim().parse::<i64>().ok()) {
        return s;
    }
    idle_for_secs()
}

fn idle_for_secs() -> i64 {
    let last = LAST_ACTIVITY_MS.load(std::sync::atomic::Ordering::Relaxed);
    if last == 0 {
        return i64::MAX; // never used since start: idle
    }
    (clock_ms() - last) / 1000
}

#[cfg(test)]
mod tests {
    use super::{decide, linux_on_battery, linux_status_discharging, pmset_on_battery, windows_battery_status_discharging, LinuxSupply, Reading, Verdict, Work};

    fn calm() -> Reading {
        Reading { others_cpu_pct: Some(5.0), memory_short: false, on_battery: false, metered: false, away_secs: Some(600) }
    }

    #[test]
    fn network_managers_yes_and_guessed_yes_are_metered() {
        assert!(super::nm_metered(1) && super::nm_metered(3));
        assert!(!super::nm_metered(0) && !super::nm_metered(2) && !super::nm_metered(4));
    }

    #[test]
    fn a_metered_connection_does_not_hold_background_work() {
        let r = Reading { metered: true, ..calm() };
        assert_eq!(decide(Work::Heavy, &r, true, 3600), Verdict::Go);
    }

    #[test]
    fn a_question_asked_in_the_app_holds_heavy_work_while_the_keyboard_is_still() {
        // Away by the system's clock for ten minutes, and a question was
        // asked in the app half a minute ago.
        assert_eq!(decide(Work::Heavy, &calm(), true, 30), Verdict::Wait("the computer is in use"));
        assert_eq!(decide(Work::Heavy, &calm(), true, 180), Verdict::Go);
        // The app never used since it started counts as idle.
        assert_eq!(decide(Work::Heavy, &calm(), true, i64::MAX), Verdict::Go);
    }

    #[test]
    fn a_calm_machine_runs_heavy_work() {
        assert_eq!(decide(Work::Heavy, &calm(), true, 3600), Verdict::Go);
    }

    #[test]
    fn other_programs_hold_heavy_work_but_not_light() {
        let r = Reading { others_cpu_pct: Some(45.0), ..calm() };
        assert_eq!(decide(Work::Heavy, &r, true, 3600), Verdict::Wait("other programs are busy"));
        assert_eq!(decide(Work::Light, &r, true, 0), Verdict::Go);
    }

    #[test]
    fn the_person_at_the_computer_holds_heavy_work_even_when_our_app_is_idle() {
        let r = Reading { away_secs: Some(20), ..calm() };
        assert_eq!(decide(Work::Heavy, &r, true, 3600), Verdict::Wait("the computer is in use"));
    }

    #[test]
    fn short_memory_holds_everything() {
        let r = Reading { memory_short: true, ..calm() };
        assert_eq!(decide(Work::Light, &r, true, 3600), Verdict::Wait("memory is short"));
        assert_eq!(decide(Work::Heavy, &r, false, 3600), Verdict::Wait("memory is short"));
    }

    #[test]
    fn heavy_work_taken_slowly_runs_while_the_person_works_on_mains() {
        let at_the_computer = Reading { away_secs: Some(5), ..calm() };
        assert_eq!(decide(Work::Heavy, &at_the_computer, true, 0), Verdict::Wait("the computer is in use"));
        assert_eq!(decide(Work::HeavySlowly, &at_the_computer, true, 0), Verdict::Go);
        assert_eq!(decide(Work::HeavySlowly, &at_the_computer, false, 0), Verdict::Go);
        assert_eq!(decide(Work::HeavySlowly, &Reading { on_battery: true, ..at_the_computer.clone() }, true, 0), Verdict::Wait("on battery"));
        assert_eq!(decide(Work::HeavySlowly, &Reading { memory_short: true, ..at_the_computer.clone() }, true, 0), Verdict::Wait("memory is short"));
        assert_eq!(decide(Work::HeavySlowly, &Reading { others_cpu_pct: Some(55.0), ..at_the_computer }, true, 0), Verdict::Wait("other programs are busy"));
    }

    #[test]
    fn battery_holds_heavy_work() {
        let r = Reading { on_battery: true, ..calm() };
        assert_eq!(decide(Work::Heavy, &r, true, 3600), Verdict::Wait("on battery"));
        assert_eq!(decide(Work::Light, &r, true, 0), Verdict::Go);
    }

    #[test]
    fn unknown_input_falls_back_on_our_own_idle() {
        let r = Reading { away_secs: None, ..calm() };
        assert_eq!(decide(Work::Heavy, &r, true, 30), Verdict::Wait("the computer is in use"));
        assert_eq!(decide(Work::Heavy, &r, true, 600), Verdict::Go);
    }

    #[test]
    fn with_the_setting_off_only_our_app_and_power_count() {
        let busy = Reading { others_cpu_pct: Some(90.0), away_secs: Some(1), ..calm() };
        assert_eq!(decide(Work::Heavy, &busy, false, 11 * 60), Verdict::Go);
        assert_eq!(decide(Work::Heavy, &busy, false, 60), Verdict::Wait("in use"));
    }

    /// This computer's own figures (run by hand: `cargo test --lib -- --ignored live_machine --nocapture`).
    #[test]
    #[ignore]
    fn live_machine_reads_this_computer() {
        let mut cpu = super::CpuSampler::new();
        let mut input = super::InputIdle::new();
        assert_eq!(cpu.sample(), None, "the first reading has no interval yet");
        std::thread::sleep(std::time::Duration::from_secs(2));
        let others = cpu.sample();
        let away = input.away_secs();
        println!("others' processor {others:?} %, away {away:?} s, battery {}, metered {}", super::on_battery(), super::connection_metered());
        assert!(others.is_some_and(|p| (0.0..=100.0).contains(&p)));
        if cfg!(target_os = "linux") && std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("GNOME")) {
            assert!(away.is_some(), "GNOME's idle monitor answers");
        }
    }

    /// Another program busy on half the processor holds heavy work; the same
    /// load inside our own process tree does not (run by hand:
    /// `cargo test --lib -- --ignored live_machine_tells --nocapture`).
    #[cfg(unix)]
    #[test]
    #[ignore]
    fn live_machine_tells_other_programs_from_ours() {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let n = cores.div_ceil(2) + 1;
        let read = |s: &mut super::CpuSampler| {
            let mut last = None;
            for _ in 0..4 {
                std::thread::sleep(std::time::Duration::from_secs(2));
                last = s.sample();
            }
            last.unwrap_or(0.0)
        };
        // Detached (the shell exits, the loops are adopted by init): another program.
        let _ = std::process::Command::new("bash").arg("-c").arg(format!("for i in $(seq {n}); do (exec -a yoai-test-hog bash -c 'while :; do :; done' &) ; done")).status();
        let mut s = super::CpuSampler::new();
        s.sample();
        let others = read(&mut s);
        // Anchored: only the loops' own command lines start with the name.
        let _ = std::process::Command::new("pkill").args(["-f", "^yoai-test-hog"]).status();
        println!("other programs busy on {n} of {cores} threads: others {others:.1} %");
        assert!(others >= super::HEAVY_OTHERS_CPU_PCT, "another program's load counts ({others:.1} %)");
        let r = Reading { others_cpu_pct: Some(others), ..calm() };
        assert_eq!(decide(Work::Heavy, &r, true, 3600), Verdict::Wait("other programs are busy"));
        // The same load as our own children: left out.
        let mut ours: Vec<std::process::Child> = (0..n).map(|_| std::process::Command::new("sh").arg("-c").arg("while :; do :; done").spawn().expect("a loop")).collect();
        let mut s = super::CpuSampler::new();
        s.sample();
        let others = read(&mut s);
        for c in ours.iter_mut() {
            let _ = c.kill();
        }
        println!("our own children busy on {n} of {cores} threads: others {others:.1} %");
        assert!(others < super::HEAVY_OTHERS_CPU_PCT, "our own load is left out ({others:.1} %)");
    }

    #[test]
    fn the_processor_figure_starts_unknown_and_does_not_hold() {
        let r = Reading { others_cpu_pct: None, ..calm() };
        assert_eq!(decide(Work::Heavy, &r, true, 3600), Verdict::Go);
    }

    #[test]
    fn the_battery_parsers_read_each_platform() {
        assert!(linux_status_discharging("Discharging\n"));
        assert!(!linux_status_discharging("Charging\n") && !linux_status_discharging("Full") && !linux_status_discharging(""));
        assert!(pmset_on_battery("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=123)\t87%; discharging; 3:10 remaining present: true"));
        assert!(!pmset_on_battery("Now drawing from 'AC Power'\n -InternalBattery-0\t100%; charged; 0:00 remaining present: true"));
        assert!(windows_battery_status_discharging("\n1\n"));
        assert!(!windows_battery_status_discharging("2\n") && !windows_battery_status_discharging(""));
    }

    #[test]
    fn a_battery_held_at_a_charge_limit_with_the_charger_in_is_not_on_battery() {
        let s = |kind: &str, scope: &str, status: &str, online: &str| LinuxSupply { kind: kind.into(), scope: scope.into(), status: status.into(), online: online.into() };
        // Unplugged laptop.
        assert!(linux_on_battery(&[s("Mains", "", "", "0"), s("Battery", "System", "Discharging", "")]));
        assert!(linux_on_battery(&[s("Battery", "", "Discharging", "")]), "no charger entry at all");
        // Plugged in: charging, full, or held at a limit.
        assert!(!linux_on_battery(&[s("Mains", "", "", "1"), s("Battery", "System", "Charging", "")]));
        assert!(!linux_on_battery(&[s("Mains", "", "", "1"), s("Battery", "System", "Not charging", "")]));
        assert!(!linux_on_battery(&[s("Mains", "", "", "1"), s("Battery", "System", "Discharging", "")]), "held at a charge limit");
        assert!(!linux_on_battery(&[s("USB", "", "", "1"), s("Battery", "", "Discharging", "")]), "charged over USB-C");
        assert!(linux_on_battery(&[s("USB", "", "", "0"), s("Mains", "", "", "0"), s("Battery", "", "Discharging", "")]));
        // A desktop with a wireless mouse is not on battery; a laptop on
        // battery with one still is.
        assert!(!linux_on_battery(&[s("Battery", "Device", "Discharging", "")]));
        assert!(linux_on_battery(&[s("Battery", "Device", "Discharging", "1"), s("Battery", "System", "Discharging", "")]));
        assert!(!linux_on_battery(&[]));
    }
}
