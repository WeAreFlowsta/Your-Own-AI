/**
 * LLM Module - llama.cpp Integration
 * 
 * This module uses llama.cpp Rust bindings to run local AI models.
 * No external binaries needed - everything is embedded in the app.
 * 
 * Features:
 * - Load and run GGUF models
 * - Model download from Hugging Face
 * - Model management (list, delete)
 * - Chat completion with streaming
 */

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_shell::ShellExt;
use tauri_plugin_shell::process::CommandChild;
use tokio::sync::Mutex;

/// Chat server port. The embedding (:8091, `embed_port()`) and utility
/// (:8092, `util_port()`) servers have their own consts further down.
pub(crate) fn chat_port() -> String { crate::ports::chat().to_string() }
/// The port of a seat's chat engine.
pub(crate) fn seat_port(seat: usize) -> String { crate::ports::seat(seat).to_string() }

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct LocalModel {
    pub name: String,
    pub size: String,
    pub size_bytes: u64,
    pub parameter_size: String,
    pub quantization: String,
    pub modified_at: Option<String>,
    /// Set when the file does not read as a model (a half-copied download,
    /// a corrupted file): the reason, for the UI's "this file is damaged"
    /// card. A damaged file is never loaded, routed to, or offered in a
    /// picker - only shown, so it can be deleted and fetched again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damaged: Option<String>,
    /// A sharded model: how many files make it up (`name` is the first
    /// shard, the one the engine loads; `size_bytes` is the whole set).
    /// Absent for single-file models.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shard_count: Option<u32>,
    /// The registered speed-up (speculative-decoding) file beside this
    /// model, when present and sound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
    /// sha256 of the file when the app has hashed it (the answer-fingerprint
    /// cache). The models page compares it with the catalog's pinned hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SystemInfo {
    pub total_memory_gb: f64,
    pub used_memory_gb: f64,
    /// What the OS would hand a new allocation now - the figure the fit
    /// grader uses (vm_stat on macOS; strict free pages sit near zero on
    /// a settled Mac). Display reads this so it cannot disagree with a grade.
    pub available_memory_gb: f64,
    pub cpu_count: usize,
    pub cpu_brand: String,
    pub os_name: String,
    pub os_version: String,
    pub gpu_name: Option<String>,
    pub total_vram_gb: Option<f64>,
    /// True when the GPU shares system RAM (Intel/AMD integrated). Apple
    /// Silicon's unified memory is deliberately NOT flagged - Metal is fast
    /// there and its budget above is already a conservative slice.
    pub gpu_integrated: bool,
    /// Discrete graphics cards (the Fine-tune "Graphics cards" row shows from two).
    #[serde(default)]
    pub gpu_count: usize,
}

/// The first seat: the chat engine the app has always had.
pub(crate) const FIRST: usize = 0;
/// The second seat: a second chat engine, for a model kept ready beside
/// the first when the computer has room.
pub(crate) const SECOND: usize = 1;

/// One chat engine and the model it holds. The app has two seats; a model
/// is loaded into one of them.
pub struct Seat {
    pub current_model: Mutex<Option<String>>, // Currently loaded model filename
    /// Model a load is IN FLIGHT for. `current_model` is only written once a
    /// load completes, so for the whole load window (20s+ for big models) a
    /// concurrent route would otherwise see no incumbent - the keep-loaded
    /// rule can't protect a model it doesn't know about, and a bigger model
    /// can hijack the pick mid-load (seen live on the 4060 Ti: Muse 30B
    /// picked 3s into a Qwythos load for "why is the sky blue").
    pub loading_model: Mutex<Option<String>>,
    /// Multimodal projector (mmproj) filename the server was started with, if the
    /// current model had a paired projector downloaded - i.e. the server can see
    /// images this run. `None` = text-only.
    pub current_mmproj: Mutex<Option<String>>,
    pub server_process: Mutex<Option<CommandChild>>, // llama-server process
    pub is_server_running: Mutex<bool>,
    /// Which engine backend the RUNNING chat server was spawned with
    /// ("cuda" | "bundled") - the Engines card reports the truth of what's
    /// serving right now, not just what's installed.
    pub spawned_backend: Mutex<Option<String>>,
}

impl Seat {
    fn new() -> Self {
        Self {
            current_model: Mutex::new(None),
            loading_model: Mutex::new(None),
            current_mmproj: Mutex::new(None),
            server_process: Mutex::new(None),
            is_server_running: Mutex::new(false),
            spawned_backend: Mutex::new(None),
        }
    }
}

/// What is known of a seat's engine without waiting for a lock: read from
/// places that have no way to wait (an engine's output watcher, a sizing
/// sum). One record for each seat.
pub(crate) struct SeatFlags {
    /// The context size the engine was last started with - the truth the
    /// agent bridge must tell the agent (an inflated context_window in its
    /// config stops its own compaction from ever firing).
    pub ctx_size: std::sync::atomic::AtomicU32,
    /// The process id of the engine this app started and has not seen end
    /// (0: none). Text goes to the engine's port only while this is set:
    /// with no engine of ours there, whatever listens on that port is
    /// someone else's program (a developer's web server, a proxy), and it
    /// is sent nothing.
    pub pid: std::sync::atomic::AtomicU32,
    /// Free graphics memory right after the model's load, in MiB (0 = not
    /// measured): what the idle unload compares against to tell another
    /// program's use of the card from our own model filling it.
    pub free_after_load_mib: std::sync::atomic::AtomicU64,
    /// Set when the engine exits during a load - it failed to fit (out of
    /// GPU memory) or otherwise died. The start watches it to turn a dead
    /// engine into a clear error instead of a silent hang.
    pub load_failed: std::sync::atomic::AtomicBool,
    /// Whether this spawn has produced ANY output line. An engine that
    /// stays completely silent (antivirus holding the binary, GPU init
    /// hanging in the driver) looks identical to a slow load - this lets
    /// the wait loop say so in the log (GTX 960M field case: total silence).
    pub any_output: std::sync::atomic::AtomicBool,
    /// Whether the dying engine's output showed MEMORY exhaustion.
    /// Distinguishes a genuine too-large model from an engine crash - a
    /// crashing engine reported as "model too large" sent people hunting
    /// for smaller models that would never help.
    pub load_oom: std::sync::atomic::AtomicBool,
    /// 0 = not seen; 1 = cuda-arch; 2 = vulkan-driver.
    pub device_unsupported: std::sync::atomic::AtomicU8,
    /// Whether the dying engine could not OPEN the model file at all: a
    /// disk or path condition, never reported (or cached) as "too large".
    pub open_failed: std::sync::atomic::AtomicBool,
    /// Whether the engine REJECTED the model file itself (a conversion
    /// newer than the engine, a bad conversion, a download that stitched
    /// two revisions together). File-specific: it must never feed the GPU
    /// crash ladder (field 08-24: two rejections of one bad file laddered
    /// CUDA out on a healthy machine).
    pub model_rejected: std::sync::atomic::AtomicBool,
    /// Whether the operating system's program loader refused the engine
    /// binary itself. No model can load until the OS or the app changes,
    /// so it must never read as "too large", "crashed" or "too slow".
    pub loader_refused: std::sync::atomic::AtomicBool,
    /// What this seat's engine holds on the graphics card, in MiB (0: none
    /// or not known): the estimate from the moment of the load, then the
    /// measured figure. The other seat's sums read it, so one seat's model
    /// is never taken for another program's use of the card.
    pub held_vram_mib: std::sync::atomic::AtomicU64,
    /// What this seat's engine holds in the computer's own memory, in MiB.
    pub held_ram_mib: std::sync::atomic::AtomicU64,
    // What the next load into this seat is asked for. Each is read once, by
    // that load. They are kept for each seat so a load into one seat never
    // takes what was asked of the other.
    /// A context the NEXT spawn must reach at least (set by `ensure_context`
    /// after it checked the machine can afford it; consumed by the spawn).
    /// Lets a turn that outgrows the running context reload with more room
    /// instead of failing with a 400.
    pub min_ctx_next_load: std::sync::atomic::AtomicU32,
    /// The most conversation room the next load into this seat may take (0:
    /// no limit). A model kept beside another is given the room its turn
    /// needs, not all it could hold, so that both fit. A room the load is
    /// asked to reach at least (`min_ctx_next_load`) comes first, and so
    /// does the person's own fine-tune setting.
    pub max_ctx_next_load: std::sync::atomic::AtomicU32,
    /// Set by an engine change so the next `load_model` of the already-loaded
    /// model really reloads it (on the engine that now applies) instead of
    /// short-circuiting. Field 08-26: switching a model to MLX, removing the
    /// engine, and installing CUDA all "took effect next launch" while the UI
    /// implied now.
    pub force_reload_next: std::sync::atomic::AtomicBool,
    pub force_gguf_next_load: std::sync::atomic::AtomicBool,
}

impl SeatFlags {
    const fn new() -> Self {
        Self {
            ctx_size: std::sync::atomic::AtomicU32::new(0),
            pid: std::sync::atomic::AtomicU32::new(0),
            free_after_load_mib: std::sync::atomic::AtomicU64::new(0),
            load_failed: std::sync::atomic::AtomicBool::new(false),
            any_output: std::sync::atomic::AtomicBool::new(false),
            load_oom: std::sync::atomic::AtomicBool::new(false),
            device_unsupported: std::sync::atomic::AtomicU8::new(0),
            open_failed: std::sync::atomic::AtomicBool::new(false),
            model_rejected: std::sync::atomic::AtomicBool::new(false),
            loader_refused: std::sync::atomic::AtomicBool::new(false),
            held_vram_mib: std::sync::atomic::AtomicU64::new(0),
            held_ram_mib: std::sync::atomic::AtomicU64::new(0),
            min_ctx_next_load: std::sync::atomic::AtomicU32::new(0),
            max_ctx_next_load: std::sync::atomic::AtomicU32::new(0),
            force_reload_next: std::sync::atomic::AtomicBool::new(false),
            force_gguf_next_load: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

pub(crate) static SEAT_FLAGS: [SeatFlags; 2] = [SeatFlags::new(), SeatFlags::new()];

pub struct LLMState {
    pub models_dir: Mutex<Option<PathBuf>>,
    /// The two chat engines' seats (`FIRST`, `SECOND`).
    pub seats: [Seat; 2],
    /// Cancellation token for the active streaming request.
    /// Set to true to abort the current stream_chat_completion.
    /// Replies streaming right now, by request id. Stop is per reply: a new
    /// reply can never clear or inherit another's stop.
    pub live_streams: LiveStreams,
    /// Second llama-server, run in `--embedding` mode on a separate port for
    /// memory retrieval. Same binary as the chat server (no extra download)  - 
    /// just a second process, started on demand. Runs CPU-only so it never
    /// contends with the chat model for VRAM.
    pub embed_process: Mutex<Option<CommandChild>>,
    pub embed_running: Mutex<bool>,
    pub embed_model: Mutex<Option<String>>, // embedding model filename it was started with
    /// Serializes embedding-server startup so overlapping embed calls during a
    /// cold start don't double-start and collide on the port.
    pub embed_startup: Mutex<()>,
    /// Third llama-server: a small GENERATIVE utility model on its own port, run
    /// CPU-only for on-device fact extraction + report/code classification. An
    /// OPTIONAL component (Settings) - when absent those features ride the
    /// chat/online model. Same bundled binary, separate process, never contends
    /// with the chat model for VRAM.
    pub util_process: Mutex<Option<CommandChild>>,
    pub util_running: Mutex<bool>,
    pub util_model: Mutex<Option<String>>, // utility model filename it was started with
    /// Serializes utility-server startup (same port-collision guard as embed).
    pub util_startup: Mutex<()>,
    /// Where each helper server runs right now (the verdict it was started
    /// under) - compared with the latest verdict at its next start.
    pub embed_place: Mutex<HelperPlace>,
    pub util_place: Mutex<HelperPlace>,
}

impl LLMState {
    /// A seat by its number.
    pub fn seat(&self, which: usize) -> &Seat {
        &self.seats[which]
    }

    /// The first seat.
    pub fn first(&self) -> &Seat {
        &self.seats[FIRST]
    }

    pub fn new() -> Self {
        Self {
            models_dir: Mutex::new(None),
            seats: [Seat::new(), Seat::new()],
            live_streams: LiveStreams::default(),
            embed_process: Mutex::new(None),
            embed_running: Mutex::new(false),
            embed_model: Mutex::new(None),
            embed_startup: Mutex::new(()),
            util_process: Mutex::new(None),
            util_running: Mutex::new(false),
            util_model: Mutex::new(None),
            util_startup: Mutex::new(()),
            embed_place: Mutex::new(HelperPlace::Cpu),
            util_place: Mutex::new(HelperPlace::Cpu),
        }
    }
}

/**
 * Initialize models directory
 */
pub(crate) fn get_models_dir(app_handle: &AppHandle) -> Result<PathBuf, String> {
    // The user's chosen storage location wins (models page > "Change where
    // models are stored"); the app-data default otherwise. If the chosen
    // folder can't be reached right now (an unplugged external drive), fall
    // back to the default rather than failing every scan - the choice is
    // kept and works again when the drive returns.
    {
        use tauri_plugin_store::StoreExt;
        if let Ok(store) = app_handle.store("settings.json") {
            if let Some(dir) = store
                .get("modelsDir")
                .and_then(|v| v.as_str().map(str::to_string))
                .filter(|d| !d.is_empty())
            {
                let p = PathBuf::from(&dir);
                if std::fs::create_dir_all(&p).is_ok() {
                    remember_models_dir(&p);
                    return Ok(p);
                }
                log::warn!("[models] chosen models folder {dir} is unavailable - using the default");
            }
        }
    }
    let app_data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data dir: {}", e))?;
    
    let models_dir = app_data_dir.join("models");
    
    // Create directory if it doesn't exist
    std::fs::create_dir_all(&models_dir)
        .map_err(|e| format!("Failed to create models directory: {}", e))?;

    remember_models_dir(&models_dir);
    Ok(models_dir)
}

/// Every resolution refreshes the memo the per-format stop strings read
/// (the loaded model's template-declared tool marker needs the dir
/// without an AppHandle in scope).
fn remember_models_dir(dir: &std::path::Path) {
    if let Ok(mut d) = CURRENT_MODELS_DIR.lock() {
        *d = Some(dir.to_path_buf());
    }
}

/// A canonical path in the form the disk list uses. On Windows
/// `canonicalize` returns the verbatim form (`\\?\C:\Users\...`) while
/// sysinfo reports the mount point as `C:\`, so no disk ever matched and
/// Settings said "0 GB free on this drive" (one box, 0.7.2-beta.4); the
/// download's free-space check was skipped the same way. The prefix is
/// stripped (`\\?\UNC\server\share` becomes `\\server\share`) and the
/// comparison is case-insensitive there.
fn comparable_path(path: &std::path::Path) -> String {
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = canon.to_string_lossy().to_string();
    let s = if let Some(rest) = s.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{rest}")
    } else if let Some(rest) = s.strip_prefix("\\\\?\\") {
        rest.to_string()
    } else {
        s
    };
    if cfg!(windows) { s.to_lowercase() } else { s }
}

fn mount_matches(path: &str, mount: &std::path::Path) -> bool {
    let m = mount.to_string_lossy().to_string();
    let m = if cfg!(windows) { m.to_lowercase() } else { m };
    path.starts_with(&m)
}

/// (free, total) bytes of the disk holding `path`: the deepest mount point
/// that is a prefix of it. None when the disk list gives no match.
pub(crate) fn disk_space_for(path: &std::path::Path) -> Option<(u64, u64)> {
    let canon = comparable_path(path);
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| mount_matches(&canon, d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| (d.available_space(), d.total_space()))
}

#[cfg(test)]
mod disk_path_tests {
    #[test]
    fn verbatim_prefixes_are_stripped() {
        // The helpers are string-level, so the Windows shapes can be checked on any host.
        let strip = |s: &str| -> String {
            if let Some(rest) = s.strip_prefix("\\\\?\\UNC\\") {
                format!("\\\\{rest}")
            } else if let Some(rest) = s.strip_prefix("\\\\?\\") {
                rest.to_string()
            } else {
                s.to_string()
            }
        };
        assert_eq!(strip("\\\\?\\C:\\Users\\alex\\models"), "C:\\Users\\alex\\models");
        assert_eq!(strip("\\\\?\\UNC\\nas\\share\\models"), "\\\\nas\\share\\models");
        assert_eq!(strip("/home/solar/models"), "/home/solar/models");
        assert!("c:\\users\\alex\\models".starts_with("c:\\"));
    }
}

fn dir_size(path: &std::path::Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(path) else { return 0 };
    rd.flatten()
        .map(|e| {
            let p = e.path();
            match e.metadata() {
                Ok(m) if m.is_dir() => dir_size(&p),
                Ok(m) => m.len(),
                Err(_) => 0,
            }
        })
        .sum()
}

/// Move a file or directory across the filesystem: rename when the drive is
/// the same, copy + delete when it is not.
#[cfg(test)]
mod storage_tests {
    #[test]
    fn move_entry_moves_files_and_nested_dirs() {
        let base = std::env::temp_dir().join(format!("yoai-move-test-{}", std::process::id()));
        let old = base.join("old");
        let new = base.join("new");
        std::fs::create_dir_all(old.join("sub")).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("a.gguf"), b"model").unwrap();
        std::fs::write(old.join("sub/b.part"), b"part").unwrap();
        super::move_entry(&old.join("a.gguf"), &new.join("a.gguf")).unwrap();
        super::move_entry(&old.join("sub"), &new.join("sub")).unwrap();
        assert_eq!(std::fs::read(new.join("a.gguf")).unwrap(), b"model");
        assert_eq!(std::fs::read(new.join("sub/b.part")).unwrap(), b"part");
        assert!(!old.join("a.gguf").exists() && !old.join("sub").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}

fn move_entry(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let md = std::fs::metadata(from).map_err(|e| e.to_string())?;
    if md.is_dir() {
        std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
        for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
            move_entry(&e.path(), &to.join(e.file_name()))?;
        }
        let _ = std::fs::remove_dir(from);
    } else {
        std::fs::copy(from, to).map_err(|e| e.to_string())?;
        std::fs::remove_file(from).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[derive(serde::Serialize, Clone)]
pub struct ModelsDiskInfo {
    pub dir: String,
    pub free_bytes: u64,
    pub disk_total_bytes: u64,
    pub models_bytes: u64,
    pub is_custom: bool,
}

/// The models folder, how much it holds, and how much room its drive has -
/// the numbers behind "Where models are stored" on the models page.
#[tauri::command]
pub async fn models_disk_info(app_handle: AppHandle) -> Result<ModelsDiskInfo, String> {
    use tauri_plugin_store::StoreExt;
    let dir = get_models_dir(&app_handle)?;
    log::info!("[models] disk info requested - dir {}", dir.display());
    let (free, total) = disk_space_for(&dir).unwrap_or((0, 0));
    // Test builds only: room on the models drive to pretend, in GB, so the
    // welcome step can be seen as on a computer with space for two models.
    #[cfg(feature = "e2e")]
    let free = std::env::var("YOAI_TEST_PRETEND_FREE_GB")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| *v > 0.0)
        .map(|gb| (gb * 1e9) as u64)
        .unwrap_or(free);
    let is_custom = app_handle
        .store("settings.json")
        .ok()
        .and_then(|st| st.get("modelsDir"))
        .and_then(|v| v.as_str().map(|d| !d.is_empty()))
        .unwrap_or(false);
    Ok(ModelsDiskInfo {
        dir: dir.display().to_string(),
        free_bytes: free,
        disk_total_bytes: total,
        models_bytes: dir_size(&dir),
        is_custom,
    })
}

/// Move the models folder to a drive the user picked. Everything in the old
/// folder moves (models, parts, drafts, projectors); on any failure the moved
/// files roll back so the collection is never split across drives. Emits
/// "models-move" progress events - a 60 GB collection crossing drives takes
/// real time.
#[tauri::command]
pub async fn set_models_directory(
    app_handle: AppHandle,
    state: State<'_, LLMState>,
    path: String,
) -> Result<String, String> {
    use tauri_plugin_store::StoreExt;
    const SUBFOLDER: &str = "Your Own AI models";
    let picked = PathBuf::from(path.trim());
    if !picked.is_absolute() {
        return Err("Pick a full folder path".to_string());
    }
    // Keep the drive tidy and the choice reversible: models live in their own
    // subfolder of whatever the user picked, unless they picked one already.
    let new_dir = if picked.file_name().and_then(|f| f.to_str()) == Some(SUBFOLDER)
        || picked.file_name().and_then(|f| f.to_str()) == Some("models")
    {
        picked
    } else {
        picked.join(SUBFOLDER)
    };
    let old_dir = get_models_dir(&app_handle)?;
    if new_dir == old_dir {
        return Ok(new_dir.display().to_string());
    }
    if new_dir.starts_with(&old_dir) || old_dir.starts_with(&new_dir) {
        return Err("That folder is inside the current models folder - pick a separate one".to_string());
    }
    if downloading_set().lock().map(|d| !d.is_empty()).unwrap_or(false) {
        return Err("A model is still downloading - wait for it to finish first".to_string());
    }
    std::fs::create_dir_all(&new_dir).map_err(|e| format!("Can't create that folder: {e}"))?;
    let probe = new_dir.join(".yoai-write-probe");
    std::fs::write(&probe, b"ok").map_err(|e| format!("Can't write in that folder: {e}"))?;
    let _ = std::fs::remove_file(&probe);
    let bytes_total = dir_size(&old_dir);
    if let Some((free, _)) = disk_space_for(&new_dir) {
        let needed = bytes_total.saturating_add(1u64 << 30);
        if free < needed && free > 0 {
            return Err(format!(
                "Not enough space there - your models take {:.1} GB and that drive has {:.1} GB free",
                bytes_total as f64 / 1e9,
                free as f64 / 1e9
            ));
        }
    }
    // A loaded model holds its file open - stop the server before moving.
    {
        let mut server_process = state.first().server_process.lock().await;
        if let Some(child) = server_process.take() {
            let _ = child.kill();
            *state.first().is_server_running.lock().await = false;
            *state.first().current_model.lock().await = None;
        }
    }
    let entries: Vec<PathBuf> = std::fs::read_dir(&old_dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .collect();
    let total_files = entries.len();
    let mut bytes_done: u64 = 0;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (i, from) in entries.iter().enumerate() {
        let name = from.file_name().unwrap_or_default().to_owned();
        let _ = app_handle.emit(
            "models-move",
            serde_json::json!({
                "done": i,
                "total": total_files,
                "current": name.to_string_lossy(),
                "bytes_done": bytes_done,
                "bytes_total": bytes_total,
            }),
        );
        let size = if from.is_dir() { dir_size(from) } else { std::fs::metadata(from).map(|m| m.len()).unwrap_or(0) };
        let to = new_dir.join(&name);
        match move_entry(from, &to) {
            Ok(()) => {
                moved.push((from.clone(), to));
                bytes_done = bytes_done.saturating_add(size);
            }
            Err(e) => {
                for (f, t) in moved.iter().rev() {
                    let _ = move_entry(t, f);
                }
                return Err(format!(
                    "Couldn't move {}: {e}. Your models are back where they were.",
                    name.to_string_lossy()
                ));
            }
        }
    }
    let store = app_handle.store("settings.json").map_err(|e| e.to_string())?;
    store.set("modelsDir", serde_json::json!(new_dir.to_string_lossy()));
    let _ = store.save();
    let _ = app_handle.emit(
        "models-move",
        serde_json::json!({
            "done": total_files,
            "total": total_files,
            "current": "",
            "bytes_done": bytes_total,
            "bytes_total": bytes_total,
        }),
    );
    log::info!("[models] storage moved to {}", new_dir.display());
    Ok(new_dir.display().to_string())
}

/**
 * Check if llama-server is running
 */
#[tauri::command]
pub async fn is_llama_server_running() -> Result<bool, String> {
    match tokio::net::TcpStream::connect(format!("127.0.0.1:{}", chat_port())).await {
        Ok(_) => Ok(true),
        Err(_) => Ok(false)
    }
}

/**
 * Check if llama-server is ready (model fully loaded)
 * This checks the /health endpoint, not just the port
 */
/// One HTTP client for every call to the app's own local servers (chat,
/// embedding, utility, bench). Built once: a client per call meant a fresh
/// connector, TLS stack and system-proxy lookup on every health check and
/// every embed - cheap on Linux and macOS, hundreds of milliseconds on
/// Windows (the beta.19 routing leg: 0.66 s per decision, all of it here).
/// No proxy for loopback, keep-alive so the connection is reused.
/// A per-process key the three local llama-servers require on every
/// request (`--api-key`). llama-server answers any origin by design, so
/// without a key any web page open in a browser on this machine could
/// drive the loaded model. `/health` stays public upstream; everything
/// else needs this. Only Rust talks to these ports - the webview never
/// does - so the key never leaves this process.
pub(crate) fn local_api_key() -> &'static str {
    static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        use rand::RngCore;
        let mut bytes = [0u8; 24];
        rand::thread_rng().fill_bytes(&mut bytes);
        hex::encode(bytes)
    })
}

pub(crate) fn local_http() -> reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .no_proxy()
                .connect_timeout(std::time::Duration::from_secs(5))
                .pool_idle_timeout(std::time::Duration::from_secs(300))
                .pool_max_idle_per_host(4)
                .tcp_keepalive(std::time::Duration::from_secs(60))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        })
        .clone()
}

/// Does this model think natively - its template declares a thinking switch
/// or a reasoning strength, it always opens a thought, or it is a harmony
/// model? Report mode then leaves
/// the thinking to the model (enable_thinking) instead of asking for
/// `<think>` tags in the answer; asking for both made a model echo the
/// instruction's literal tags into its report (2026-10-12).
#[tauri::command]
pub async fn model_thinks_natively(model: String) -> bool {
    // An online model: the catalog says (its thinking streams apart from
    // its answer). A local one: its own template does.
    if model.starts_with("online:") {
        return crate::flowsta::online_model_thinks_natively(&model).await;
    }
    // A template that opens a thought on every turn with no switch thinks
    // natively too: a report turn leaves that thought open, so it gets the
    // report text that names no thinking tag (responseLengthPrompts.ts has
    // the measurement, 2026-12-09).
    model_thinks_on_request(&model) || model_forces_thought(&model)
}

#[tauri::command]
pub async fn is_llama_server_ready() -> Result<bool, String> {
    // No chat server of ours: not ready, and nobody else's program on that
    // port is asked.
    if !our_chat_server_is_up() {
        return Ok(false);
    }
    let client = local_http();
    match client.get(format!("http://localhost:{}/health", chat_port())).bearer_auth(local_api_key()).send().await {
        Ok(resp) if resp.status().is_success() => Ok(true),
        _ => Ok(false)
    }
}

/// The bundled engine's file name (tauri.conf.json externalBin): llama.cpp's
/// llama-server under the app's own prefix, so a Linux package never claims
/// `/usr/bin/llama-server`, which distributions' llama.cpp packages install
/// (0.9.0 and earlier: `llama-server`).
pub(crate) const BUNDLED_ENGINE: &str = "yourowai-llama-server";

/// The names the engine servers run under: the bundled engine, the
/// downloaded CUDA llama-server, and SwiftLM (the Mac MLX preview).
/// Lower-case, no `.exe`.
const ENGINE_NAMES: &[&str] = &[BUNDLED_ENGINE, "llama-server", "swiftlm"];

/// Whether a process is one of this app's engine servers on `port`: an
/// engine by name, started with `--port <port>`, and either a child of this
/// app or one of our own engine binaries by exact path (release builds). A
/// person's own server on the same port is neither and is never touched.
fn is_our_engine_on(name_stem: &str, cmd: &[String], port: u16, is_child: bool, is_our_binary: bool) -> bool {
    ENGINE_NAMES.iter().any(|n| crate::instance_guard::process_name_is(n, name_stem)) && serves_port(cmd, port) && (is_child || is_our_binary)
}

fn serves_port(cmd: &[String], port: u16) -> bool {
    let p = port.to_string();
    cmd.windows(2).any(|w| w[0] == "--port" && w[1] == p)
        || cmd.iter().any(|a| a.strip_prefix("--port=") == Some(p.as_str()))
}

/// Our own engine binaries by exact path: the bundled llama-server, the
/// downloaded CUDA build and SwiftLM.
fn our_engine_binaries(app: &AppHandle) -> Vec<std::path::PathBuf> {
    let mut bins = vec![crate::resolve_sidecar_bin(BUNDLED_ENGINE)];
    bins.extend(crate::engine::cuda_engine_binary(app));
    bins.extend(crate::mlx_engine::swiftlm_binary(app));
    bins.into_iter().filter(|p| p.is_absolute()).collect()
}

/// End this app's own engine servers on `port` (`is_our_engine_on`).
fn end_our_engines_on(app: &AppHandle, port: u16) -> u32 {
    use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};
    let sys = System::new_with_specifics(RefreshKind::nothing().with_processes(
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always).with_cmd(UpdateKind::Always),
    ));
    let me = sysinfo::Pid::from_u32(std::process::id());
    let ours = if cfg!(debug_assertions) { Vec::new() } else { our_engine_binaries(app) };
    let mut ended = 0;
    for (pid, p) in sys.processes() {
        if *pid == me {
            continue;
        }
        if is_our_engine_process(p, me, &ours, port) && p.kill() {
            log::info!("[engine] ended our own {} on port {} (pid {})", p.name().to_string_lossy(), port, pid);
            ended += 1;
        }
    }
    ended
}

/// `is_our_engine_on` for a process as `sysinfo` reads it (`me`: this app).
fn is_our_engine_process(p: &sysinfo::Process, me: sysinfo::Pid, ours: &[std::path::PathBuf], port: u16) -> bool {
    let name = p.name().to_string_lossy().to_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name).to_string();
    let cmd: Vec<String> = p.cmd().iter().map(|a| a.to_string_lossy().into_owned()).collect();
    let is_child = p.parent() == Some(me);
    let is_our_binary = p.exe().map(|x| ours.iter().any(|o| o.as_path() == x)).unwrap_or(false);
    is_our_engine_on(&stem, &cmd, port, is_child, is_our_binary)
}

/// The pids LISTENING on a local port (never the client end of a
/// connection: the app keeps connections to its own servers open).
fn listening_pids(port: u16) -> Vec<String> {
    #[cfg(unix)]
    {
        std::process::Command::new("lsof")
            .args(["-nP", "-t", &format!("-iTCP:{}", port), "-sTCP:LISTEN"])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).split_whitespace().map(str::to_string).collect())
            .unwrap_or_default()
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // A GUI process: netstat gets a console window of its own unless told otherwise.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("netstat")
            .args(["-ano"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|out| netstat_listening_pids(&String::from_utf8_lossy(&out.stdout), &port.to_string()))
            .unwrap_or_default()
    }
}

/// What holds `port`, for the log: the listener's name and pid when this
/// user may see it (another user's process, a root-owned container, is not
/// listed).
fn port_holder(port: u16) -> Option<String> {
    let me = std::process::id().to_string();
    let pid = listening_pids(port).into_iter().find(|p| *p != me)?;
    let sys = sysinfo::System::new_with_specifics(
        sysinfo::RefreshKind::nothing().with_processes(sysinfo::ProcessRefreshKind::nothing()),
    );
    let name = pid
        .parse::<u32>()
        .ok()
        .and_then(|n| sys.process(sysinfo::Pid::from_u32(n)))
        .map(|p| p.name().to_string_lossy().into_owned());
    Some(match name {
        Some(n) => format!("{} (pid {})", n, pid),
        None => format!("pid {}", pid),
    })
}

/// Make `engine`'s port usable before its server starts, without touching
/// any other program. Free: kept. Held by one of our own engine servers (a
/// leftover from this session or, in a release build, an earlier one): that
/// server is ended and the port reused. Held by anything else (a person's
/// own web server, a Caddy in Docker): left alone, and the server moves to
/// a free port for the rest of the session. Every caller asks `ports` each
/// time, so they follow.
pub(crate) async fn claim_engine_port(app: &AppHandle, engine: crate::ports::Engine) -> u16 {
    let port = crate::ports::engine(engine);
    if crate::ports::bindable(port) {
        return port;
    }
    // One of ours may be on its way out already (a helper being replaced
    // ended a moment ago and its socket is not released yet), so the port is
    // given a few seconds whether or not something was ended just now.
    end_our_engines_on(app, port);
    if port_comes_free(port, PORT_RELEASE_WAIT).await {
        return port;
    }
    // "Another program" is said only when one was found holding the port.
    let why = match port_holder(port) {
        Some(holder) => format!("is held by {holder}"),
        None => format!("did not come free in {} s", PORT_RELEASE_WAIT.as_secs()),
    };
    match crate::ports::free_port() {
        Some(free) => {
            crate::ports::move_engine(engine, free);
            log::warn!("[engine] port {} {}: the {:?} server uses port {} this session", port, why, engine, free);
            free
        }
        None => {
            log::warn!("[engine] port {} {} and the OS offered no free port", port, why);
            port
        }
    }
}

/// How long a port is given to come free before a server moves off it.
const PORT_RELEASE_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
/// What a start gives back once the app is closing: no engine or helper is
/// started then, and one already started is stopped (`crate::is_closing`).
pub(crate) const CLOSING_NO_START: &str = "Your Own AI is closing";

/// Whether `port` can be bound within `wait`, asked every quarter second.
async fn port_comes_free(port: u16, wait: std::time::Duration) -> bool {
    let until = std::time::Instant::now() + wait;
    loop {
        if crate::ports::bindable(port) {
            return true;
        }
        if std::time::Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

#[cfg(test)]
mod port_release_tests {
    /// A helper that is replaced releases its port a moment after it is
    /// ended: the next server waits for the same port and does not move.
    #[tokio::test]
    async fn a_port_released_a_moment_later_is_used_again() {
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        assert!(!crate::ports::bindable(port));
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(700));
            drop(held);
        });
        assert!(super::port_comes_free(port, std::time::Duration::from_secs(5)).await);
    }

    #[tokio::test]
    async fn a_port_that_stays_held_is_given_up() {
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        assert!(!super::port_comes_free(port, std::time::Duration::from_millis(600)).await);
        drop(held);
    }
}

/// A GPU as reported by `llama-server --list-devices`.
#[derive(Clone, Debug)]
pub(crate) struct GpuDevice {
    pub(crate) id: String,        // e.g. "Vulkan1" / "CUDA0" - what the --device flag wants
    pub(crate) name: String,
    pub(crate) free_mib: u64,
    pub(crate) integrated: bool,  // uma: 1 (shares system RAM - iGPU / Apple unified)
}

/// Command for the CHAT-server binary, honoring the active engine backend:
/// the downloaded CUDA build when installed and not laddered out by GPU
/// safe mode, else the bundled sidecar. The embedding and utility servers
/// deliberately do NOT use this - they are CPU-only and always bundled.
///
/// The working directory is the MODELS dir and model/projector args must be
/// bare filenames: llama-server reads argv through the ANSI code page on
/// Windows, so an absolute path under a non-ASCII user profile (C:\Users\
/// Gülşah\…) arrives mangled and the file "does not exist". A relative
/// filename is pure ASCII and resolves through the process working
/// directory, which the OS carries wide. Runtime libraries still resolve:
/// exe-dir DLL search on Windows, $ORIGIN rpath on Linux.
fn chat_server_command(
    app_handle: &AppHandle,
    work_dir: &std::path::Path,
) -> Result<tauri_plugin_shell::process::Command, String> {
    match crate::engine::active_backend(app_handle) {
        crate::engine::Backend::Cuda => {
            let bin = crate::engine::cuda_engine_binary(app_handle)
                .ok_or("CUDA engine binary missing")?;
            Ok(crate::webview_env::strip_shell(app_handle.shell().command(bin)).current_dir(work_dir.to_path_buf()))
        }
        crate::engine::Backend::Bundled => Ok(bundled_llama_command(app_handle)?
            .current_dir(work_dir.to_path_buf())),
    }
}

/// The bundled llama-server as a spawnable command, resolved the way the
/// holochain and lair sidecars already are: EXE-RELATIVE, never through
/// Tauri's `sidecar()` resolver. That resolver shares Tauri's path
/// resolution, which fails outright on some Windows installs (custom-drive
/// installs, AV interference - the same machines where `resource_dir()`
/// fails and we already fall back exe-relative for resources). On such a
/// box `sidecar()` reports "cannot find the file" while the exe sits right
/// beside the app (GTX 960M field case: three betas of "silent" load
/// failures, all this). Same CommandChild type, so process tracking, the
/// instance sweep, and console-window hiding are unchanged.
fn bundled_llama_command(
    app_handle: &AppHandle,
) -> Result<tauri_plugin_shell::process::Command, String> {
    let bin = crate::resolve_sidecar_bin(BUNDLED_ENGINE);
    // In production the resolver returns the exe-relative path when it
    // exists and a bare name otherwise; a bare name means the file beside
    // the app is gone - say where it should have been.
    if !cfg!(debug_assertions) && !bin.is_absolute() {
        let expected = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.join(format!("{BUNDLED_ENGINE}{}", std::env::consts::EXE_SUFFIX))))
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "beside the app executable".to_string());
        let msg = format!(
            "Bundled engine missing at {expected} - an antivirus may have \
             quarantined it; restoring it there or reinstalling the app fixes this"
        );
        log::error!("[LLM] {msg}");
        return Err(msg);
    }
    Ok(crate::webview_env::strip_shell(app_handle.shell().command(bin)))
}

/// Heuristic: is this GPU integrated / shared-memory (iGPU, APU, or software
/// rasteriser)? Current llama.cpp `--list-devices` no longer prints the Vulkan
/// `uma:` flag, so we classify by name. Getting this right matters: pooling an
/// iGPU with a discrete GPU via `--tensor-split` runs slowly AND crashes the
/// older discrete card with a Vulkan `ErrorDeviceLost` mid-compute.
fn is_integrated_gpu(name: &str) -> bool {
    let n = name.to_lowercase();
    // Software rasterisers - never offload to these.
    if n.contains("llvmpipe") || n.contains("swiftshader") || n.contains("software") {
        return true;
    }
    // Intel integrated (UHD / Iris / HD Graphics). Intel Arc is discrete.
    if n.contains("intel") && !n.contains("arc") {
        return true;
    }
    // AMD APUs report "Radeon Graphics" with no model number; discrete cards are
    // "Radeon RX ..." / "Radeon Pro ...".
    if n.contains("radeon") && n.contains("graphics") && !n.contains(" rx") && !n.contains("pro") {
        return true;
    }
    // Apple Silicon unified memory.
    if n.contains("apple") {
        return true;
    }
    false
}

/// Parse `llama-server --list-devices` output. Lines look like:
///   `  Vulkan0: Intel(R) UHD Graphics 630 (CFL GT2) (11884 MiB, 8318 MiB free)`
///   `  CUDA0: NVIDIA GeForce RTX 4070 (12282 MiB, 11996 MiB free)`
/// (the prefix matches the backend the queried binary was built with). The
/// trailing `(NNNNN MiB, NNNN MiB free)` is the memory group; everything
/// before it (inner parens like `(R)` / `(CFL GT2)` included) is the name.
/// ⚠ Re-verify this parse on every engine bump - the format is not stable
/// (b9637 dropped the `uma:` flag this parser once used).
pub(crate) fn parse_gpu_devices(text: &str) -> Vec<GpuDevice> {
    let mut devices = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        let (prefix, rest) = if let Some(r) = l.strip_prefix("Vulkan") {
            ("Vulkan", r)
        } else if let Some(r) = l.strip_prefix("CUDA") {
            ("CUDA", r)
        } else {
            continue;
        };
        let colon = match rest.find(':') {
            Some(c) => c,
            None => continue,
        };
        let index: u32 = match rest[..colon].trim().parse() {
            Ok(i) => i,
            Err(_) => continue,
        };
        let after = rest[colon + 1..].trim();
        let (name, mem) = match after.rfind('(') {
            Some(p) => (after[..p].trim().to_string(), &after[p..]),
            None => (after.to_string(), ""),
        };
        let free_mib = mem
            .find("MiB free")
            .and_then(|i| mem[..i].split_whitespace().last())
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(0);
        let integrated = is_integrated_gpu(&name);
        devices.push(GpuDevice {
            id: format!("{}{}", prefix, index),
            name,
            free_mib,
            integrated,
        });
    }
    devices
}

/// Decide which GPU(s) llama-server should offload to, returning the extra CLI
/// args to append. **Policy (Phase 2 device selection):**
/// - If one or more DISCRETE GPUs exist, use ONLY those - exclude integrated
///   iGPUs. (llama.cpp's default `--split-mode layer` otherwise spreads the
///   model across every Vulkan device, including a slow iGPU that often reports
///   *more* memory, which is a net performance loss.) With 2+ discrete GPUs we
///   add `--tensor-split` weighted by free VRAM to pool them.
/// - Otherwise - integrated-only, a single Metal GPU on macOS, or no GPU - we
///   return no args and let llama.cpp's default behaviour stand.
/// gpt-oss speaks OpenAI's channel ("harmony") format: its reasoning is the
/// `analysis` channel, closed by `<|end|>`, and the visible answer follows in
/// the `final` channel. That shape needs two departures from the generic
/// chat-turn controls:
/// - `<|end|>` must NOT be a stop string (it is Phi's end-of-text, which is
///   why the generic list carries it): for gpt-oss it ends the analysis
///   channel, so stopping there cuts the reply off before the answer - the
///   field "all internal reasoning" / nothing-on-screen symptom.
/// - no reasoning budget: the budget force-closes the analysis channel with
///   that same `<|end|>`; effort "low" (which gpt-oss's template honours) is
///   the lever that keeps its reasoning short instead.
pub(crate) fn is_harmony_model(model_name: &str) -> bool {
    let n = model_name.to_lowercase();
    n.contains("gpt-oss") || n.contains("gpt_oss") || n.contains("gptoss")
}

/// The reasoning controls a CHAT turn sends for a local model (Report turns
/// send none - thinking stays open): `(reasoning_budget_tokens,
/// reasoning_effort)`. Generic: budget 0, so always-reasoning templates the
/// server knows go straight to the answer. gpt-oss: no budget, effort low.
/// A template whose only thinking control is `reasoning_effort`: see
/// `direct_answer_for`.
pub(crate) fn chat_turn_reasoning_controls(model_name: &str) -> DirectAnswer {
    if is_harmony_model(model_name) {
        return DirectAnswer { budget: None, effort: Some("low"), keep_out: None };
    }
    // What the model's own template takes, read from the file.
    let (effort, opener) = (|| {
        let dir = CURRENT_MODELS_DIR.lock().ok()?.clone()?;
        let meta = crate::gguf::read_meta(&dir.join(model_name)).ok()?;
        Some((meta.template_direct_effort, meta.thought_opener_token))
    })()
    .unwrap_or((None, None));
    direct_answer_for(effort, opener)
}

/// What a request carries to be answered without thinking.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DirectAnswer {
    /// The engine's thinking budget (`reasoning_budget_tokens`).
    pub budget: Option<i64>,
    /// The effort the template or the engine reads (`reasoning_effort`).
    pub effort: Option<&'static str>,
    /// A token the model is kept from writing: the one that opens a
    /// thinking block.
    pub keep_out: Option<u32>,
}

impl DirectAnswer {
    /// Write the controls into a request body (after its tools, if it
    /// carries any). A request that offers tools, to a model whose thinking
    /// opener would be kept out, gets the effort alone: measured, such a
    /// model kept from thinking called a tool it had no use for on a
    /// question that needed none, and with a short thought it answered.
    pub(crate) fn apply(&self, body: &mut serde_json::Value) {
        let offers_tools = offers_tools(body);
        if offers_tools && self.keep_out.is_some() {
            if let Some(e) = self.effort {
                body["reasoning_effort"] = serde_json::json!(e);
            }
            return;
        }
        if let Some(b) = self.budget {
            body["reasoning_budget_tokens"] = serde_json::json!(b);
        }
        if let Some(e) = self.effort {
            body["reasoning_effort"] = serde_json::json!(e);
        }
        if let Some(t) = self.keep_out {
            body["logit_bias"] = serde_json::json!([[t, false]]);
        }
    }
}

impl DirectAnswer {
    /// Whether the reply to this request is opened for the model, as words
    /// (the one-space prefill, `REPLY_PREFILL`). A template steered only by
    /// effort writes nothing for the model's turn, so the model opens the
    /// turn itself and picks the kind of block. Measured on such a model
    /// with the app's instructions and a memory block before the question,
    /// its thinking opener kept out: 0 of 8 replies began with words (it
    /// thought without the marker, or wrote a tool block), and the
    /// engine's stream carried nothing at all for those turns, so the chat
    /// showed an empty reply. With the turn opened by the template, as
    /// text: 28 of 28 streamed replies were the answer from the first
    /// character. Not with tools offered: a reply opened as words cannot
    /// call one.
    pub(crate) fn opens_reply_as_text(&self, body: &serde_json::Value) -> bool {
        self.keep_out.is_some() && !offers_tools(body)
    }
}

/// Whether a request body offers the model tools.
fn offers_tools(body: &serde_json::Value) -> bool {
    body.get("tools").and_then(|t| t.as_array()).is_some_and(|t| !t.is_empty())
}

/// The controls for a direct answer, given what the model's template takes.
/// Most templates: budget 0, which the engine enforces by closing the
/// thinking block. A template steered only by effort, measured on such a
/// model: the lowest effort alone still thought for hundreds of tokens on
/// an ordinary question; with budget 0 the engine closed each block and the
/// model opened another, without end, on one run in three. Keeping the
/// opening token out as well answered directly on every run. Where the
/// opener is not known, the effort goes alone: the model thinks briefly
/// and answers, and nothing loops.
pub(crate) fn direct_answer_for(direct_effort: Option<&'static str>, opener: Option<u32>) -> DirectAnswer {
    match (direct_effort, opener) {
        (Some(effort), Some(token)) => DirectAnswer { budget: Some(0), effort: Some(effort), keep_out: Some(token) },
        (Some(effort), None) => DirectAnswer { budget: None, effort: Some(effort), keep_out: None },
        (None, _) => DirectAnswer { budget: Some(0), effort: None, keep_out: None },
    }
}

/// Explicit stop sequences for local chat - ensures generation stops even
/// when llama-server applies -inf logit bias to EOS tokens (which prevents
/// models like Phi-4 from ever stopping on their own). gpt-oss gets none:
/// `<|end|>` is its analysis-channel close, and the server already handles
/// its real end-of-turn tokens (`<|return|>` / `<|call|>`).
/// Channel openers across the formats we ship - used to sanitize history
/// and to notice a leak, never to special-case a model by name.
pub(crate) const CHANNEL_MARKERS: [(&str, &str); 5] = [
    ("<|tool_call_start|>", "<|tool_call_end|>"),
    ("<|tool▁calls▁begin|>", "<|tool▁calls▁end|>"),
    ("<|tool_call|>", "<|/tool_call|>"),
    ("<tool_call>", "</tool_call>"),
    ("<|channel|>", "<|message|>"),
];

/// Remove channel-marker spans from text (marker to its closer, or to the
/// end when unterminated). Plain chats carry no tools, so these spans are
/// never legitimate content there - a reply that leaked one must not
/// re-enter the context as history and breed.
pub(crate) fn strip_channel_markers(text: &str) -> String {
    let mut out = text.to_string();
    for (open, close) in CHANNEL_MARKERS {
        while let Some(i) = out.find(open) {
            match out[i..].find(close) {
                Some(j) => out.replace_range(i..i + j + close.len(), ""),
                None => out.truncate(i),
            }
        }
    }
    out
}

/// A line still being written reaches the page in parts: once this much of
/// it has arrived with no line end, the text up to its last space is sent.
/// The stream used to send finished lines only, so a reply written as one
/// long paragraph showed nothing until it ended (seen 11-17: 13,600
/// characters in one piece after two minutes of "thinking").
pub(crate) const LONG_LINE_PART: usize = 60;

/// The part of an unfinished line that can be sent now, taken off the front
/// of `buffer`: everything up to and including its last space, once the
/// buffer holds `LONG_LINE_PART` bytes. Never while the buffer holds a `<`:
/// every marker the stream looks for in a line starts with one, and a
/// marker must reach that check whole, so such a line waits for its end as
/// before.
pub(crate) fn take_long_line_part(buffer: &mut String) -> Option<String> {
    if buffer.len() < LONG_LINE_PART || buffer.contains('<') {
        return None;
    }
    let cut = buffer.rfind(' ')? + 1;
    let rest = buffer.split_off(cut);
    Some(std::mem::replace(buffer, rest))
}

#[cfg(test)]
mod long_line_tests {
    use super::{take_long_line_part, LONG_LINE_PART};

    #[test]
    fn a_short_unfinished_line_waits() {
        let mut b = "The story of tea begins".to_string();
        assert_eq!(take_long_line_part(&mut b), None);
        assert_eq!(b, "The story of tea begins");
    }

    #[test]
    fn a_long_unfinished_line_is_sent_up_to_its_last_space() {
        let words = "tea ".repeat(LONG_LINE_PART / 4);
        let mut b = format!("{words}unfinis");
        assert_eq!(take_long_line_part(&mut b).as_deref(), Some(words.as_str()));
        assert_eq!(b, "unfinis");
        // Nothing is lost or repeated: what was sent plus what is kept is the line.
        assert_eq!(take_long_line_part(&mut b), None);
    }

    #[test]
    fn a_line_that_may_hold_a_marker_waits_for_its_end() {
        let mut b = format!("{}<|im_e", "tea ".repeat(LONG_LINE_PART));
        let before = b.clone();
        assert_eq!(take_long_line_part(&mut b), None);
        assert_eq!(b, before);
    }

    #[test]
    fn one_long_word_waits_and_other_alphabets_are_cut_whole() {
        let mut b = "x".repeat(LONG_LINE_PART * 2);
        assert_eq!(take_long_line_part(&mut b), None);
        let mut b = format!("{} 茶", "茶の歴史 ".repeat(LONG_LINE_PART));
        let sent = take_long_line_part(&mut b).expect("a part");
        assert!(sent.ends_with(' ') && b == "茶");
    }
}

pub(crate) fn contains_channel_marker(text: &str) -> bool {
    CHANNEL_MARKERS.iter().any(|(open, _)| text.contains(open))
}

/// Turn delimiters across the formats we ship. A model whose closer the
/// engine does not treat as an end token can emit it as text; the stop
/// list catches it on generation and this strips one that already sits
/// in stored text (a portrait, a card, a recorded reply).
pub(crate) const TURN_MARKERS: [&str; 9] = [
    "<eos>",                            // Gemma's end token, shown as text when special tokens are surfaced
    "<turn|>", "<|turn>",               // Gemma 4
    "<end_of_turn>", "<start_of_turn>", // Gemma 2/3
    "<|im_end|>", "<|im_start|>",       // ChatML (Qwen, DeepSeek)
    "<|eot_id|>",                       // Llama 3
    "<|end|>",                          // Phi
];

pub(crate) fn strip_turn_markers(text: &str) -> String {
    let mut out = text.to_string();
    for m in TURN_MARKERS {
        if out.contains(m) {
            out = out.replace(m, "");
        }
    }
    out
}

pub(crate) fn chat_stop_strings(model_name: &str) -> serde_json::Value {
    chat_stop_strings_with(model_name, tool_marker_for_current(model_name))
}

/// The template-declared end-of-turn closer for a model in the models dir.
/// The effort words this model's template names, when effort is its only
/// thinking control (`gguf::template_effort_words`); empty otherwise.
pub(crate) fn effort_words_for_current(model_name: &str) -> Vec<&'static str> {
    (|| {
        let dir = CURRENT_MODELS_DIR.lock().ok()?.clone()?;
        Some(crate::gguf::read_meta(&dir.join(model_name)).ok()?.template_effort_words)
    })()
    .unwrap_or_default()
}

pub(crate) fn turn_end_for_current(model_name: &str) -> Option<&'static str> {
    let dir = CURRENT_MODELS_DIR.lock().ok()?.clone()?;
    crate::gguf::read_meta(&dir.join(model_name)).ok()?.turn_end_marker
}

/// The text a model's end token shows as, when the engine is told to show
/// special tokens as text for it (`GgufMeta::surfaces_special_tokens`: the
/// Gemma family, so its thinking has a boundary). A file of that family
/// that ends a turn with its end token and not its turn closer handed the
/// literal `<eos>` to the reader at the end of a reply.
pub(crate) fn end_token_text_for_current(model_name: &str) -> Option<&'static str> {
    let dir = CURRENT_MODELS_DIR.lock().ok()?.clone()?;
    crate::gguf::read_meta(&dir.join(model_name)).ok()?.surfaces_special_tokens().then_some("<eos>")
}

/// The template-declared tool-call opener for a model in the models dir
/// (cheap: the parsed header is cached by mtime).
fn tool_marker_for_current(model_name: &str) -> Option<&'static str> {
    let dir = CURRENT_MODELS_DIR.lock().ok()?.clone()?;
    crate::gguf::read_meta(&dir.join(model_name)).ok()?.tool_call_marker
}

static CURRENT_MODELS_DIR: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// Template-declared reasoning_strength kwarg (Muse-style), from the
/// loaded model's own header - never from its name.
/// Can this local model's reasoning be switched per request? A template
/// with `enable_thinking` or `reasoning_strength`, or a harmony (gpt-oss)
/// model that takes `reasoning_effort`. Read from the file, never the name.
pub(crate) fn model_thinks_on_request(model_name: &str) -> bool {
    if is_harmony_model(model_name) {
        return true;
    }
    (|| {
        let dir = CURRENT_MODELS_DIR.lock().ok()?.clone()?;
        let m = crate::gguf::read_meta(&dir.join(model_name)).ok()?;
        Some(m.template_enable_thinking || m.template_reasoning_strength)
    })()
    .unwrap_or(false)
}

/// Does this model's template open a thinking block on every turn with no
/// switch to close it (gguf::template_forces_thought)? `--reasoning off`
/// does not reach such a template and the engine's reasoning budget never
/// activates on it (10-22, Linux: budget 0 sent, 723 reasoning chars
/// back; a plain question spent its whole reply thinking and ended inside
/// the block - the page showed "all internal reasoning"). A chat turn on
/// such a model prefills an empty thought instead: the template renders
/// a trailing assistant message with its thinking closed
/// (`<think>\n\n</think>\n\n`), and the model answers directly (measured:
/// 8 tokens, 0 reasoning, where the same question thought for 400+).
pub(crate) fn model_forces_thought(model_name: &str) -> bool {
    (|| {
        let dir = CURRENT_MODELS_DIR.lock().ok()?.clone()?;
        Some(template_forces_thought_in(&dir, model_name))
    })()
    .unwrap_or(false)
}

/// The same reading for a model in a given directory (the truth matrix
/// runs its own bench server from the directory it is handed).
pub(crate) fn template_forces_thought_in(dir: &std::path::Path, model_name: &str) -> bool {
    crate::gguf::read_meta(&dir.join(model_name)).map(|m| m.template_forced_thought).unwrap_or(false)
}

/// Everything a chat turn does to be answered without thinking, applied to
/// a request body whose `messages` are built: the engine's budget / effort
/// (chat_turn_reasoning_controls) and, for a template that forces a
/// thought or leaves the model to open its own turn, the prefill. One shape for the app's chat turn
/// and the truth matrix's chat legs, so the matrix asks the way the app
/// asks (the matrix kept reporting "thought first despite the
/// no-thinking ask" for a model the app had already fixed). Returns
/// whether the reply was prefilled.
pub(crate) fn apply_no_think(body: &mut serde_json::Value, dir: &std::path::Path, model: &str) -> bool {
    let controls = chat_turn_reasoning_controls(model);
    controls.apply(body);
    let prefill = template_forces_thought_in(dir, model) || controls.opens_reply_as_text(body);
    if prefill {
        if let Some(arr) = body["messages"].as_array_mut() {
            arr.push(serde_json::json!({ "role": "assistant", "content": REPLY_PREFILL }));
        }
    }
    prefill
}

/// `apply_no_think` for a model in the app's own models folder.
pub(crate) fn apply_no_think_here(body: &mut serde_json::Value, model: &str) -> bool {
    match CURRENT_MODELS_DIR.lock().ok().and_then(|d| d.clone()) {
        Some(dir) => apply_no_think(body, &dir, model),
        None => false,
    }
}

/// The assistant prefill that starts a reply for the model: one space. A
/// template that forces a thought wraps it as an empty thinking block
/// followed by the reply's first character; a template that leaves the
/// model to open its own turn writes the turn's opening, as text, in
/// front of it. The stream drops the leading whitespace it produces.
pub(crate) const REPLY_PREFILL: &str = " ";

/// How much memory the chat engine may use to keep the states of past
/// prompts, in MiB: a sixteenth of the machine's memory, at least 512 and
/// at most 2,048.
pub(crate) fn prompt_store_mib(total_ram_gb: f64) -> u32 {
    ((total_ram_gb.max(0.0) * 1024.0 / 16.0) as u32).clamp(512, 2048)
}

#[cfg(test)]
mod prompt_store_tests {
    #[test]
    fn the_prompt_store_is_a_share_of_the_machines_memory() {
        assert_eq!(super::prompt_store_mib(4.0), 512, "a small machine still keeps a few conversations warm");
        assert_eq!(super::prompt_store_mib(16.0), 1024);
        assert_eq!(super::prompt_store_mib(24.0), 1536);
        assert_eq!(super::prompt_store_mib(64.0), 2048, "never the engine's own 8 GB");
        assert_eq!(super::prompt_store_mib(0.0), 512);
    }
}

/// The engine's `--reasoning` flag for a model, from its own template:
/// `off` for a model whose template declares a thinking switch (the app
/// turns thinking on per request, report mode), `auto` for one that does
/// not - that model thinks regardless, and only with `auto` does the engine
/// extract its thoughts into reasoning_content instead of leaving them
/// untagged in the reply (LFM2.5, 2026-10-01: the thinking and a restated
/// system line appeared as the answer). Read from the file, never the name.
pub(crate) fn reasoning_flag_for(model_name: Option<&str>) -> &'static str {
    match model_name {
        Some(name) if !model_thinks_on_request(name) => "auto",
        _ => "off",
    }
}

fn current_meta_flag_reasoning_strength(model_name: &str) -> bool {
    (|| {
        let dir = CURRENT_MODELS_DIR.lock().ok()?.clone()?;
        Some(crate::gguf::read_meta(&dir.join(model_name)).ok()?.template_reasoning_strength)
    })()
    .unwrap_or(false)
}

pub(crate) fn chat_stop_strings_with(model_name: &str, tool_call_marker: Option<&'static str>) -> serde_json::Value {
    if is_harmony_model(model_name) {
        return serde_json::json!([]);
    }
    let mut stops = vec![
        "<|end|>",           // Phi-4, Phi-3
        "<|endoftext|>",     // Phi-4, Phi-3
        "<|im_end|>",        // Qwen, DeepSeek
        "<end_of_turn>",     // Gemma
        "</s>",              // Mistral, Llama
        "<|eot_id|>",        // Llama 3
    ];
    // A tool-trained model sometimes answers a PLAIN chat in its
    // tool-call channel ("<|tool_call_start|>[code_blocks()]..."). Chat
    // turns carry no tools, so that channel is noise for ANY model - and
    // the model's own template says which opener its format uses (read
    // at parse time, never from a name). The agent path through the
    // local server declares real tools and does not use these stops.
    if let Some(marker) = tool_call_marker {
        stops.push(marker);
    }
    // The model's own turn closer, from its template: the list above
    // knows the common ones, the template knows this one (Gemma 4's
    // "<turn|>" is not Gemma 3's "<end_of_turn>").
    if let Some(closer) = turn_end_for_current(model_name) {
        if !stops.contains(&closer) {
            stops.push(closer);
        }
    }
    // And its end token, where that shows as text.
    if let Some(end) = end_token_text_for_current(model_name) {
        if !stops.contains(&end) {
            stops.push(end);
        }
    }
    serde_json::json!(stops)
}

/// True when the device args put every layer on the CPU (`-ngl 0` /
/// `--device none`) - there is no graphics memory to split against.
fn args_force_cpu(args: &[String]) -> bool {
    args.windows(2).any(|w| {
        (w[0] == "-ngl" && w[1] == "0") || (w[0] == "--device" && w[1] == "none")
    })
}

/// The engine sees graphics, and all of it is integrated (shares main
/// memory): the machine the processor may beat. False when the probe fails
/// or nothing is listed.
pub(crate) async fn only_integrated_gpu(app_handle: &AppHandle) -> bool {
    if !crate::gpu_safety::gpu_allowed(app_handle) || crate::gpu_safety::device_unsupported(app_handle).is_some() {
        return false;
    }
    let probe_dir = get_models_dir(app_handle).unwrap_or_else(|_| std::env::temp_dir());
    let Ok(cmd) = chat_server_command(app_handle, &probe_dir) else { return false };
    let Ok(Ok(output)) = tokio::time::timeout(std::time::Duration::from_secs(15), cmd.args(["--list-devices"]).output()).await else { return false };
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    let devices = parse_gpu_devices(&text);
    !devices.is_empty() && devices.iter().all(|d| d.integrated)
}

/// The engine arguments for a load that must not touch any graphics device.
/// `--device none` as well as `-ngl 0`: with the layers at 0 alone the
/// engine still opens the graphics device, so a driver it cannot use
/// (field: Intel HD 4600, "does not support 16-bit storage") fails the
/// load again and no chat model ever comes up, while the embed server,
/// which has always passed `--device none`, loads.
fn processor_only_args() -> Vec<String> {
    ["-ngl", "0", "--device", "none"].iter().map(|s| s.to_string()).collect()
}

pub(crate) async fn select_gpu_device_args(app_handle: &AppHandle) -> Vec<String> {
    gpu_args_for(app_handle, None).await
}

pub(crate) async fn gpu_args_for(app_handle: &AppHandle, plan: Option<&GpuPlan>) -> Vec<String> {
    // Escape hatch: force CPU-only inference with FLOWSTA_CPU_ONLY=1. Some
    // setups (notably NVIDIA + Wayland + Vulkan compute) hard-hang the whole
    // system under GPU load; `-ngl 0` keeps every layer on the CPU. Slower, but
    // it takes the GPU out of the loop entirely (no Vulkan enumeration either).
    if std::env::var("FLOWSTA_CPU_ONLY").map(|v| v != "0").unwrap_or(false) {
        log::info!("[LLM] FLOWSTA_CPU_ONLY set - forcing CPU inference (-ngl 0, --device none)");
        return processor_only_args();
    }

    // GPU crash-loop safety net: if recent GPU runs hard-crashed the system
    // (e.g. an NVIDIA+Wayland Vulkan hang), fall back to CPU automatically.
    if !crate::gpu_safety::gpu_allowed(app_handle) {
        log::warn!("[LLM] GPU safe mode active - running on CPU (-ngl 0, --device none)");
        return processor_only_args();
    }

    // The engine itself declared this GPU unusable (crippled Vulkan driver,
    // CUDA arch below the build floor). Deterministic - retrying the GPU
    // reproduces the same crash, so go straight to CPU until the user
    // retries from Settings (e.g. after a driver update).
    if let Some(reason) = crate::gpu_safety::device_unsupported(app_handle) {
        log::warn!("[LLM] GPU marked unsupported ({reason}) - running on CPU (-ngl 0, --device none)");
        return processor_only_args();
    }

    let probe_dir = get_models_dir(app_handle).unwrap_or_else(|_| std::env::temp_dir());
    let cmd = match chat_server_command(app_handle, &probe_dir) {
        Ok(c) => c.args(["--list-devices"]),
        Err(e) => {
            log::error!("[LLM] device probe skipped - engine command unavailable: {e}");
            return Vec::new();
        }
    };
    // BOUNDED wait: on some machines the probe process never exits (deep
    // Vulkan init hanging on an old driver, or antivirus holding a fresh
    // binary) - an unbounded await here stalled the ENTIRE load silently
    // and permanently, with no error and no engine output (GTX 960M field
    // case, every load since the machine switched to the bundled engine).
    // On timeout, force CPU with the GPU stack fully out of the loop
    // (--device none, like the embed/util servers) so the real server
    // can't hang in the same place. The hung probe child is left behind
    // (killing through a dropped future isn't possible); the startup
    // instance sweep clears it next launch.
    let output = match tokio::time::timeout(
        std::time::Duration::from_secs(15),
        cmd.output(),
    )
    .await
    {
        Ok(Ok(o)) => o,
        Ok(Err(_)) => return Vec::new(),
        Err(_) => {
            log::warn!(
                "[LLM] device probe produced no result in 15s - forcing CPU \
                 with GPU init skipped (--device none). A driver update may \
                 restore GPU use."
            );
            return processor_only_args();
        }
    };
    let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
    combined.push_str(&String::from_utf8_lossy(&output.stderr));

    let devices = parse_gpu_devices(&combined);
    let discrete: Vec<&GpuDevice> = devices.iter().filter(|d| !d.integrated).collect();
    if discrete.is_empty() {
        return Vec::new(); // iGPU-only / Metal / CPU - leave the default alone
    }

    DISCRETE_CARDS.store(discrete.len(), std::sync::atomic::Ordering::Relaxed);
    let owned: Vec<GpuDevice> = discrete.into_iter().cloned().collect();
    device_args_for(&owned, plan)
}

/// What the chat server should know about the model it is about to load,
/// so several cards can be used the right way (see `device_args_for`).
pub(crate) struct GpuPlan {
    pub model: String,
    pub need_gb: f64,
}

/// Several discrete cards: the BIGGEST alone when the model fits it (a
/// token passes through every pooled card in turn, so pooling is always
/// slower than the fast card alone - the three-card Blackwell box measured
/// its RTX PRO 6000 alone at full speed); pooled with `--tensor-split` when
/// it does not fit, or when the person chose "Pool all cards" in Fine-tune.
/// Without a plan (helpers, probes): the biggest alone.
fn device_args_for(discrete: &[GpuDevice], plan: Option<&GpuPlan>) -> Vec<String> {
    if discrete.is_empty() {
        return Vec::new();
    }
    let biggest = discrete.iter().max_by_key(|d| d.free_mib).expect("non-empty");
    let choice = plan.and_then(|p| crate::tuning::gpu_choice_static(&p.model));
    let pool = discrete.len() >= 2
        && match choice {
            Some(crate::tuning::GpuChoice::Pool) => true,
            Some(crate::tuning::GpuChoice::Biggest) => false,
            None => plan.map(|p| p.need_gb > 0.9 * biggest.free_mib as f64 / 1024.0).unwrap_or(false),
        };
    let args = if pool { pooled_args(discrete) } else { vec!["--device".to_string(), biggest.id.clone()] };
    let names = discrete.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(", ");
    log::info!(
        "[LLM] GPU selection - {} ({names}): {:?}",
        if discrete.len() < 2 { "the discrete card" } else if pool { "pooled across every card" } else { "the biggest card alone" },
        args
    );
    args
}

fn pooled_args(discrete: &[GpuDevice]) -> Vec<String> {
    let list = discrete.iter().map(|d| d.id.as_str()).collect::<Vec<_>>().join(",");
    let split = discrete.iter().map(|d| d.free_mib.to_string()).collect::<Vec<_>>().join(",");
    vec!["--device".to_string(), list, "--tensor-split".to_string(), split]
}

/// The device flags for a Fine-tune choice, for the bench's arms.
pub(crate) async fn device_args_for_choice(app_handle: &AppHandle, choice: crate::tuning::GpuChoice) -> Vec<String> {
    let devices = engine_devices(app_handle).await.unwrap_or_default();
    let discrete: Vec<GpuDevice> = devices.into_iter().filter(|d| !d.integrated).collect();
    if discrete.len() < 2 {
        return select_gpu_device_args(app_handle).await;
    }
    match choice {
        crate::tuning::GpuChoice::Pool => pooled_args(&discrete),
        crate::tuning::GpuChoice::Biggest => {
            let biggest = discrete.iter().max_by_key(|d| d.free_mib).expect("non-empty");
            vec!["--device".to_string(), biggest.id.clone()]
        }
    }
}

/// The engine's device list, or None when it could not be asked.
pub(crate) async fn engine_devices(app_handle: &AppHandle) -> Option<Vec<GpuDevice>> {
    let probe_dir = get_models_dir(app_handle).unwrap_or_else(|_| std::env::temp_dir());
    let cmd = chat_server_command(app_handle, &probe_dir).ok()?;
    let output = tokio::time::timeout(std::time::Duration::from_secs(15), cmd.args(["--list-devices"]).output()).await.ok()?.ok()?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Some(parse_gpu_devices(&text))
}

/// Free VRAM (MiB) on the discrete GPU(s) the chat server uses, from
/// `--list-devices` - this reflects what's ACTUALLY free after the webview etc.
/// (unlike total heap size, which over-counts on small cards). `None` in CPU
/// mode → caller falls back to system RAM. Cached ~20s so the router can call it
/// per request without re-spawning the probe.
/// (biggest card's free, pooled free across every discrete card), MiB.
static VRAM_CACHE: std::sync::OnceLock<tokio::sync::Mutex<Option<(std::time::Instant, Option<(u64, u64)>)>>> =
    std::sync::OnceLock::new();
/// Discrete cards the last probe saw (the Fine-tune row shows from two).
static DISCRETE_CARDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// A card of its own was seen at least once this session. It stays set: a
/// later probe that lists no card (one that ran while an engine was being
/// stopped, say) does not make the computer a card-less one.
static CARD_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) fn discrete_card_count() -> usize {
    DISCRETE_CARDS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Forget the cached free-VRAM figure (after a load or a stop changed it).
pub(crate) async fn invalidate_vram_cache() {
    if let Some(c) = VRAM_CACHE.get() {
        *c.lock().await = None;
    }
}

/// Free memory on the BIGGEST discrete card - what a model is sized and
/// graded against, because it runs on one card unless pooled on purpose
/// (`pooled_vram_mib`). A pooled sum credited a three-card box with memory
/// no single load could use.
pub async fn available_vram_mib(app_handle: &AppHandle) -> Option<u64> {
    vram_figures(app_handle).await.map(|(biggest, _)| biggest)
}

/// The biggest card's free memory read now, past the kept figure (which
/// holds a failed reading for 20 s like any other).
pub(crate) async fn fresh_vram_mib(app_handle: &AppHandle) -> Option<u64> {
    let fresh = compute_available_vram_mib(app_handle).await;
    let cache = VRAM_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    *cache.lock().await = Some((std::time::Instant::now(), fresh));
    fresh.map(|(biggest, _)| biggest)
}

/// Free memory across every discrete card together: what a load pooled
/// with `--tensor-split` can count on.
pub async fn pooled_vram_mib(app_handle: &AppHandle) -> Option<u64> {
    vram_figures(app_handle).await.map(|(_, pooled)| pooled)
}

async fn vram_figures(app_handle: &AppHandle) -> Option<(u64, u64)> {
    use std::time::{Duration, Instant};
    let cache = VRAM_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    if let Some((t, v)) = cache.lock().await.as_ref() {
        if t.elapsed() < Duration::from_secs(20) {
            return *v;
        }
    }
    let fresh = compute_available_vram_mib(app_handle).await;
    *cache.lock().await = Some((Instant::now(), fresh));
    fresh
}

// ── Helper placement (the headroom rule) ─────────────────────────────
// The memory model and the helper model run beside the chat model. They
// take the card only when a chat model is ready and the measured figure
// leaves room past a margin; they go back to the processor before any
// switch. Automatic by default; Settings › Engines can keep them on the
// processor. A helper that fails to come up on the card is remembered
// per machine and stays on the processor - its failures never touch the
// chat engine's crash ladder.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HelperPlace {
    Cpu,
    Card,
}

impl HelperPlace {
    pub fn word(self) -> &'static str {
        match self {
            HelperPlace::Cpu => "processor",
            HelperPlace::Card => "card",
        }
    }
}

/// The latest verdict: (memory model, helper). Processor until a chat
/// model is ready and the figure says there is room.
static HELPER_VERDICT: std::sync::Mutex<(HelperPlace, HelperPlace)> =
    std::sync::Mutex::new((HelperPlace::Cpu, HelperPlace::Cpu));
/// Requests in flight on each helper - a placement change waits for zero.
static EMBED_INFLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static UTIL_INFLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Room kept for the chat model's own growth (prompt cache, activations).
const HELPER_MARGIN_GB: f64 = 0.75;
/// Mirrors UTILITY_MODEL.filename in src/data/recommended-models.ts.
pub(crate) const UTILITY_MODEL_FILE: &str = "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf";
const EMBED_CTX: u64 = 512;
const UTIL_CTX: u64 = 4096;

/// Threads for a helper: about half the processor. A helper generating on
/// the processor spun every core at the person's own priority, and with the
/// agent and the chat model beside it the desktop could stop answering (a
/// 16 GB machine with a 4 GB card).
fn helper_threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).div_ceil(2).max(1)
}

/// The nice value a helper runs at on Linux and macOS (0 = the person's own
/// programs, 19 = only what nothing else wants).
#[cfg(unix)]
const HELPER_NICE: libc::c_int = 10;

/// Run a helper below the person's own programs: what they are doing
/// always comes first. Linux sets nice per thread, so every thread the
/// helper has now (called at spawn, before the engine makes its workers,
/// and again once it answers); macOS for the whole process; Windows the
/// process's class, below normal. Best effort: a refusal leaves it as it was.
fn lower_priority(pid: u32) {
    #[cfg(target_os = "linux")]
    {
        if let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) {
            for t in tasks.flatten() {
                if let Ok(tid) = t.file_name().to_string_lossy().parse::<libc::id_t>() {
                    // SAFETY: setpriority takes plain integers and only reads them.
                    unsafe { libc::setpriority(libc::PRIO_PROCESS, tid, HELPER_NICE) };
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        // SAFETY: as above.
        unsafe { libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, HELPER_NICE) };
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, PROCESS_SET_INFORMATION};
        // SAFETY: the handle is checked before use and closed after.
        unsafe {
            let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
            if !h.is_null() {
                SetPriorityClass(h, BELOW_NORMAL_PRIORITY_CLASS);
                CloseHandle(h);
            }
        }
    }
}

#[cfg(test)]
mod gentle_helper_tests {
    #[test]
    fn a_helper_gets_about_half_the_processor() {
        let all = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let t = super::helper_threads();
        assert!(t >= 1 && t <= all && t * 2 >= all, "{t} of {all}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_helper_runs_below_the_persons_programs() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().expect("sleep starts");
        super::lower_priority(child.id());
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", child.id())).expect("its stat");
        let _ = child.kill();
        // After the command name in parentheses: field 3 (state) first, field 19 (nice) at 16.
        let after = &stat[stat.rfind(')').expect("a command name") + 2..];
        let nice: i32 = after.split_whitespace().nth(16).expect("a nice field").parse().expect("a number");
        assert_eq!(nice, super::HELPER_NICE);
    }
}

struct Inflight(&'static std::sync::atomic::AtomicUsize);
impl Inflight {
    fn new(c: &'static std::sync::atomic::AtomicUsize) -> Self {
        c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Inflight(c)
    }
}
impl Drop for Inflight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

pub(crate) fn helper_verdict() -> (HelperPlace, HelperPlace) {
    *HELPER_VERDICT.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_helper_verdict(v: (HelperPlace, HelperPlace)) {
    *HELPER_VERDICT.lock().unwrap_or_else(|e| e.into_inner()) = v;
}

#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
struct HelperPlacementMemo {
    embed_failed_at: Option<i64>,
    util_failed_at: Option<i64>,
}

fn helper_memo_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("helper-placement.json"))
}

fn helper_memo_read(app: &AppHandle) -> HelperPlacementMemo {
    helper_memo_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// A helper that failed on the card within the last 30 days stays on the
/// processor (a driver update or a new card is the reason to try again).
fn helper_card_failed_recently(app: &AppHandle, embed: bool) -> bool {
    let m = helper_memo_read(app);
    let at = if embed { m.embed_failed_at } else { m.util_failed_at };
    at.map(|t| chrono_now_secs() - t < 30 * 24 * 3600).unwrap_or(false)
}

fn note_helper_card_failure(app: &AppHandle, embed: bool) {
    let Some(p) = helper_memo_path(app) else { return };
    let mut m = helper_memo_read(app);
    if embed {
        m.embed_failed_at = Some(chrono_now_secs());
    } else {
        m.util_failed_at = Some(chrono_now_secs());
    }
    if let Ok(s) = serde_json::to_string_pretty(&m) {
        let _ = std::fs::write(p, s);
    }
}

/// Settings › Engines "Helper models": "cpu" keeps them on the processor.
fn helper_placement_pref_cpu(app: &AppHandle) -> bool {
    use tauri_plugin_store::StoreExt;
    app.store("settings.json")
        .ok()
        .and_then(|s| s.get("helperPlacement"))
        .and_then(|v| v.as_str().map(|s| s == "cpu"))
        .unwrap_or(false)
}

/// What a helper takes on the card: its measured footprint at this shape
/// when one exists, else the estimate from its header.
fn helper_need_gb(app: &AppHandle, file: &str, ctx: u64) -> Option<f64> {
    if let Some(c) = load_calibration_read(app, file).filter(|c| c.matches(ctx, false) && c.actual_gb > 0.05) {
        return Some(c.actual_gb);
    }
    let path = get_models_dir(app).ok()?.join(file);
    let meta = crate::gguf::read_meta(&path).ok()?;
    let size = std::fs::metadata(&path).ok()?.len();
    Some(crate::fit::model_need(&meta, size, ctx).2)
}

/// How a helper starts on the processor: no card, and the model READ INTO
/// memory instead of mapped from the file. The processor engine repacks a
/// quantized model into a faster layout at load - a second copy; with the
/// file mapped as well, the first copy stays resident and is never read
/// again. Measured 2026-09-22 (Ministral-3B Q4_K_M, ctx 4096): mapped 4.03 GB,
/// read into memory 2.73 GB, the same 35 tok/s reading speed, ready in 5 s.
/// `--load-mode none` is the spelling since llama.cpp v0.4.1 (`--no-mmap`
/// was removed there); re-check it on every engine bump.
fn helper_processor_args() -> Vec<String> {
    ["--device", "none", "-ngl", "0", "--load-mode", "none"].iter().map(|s| s.to_string()).collect()
}

/// The footprint record of a PROCESSOR placement lives beside the card one,
/// under its own key: older builds look a model up by its bare file name.
pub(crate) fn processor_record_key(file: &str) -> String {
    format!("{file}@cpu")
}

/// What a helper holds in RAM on the processor: its measured footprint at
/// this context when one exists, else the estimate from its header.
fn helper_ram_need_gb(app: &AppHandle, file: &str, ctx: u64) -> Option<f64> {
    if let Some(c) = load_calibration_read(app, &processor_record_key(file)).filter(|c| c.matches(ctx, false) && c.actual_gb > 0.05) {
        return Some(c.actual_gb);
    }
    let path = get_models_dir(app).ok()?.join(file);
    let meta = crate::gguf::read_meta(&path).ok()?;
    let size = std::fs::metadata(&path).ok()?.len();
    Some(crate::fit::model_need(&meta, size, ctx).2)
}

/// Memory left to the rest of the machine after a helper starts on the
/// processor. Below it the helper does not start: on a 16 GB machine a
/// helper that did not fit pushed 2.5 GB of OTHER programs to swap.
const HELPER_RAM_MARGIN_GB: f64 = 1.0;

/// Is there room in RAM, right now, for this helper on the processor? Said
/// once per helper until it next starts (it is asked for on every turn).
fn helper_has_ram_room(app: &AppHandle, file: &str, ctx: u64, what: &'static str, said: &std::sync::atomic::AtomicBool) -> bool {
    use std::sync::atomic::Ordering::SeqCst;
    let Some(need) = helper_ram_need_gb(app, file, ctx) else { return true };
    // The figure the grader and the loader use: on macOS "available" leaves
    // out what the system frees on demand, and the helper was refused on a
    // 16 GB Mac with 6 GB really free (10-20).
    let free = grading_memory_bytes() as f64 / 1024f64.powi(3);
    if free - need >= HELPER_RAM_MARGIN_GB {
        said.store(false, SeqCst);
        return true;
    }
    if !said.swap(true, SeqCst) {
        log::warn!(
            "[helpers] {what} not started on the processor: it holds {need:.2} GB and {free:.2} GB of memory is free ({HELPER_RAM_MARGIN_GB:.2} GB is kept for everything else) - tried again when there is room"
        );
    }
    false
}
static EMBED_NO_ROOM_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static UTIL_NO_ROOM_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Linux only: the kernel's own memory-pressure figure, the share of the
/// last ten seconds in which EVERY task was stalled on memory (swapping,
/// page-cache thrash). Elsewhere `None`: those systems decide on free
/// memory alone.
fn memory_pressure_full_avg10() -> Option<f64> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    parse_pressure_full_avg10(&std::fs::read_to_string("/proc/pressure/memory").ok()?)
}

/// The `full avg10=` figure of a `/proc/pressure/memory` text.
fn parse_pressure_full_avg10(text: &str) -> Option<f64> {
    let line = text.lines().find(|l| l.starts_with("full"))?;
    line.split_whitespace()
        .find_map(|kv| kv.strip_prefix("avg10="))
        .and_then(|v| v.parse::<f64>().ok())
}

#[cfg(test)]
mod pressure_tests {
    #[test]
    fn reads_the_full_line_only() {
        let text = "some avg10=5.04 avg60=22.84 avg300=20.77 total=205240675
full avg10=4.82 avg60=21.13 avg300=19.31 total=191466652
";
        assert_eq!(super::parse_pressure_full_avg10(text), Some(4.82));
        assert_eq!(super::parse_pressure_full_avg10("some avg10=1.0
"), None);
        assert_eq!(super::parse_pressure_full_avg10(""), None);
    }
}

/// Below this much free memory, for two readings in a row, the machine is
/// short (the same margin a helper must leave when it starts).
const GIVE_BACK_FREE_GB: f64 = HELPER_RAM_MARGIN_GB;
/// Above this share of stalled time the machine is thrashing, whatever the
/// free figure says (the dev box read 21 with the swap full, 2 at rest).
const GIVE_BACK_PRESSURE: f64 = 10.0;
/// A helper worth giving back: the memory model holds ~0.2 GB and is
/// asked for on every turn, so it stays; the helper model holds ~2.7.
const GIVE_BACK_MIN_GB: f64 = 0.5;

/// The verdict from one reading: short when free memory has sat under the
/// margin for two readings in a row, or when the kernel reports the machine
/// stalled on memory. Returns the verdict and the updated low-reading count.
fn machine_is_short(free_gb: f64, pressure: Option<f64>, low_readings: u8) -> (bool, u8) {
    let low = if free_gb < GIVE_BACK_FREE_GB { low_readings.saturating_add(1) } else { 0 };
    (low >= 2 || pressure.map(|p| p >= GIVE_BACK_PRESSURE).unwrap_or(false), low)
}

#[cfg(test)]
mod give_back_tests {
    use super::machine_is_short;
    #[test]
    fn two_low_readings_or_kernel_pressure() {
        assert_eq!(machine_is_short(8.0, Some(2.0), 0), (false, 0));
        assert_eq!(machine_is_short(0.5, Some(2.0), 0), (false, 1), "one low reading is not yet short");
        assert_eq!(machine_is_short(0.5, Some(2.0), 1), (true, 2), "two in a row are");
        assert_eq!(machine_is_short(3.0, Some(21.0), 0), (true, 0), "the kernel's stall figure alone is enough");
        assert_eq!(machine_is_short(3.0, None, 1), (false, 0), "a good reading resets the count");
        assert_eq!(machine_is_short(0.5, None, 5), (true, 6));
    }
}

/// A helper that had room when it started keeps its memory while the rest
/// of the machine runs short (the dev box 2026-09-23: the browser grew,
/// the swap filled, the chat model's weights were paged out and read back
/// on every reply). This watch reads the machine every ten seconds and,
/// under pressure, stops an IDLE helper on the processor and says so; it
/// starts again on demand, through the same room check as any start.
/// The pressure watch's latest verdict: the machine is short of memory
/// (two low readings in a row, or the kernel's stall figure). Read by the
/// inference server before it puts a subagent's call on this device.
pub static MACHINE_SHORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True while the pressure watch says the machine is short of memory.
pub fn machine_short_now() -> bool {
    MACHINE_SHORT.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn start_memory_pressure_watch(app: &AppHandle) {
    use std::sync::atomic::Ordering::SeqCst;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut low_readings = 0u8;
        let mut last_gave_back: Option<std::time::Instant> = None;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            let free_gb = available_memory_bytes() as f64 / 1024f64.powi(3);
            let pressure = memory_pressure_full_avg10();
            let short;
            (short, low_readings) = machine_is_short(free_gb, pressure, low_readings);
            MACHINE_SHORT.store(short, std::sync::atomic::Ordering::Relaxed);
            // A model kept ready in the second seat gives way before
            // anything else: when memory is short, and when another program
            // has taken the graphics card since our latest load.
            if our_engine_is_up(SECOND) && !crate::matrix::matrix_running() {
                let st = app.state::<LLMState>();
                let card = {
                    let base = SEAT_FLAGS[FIRST].free_after_load_mib.load(SeqCst);
                    if base == 0 {
                        false
                    } else {
                        invalidate_vram_cache().await;
                        match available_vram_mib(&app).await {
                            Some(free_now) => others_took_card(base, (helpers_on_card_gb(&app, &st).await * 1024.0) as u64, free_now as u64),
                            None => false,
                        }
                    }
                };
                if short || card {
                    let why = if short { "memory is short" } else { "another program is using the graphics card" };
                    if second_seat_gives_way(&app, why).await {
                        low_readings = 0;
                        continue;
                    }
                }
            }
            if !short {
                continue;
            }
            if last_gave_back.map(|t| t.elapsed().as_secs() < 60).unwrap_or(false) {
                continue;
            }
            let st = app.state::<LLMState>();
            let Some(util_file) = st.util_model.lock().await.clone() else { continue };
            if !*st.util_running.lock().await || *st.util_place.lock().await != HelperPlace::Cpu {
                continue;
            }
            let held = helper_ram_need_gb(&app, &util_file, UTIL_CTX).unwrap_or(0.0);
            if held < GIVE_BACK_MIN_GB {
                continue;
            }
            // Under the start lock so a start in progress finishes first and
            // a request arriving now waits for the stop, then restarts it
            // through the room check.
            let _startup = st.util_startup.lock().await;
            if UTIL_INFLIGHT.load(SeqCst) > 0 || !*st.util_running.lock().await {
                continue;
            }
            stop_utility_server_inner(&st).await;
            drop(_startup);
            last_gave_back = Some(std::time::Instant::now());
            low_readings = 0;
            log::warn!(
                "[helpers] helper model stopped to give back {held:.2} GB: {free_gb:.2} GB of memory was free{} - it starts again when needed and there is room",
                pressure.map(|p| format!(", {p:.0}% of the last ten seconds stalled on memory")).unwrap_or_default()
            );
            let _ = app.emit(
                "helper-gave-back",
                serde_json::json!({ "what": "helper model", "held_gb": held, "free_gb": free_gb }),
            );
        }
    });
}

/// A helper that came up on the processor: record what it holds, read from
/// the OS by pid (resident memory - the same figure a task manager shows).
/// A card placement has been measured since the first build; a processor
/// one never was, so an estimate 1.25 GB under could never correct itself.
fn helper_ram_measure_after_ready(app: AppHandle, model: String, ctx: u64, pid: u32, what: &'static str) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        let pid = sysinfo::Pid::from_u32(pid);
        let mut sys = sysinfo::System::new();
        sys.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[pid]),
            true,
            sysinfo::ProcessRefreshKind::nothing().with_memory(),
        );
        let Some(bytes) = sys.process(pid).map(|p| p.memory()).filter(|b| *b > 0) else { return };
        let actual = bytes as f64 / 1024f64.powi(3);
        let path_need = get_models_dir(&app).ok().map(|d| d.join(&model));
        let predicted = path_need
            .and_then(|p| Some((crate::gguf::read_meta(&p).ok()?, std::fs::metadata(&p).ok()?.len())))
            .map(|(meta, size)| crate::fit::model_need(&meta, size, ctx).2)
            .unwrap_or(0.0);
        log::info!("[helpers] {what} on the processor holds {actual:.2} GB (estimate {predicted:.2}, resident memory by pid)");
        load_calibration_write(&app, &processor_record_key(&model), LoadCalibration {
            ctx,
            kv_q8: false,
            moe_cpu_layers: None,
            predicted_gb: predicted,
            actual_gb: actual,
            at: chrono_now_secs(),
        });
    });
}

/// Why a helper's need is not known: almost always the file is not there.
fn helper_need_unknown(app: &AppHandle, file: &str) -> String {
    let there = get_models_dir(app).map(|d| d.join(file).is_file()).unwrap_or(false);
    if there { "its file could not be read".into() } else { "not installed".into() }
}

/// Decide where the helpers run, from the figure of THIS moment. Called
/// a few seconds after a chat model is ready; the verdict applies at each
/// helper's next start (an idle helper moves right away).
pub(crate) async fn decide_helper_placement(app: &AppHandle) -> (HelperPlace, HelperPlace) {
    use HelperPlace::*;
    let st = app.state::<LLMState>();
    if helper_placement_pref_cpu(app) {
        set_helper_verdict((Cpu, Cpu));
        log::info!("[helpers] kept on the processor - Settings › Engines");
        return (Cpu, Cpu);
    }
    if !*st.first().is_server_running.lock().await {
        set_helper_verdict((Cpu, Cpu));
        return (Cpu, Cpu);
    }
    let free_gb = match available_vram_mib(app).await {
        Some(mib) => mib as f64 / 1024.0,
        None => {
            // Apple unified memory: the card IS the RAM; a helper on Metal
            // is a speed choice inside the RAM headroom, 2 GB kept back.
            // Apple Silicon only - the bundled Intel Mac engine has no
            // graphics path, so an Intel Mac is a processor machine.
            if cfg!(all(target_os = "macos", target_arch = "aarch64")) && crate::gpu_safety::gpu_allowed(app) {
                (grading_memory_bytes() as f64 / (1024.0 * 1024.0 * 1024.0) - 2.0).max(0.0)
            } else {
                set_helper_verdict((Cpu, Cpu));
                log::info!("[helpers] on the processor - no graphics figure on this machine");
                return (Cpu, Cpu);
            }
        }
    };
    let embed_file = st.embed_model.lock().await.clone().unwrap_or_else(|| crate::corpus::EMBEDDING_MODEL_FILE.to_string());
    let util_file = st.util_model.lock().await.clone().unwrap_or_else(|| UTILITY_MODEL_FILE.to_string());
    let need_e = helper_need_gb(app, &embed_file, EMBED_CTX);
    let need_u = helper_need_gb(app, &util_file, UTIL_CTX);
    let mut left = free_gb;
    let embed = match need_e {
        Some(n) if !helper_card_failed_recently(app, true) && left - n >= HELPER_MARGIN_GB => {
            left -= n;
            Card
        }
        _ => Cpu,
    };
    let util = match need_u {
        Some(n) if !helper_card_failed_recently(app, false) && left - n >= HELPER_MARGIN_GB => Card,
        _ => Cpu,
    };
    log::info!(
        "[helpers] memory model: {} (card need: {}), helper: {} (card need: {}) - free {free_gb:.2} GB by the {}, {HELPER_MARGIN_GB:.2} GB kept for the chat model",
        embed.word(),
        need_e.map(|n| format!("{n:.2} GB")).unwrap_or_else(|| helper_need_unknown(app, &embed_file)),
        util.word(),
        need_u.map(|n| format!("{n:.2} GB")).unwrap_or_else(|| helper_need_unknown(app, &util_file)),
        vram_figure_source()
    );
    set_helper_verdict((embed, util));
    (embed, util)
}

/// Apply a fresh verdict to helpers already running: an idle helper whose
/// placement differs restarts now; a busy one moves at its next start.
pub(crate) async fn move_idle_helpers(app: &AppHandle) {
    let (e, u) = helper_verdict();
    let st = app.state::<LLMState>();
    let embed_model = st.embed_model.lock().await.clone();
    if let Some(m) = embed_model {
        if *st.embed_running.lock().await && *st.embed_place.lock().await != e && EMBED_INFLIGHT.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            if e == HelperPlace::Cpu {
                // The card filled: give it back and let the helper start
                // again only when a call needs it, through the processor's
                // room check - never moved onto the processor unasked (with
                // a large chat window filling the card, both helpers on the
                // processor stall the machine).
                log::info!("[helpers] memory model leaves the card (no room left): it starts again when a call needs it");
                stop_embedding_server_inner(st.inner()).await;
            } else if let Err(err) = ensure_embedding_server(app, &st, &m).await {
                log::warn!("[helpers] memory model could not move to the {}: {err}", e.word());
            }
        }
    }
    let util_model = st.util_model.lock().await.clone();
    if let Some(m) = util_model {
        if *st.util_running.lock().await && *st.util_place.lock().await != u && UTIL_INFLIGHT.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            if u == HelperPlace::Cpu {
                log::info!("[helpers] helper model leaves the card (no room left): it starts again when a call needs it");
                stop_utility_server_inner(st.inner()).await;
            } else if let Err(err) = ensure_utility_server(app, &st, &m).await {
                log::warn!("[helpers] helper model could not move to the {}: {err}", u.word());
            }
        }
    }
}

/// Before a chat-model switch or a maintenance stop: the card belongs to
/// the incoming model. Helpers on it stop now (they restart on demand on
/// the processor) and the verdict is re-taken once the new model is ready.
pub(crate) async fn helpers_off_card(state: &LLMState) {
    set_helper_verdict((HelperPlace::Cpu, HelperPlace::Cpu));
    if *state.embed_place.lock().await == HelperPlace::Card {
        log::info!("[helpers] memory model leaves the card for the switch");
        stop_embedding_server_inner(state).await;
    }
    if *state.util_place.lock().await == HelperPlace::Card {
        log::info!("[helpers] helper model leaves the card for the switch");
        stop_utility_server_inner(state).await;
    }
}

/// The driver's own device-level figure - used and total MiB summed over
/// the NVIDIA cards - from nvidia-smi. Under Windows' display driver model
/// the engine probe's "free" is a constant (total minus the desktop),
/// blind to the app's own servers: the audit of 2026-09-13 read 6.9 GB
/// "free" from the probe with 5.7 GB in use by the driver's count. This
/// figure tracks every process on both Windows and Linux, so it is the
/// base every consumer reads when an NVIDIA card is present.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DriverVram {
    pub used_mib: u64,
    pub total_mib: u64,
    /// Free on the single biggest card (the sum is the pooled figure).
    pub biggest_free_mib: u64,
}

impl DriverVram {
    pub fn free_mib(&self) -> u64 {
        self.total_mib.saturating_sub(self.used_mib)
    }
}

/// `nvidia-smi --query-gpu=memory.used,memory.total --format=csv,noheader,nounits`
/// prints one `used, total` line per card. Summed; a line that does not
/// parse is skipped; no parsable line = None.
pub(crate) fn parse_nvidia_smi_memory(text: &str) -> Option<DriverVram> {
    let mut used = 0u64;
    let mut total = 0u64;
    let mut biggest_free = 0u64;
    let mut any = false;
    for line in text.lines() {
        let mut parts = line.split(',').map(|p| p.trim());
        let (Some(u), Some(t)) = (parts.next(), parts.next()) else { continue };
        let (Ok(u), Ok(t)) = (u.parse::<u64>(), t.parse::<u64>()) else { continue };
        if t == 0 {
            continue;
        }
        used += u;
        total += t;
        biggest_free = biggest_free.max(t.saturating_sub(u));
        any = true;
    }
    any.then_some(DriverVram { used_mib: used, total_mib: total, biggest_free_mib: biggest_free })
}

/// Ask the driver. nvidia-smi ships with the NVIDIA driver on Linux (PATH)
/// and Windows (System32, or the driver's own folder on older installs).
/// None when it is absent or does not answer in 5 s.
async fn driver_vram() -> Option<DriverVram> {
    #[allow(unused_mut)]
    let mut candidates: Vec<std::path::PathBuf> = vec![std::path::PathBuf::from("nvidia-smi")];
    #[cfg(target_os = "windows")]
    {
        if let Ok(root) = std::env::var("SystemRoot") {
            candidates.push(std::path::PathBuf::from(root).join("System32").join("nvidia-smi.exe"));
        }
        if let Ok(pf) = std::env::var("ProgramFiles") {
            candidates.push(std::path::PathBuf::from(pf).join("NVIDIA Corporation").join("NVSMI").join("nvidia-smi.exe"));
        }
    }
    for bin in candidates {
        let mut cmd = tokio::process::Command::new(&bin);
        crate::webview_env::strip_tokio(&mut cmd);
        cmd.args(["--query-gpu=memory.used,memory.total", "--format=csv,noheader,nounits"]);
        #[cfg(target_os = "windows")]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let Ok(Ok(out)) = tokio::time::timeout(std::time::Duration::from_secs(5), cmd.output()).await else { continue };
        if !out.status.success() {
            continue;
        }
        if let Some(d) = parse_nvidia_smi_memory(&String::from_utf8_lossy(&out.stdout)) {
            return Some(d);
        }
    }
    None
}

/// The same driver figure, synchronously, for the truth matrix (std
/// Command; the legs run outside the async runtime's reach).
pub(crate) fn driver_vram_blocking() -> Option<DriverVram> {
    #[allow(unused_mut)]
    let mut candidates: Vec<std::path::PathBuf> = vec![std::path::PathBuf::from("nvidia-smi")];
    #[cfg(target_os = "windows")]
    {
        if let Ok(root) = std::env::var("SystemRoot") {
            candidates.push(std::path::PathBuf::from(root).join("System32").join("nvidia-smi.exe"));
        }
        if let Ok(pf) = std::env::var("ProgramFiles") {
            candidates.push(std::path::PathBuf::from(pf).join("NVIDIA Corporation").join("NVSMI").join("nvidia-smi.exe"));
        }
    }
    for bin in candidates {
        let mut cmd = std::process::Command::new(&bin);
        cmd.args(["--query-gpu=memory.used,memory.total", "--format=csv,noheader,nounits"]);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let Ok(out) = cmd.output() else { continue };
        if !out.status.success() {
            continue;
        }
        if let Some(d) = parse_nvidia_smi_memory(&String::from_utf8_lossy(&out.stdout)) {
            return Some(d);
        }
    }
    None
}

/// Where the last free-VRAM figure came from, for the grading log line.
static VRAM_SOURCE_DRIVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn vram_figure_source() -> &'static str {
    if VRAM_SOURCE_DRIVER.load(std::sync::atomic::Ordering::Relaxed) { "driver" } else { "engine probe" }
}

async fn compute_available_vram_mib(app_handle: &AppHandle) -> Option<(u64, u64)> {
    if std::env::var("FLOWSTA_CPU_ONLY").map(|v| v != "0").unwrap_or(false) {
        return None;
    }
    if !crate::gpu_safety::gpu_allowed(app_handle) {
        return None;
    }
    // Device verdict: the GPU exists but cannot run models. Reporting its
    // VRAM here would make fit badges, context sizing, and the router plan
    // for a GPU that will never be used - None keeps every consumer honest.
    if crate::gpu_safety::device_unsupported(app_handle).is_some() {
        return None;
    }
    let probe_dir = get_models_dir(app_handle).unwrap_or_else(|_| std::env::temp_dir());
    let cmd = chat_server_command(app_handle, &probe_dir)
        .ok()?
        .args(["--list-devices"]);
    // Bounded for the same reason as the device-selection probe: a probe
    // process that never exits must degrade to "no VRAM figure" (RAM-based
    // grading), not hang fit badges, the router, and the models page.
    let output = tokio::time::timeout(std::time::Duration::from_secs(15), cmd.output())
        .await
        .ok()?
        .ok()?;
    let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
    combined.push_str(&String::from_utf8_lossy(&output.stderr));
    let discrete: Vec<GpuDevice> = parse_gpu_devices(&combined)
        .into_iter()
        .filter(|d| !d.integrated)
        .collect();
    DISCRETE_CARDS.store(discrete.len(), std::sync::atomic::Ordering::Relaxed);
    if discrete.is_empty() {
        if CARD_SEEN.load(std::sync::atomic::Ordering::Relaxed) {
            log::warn!("[GPU] the device probe listed no card on a computer where one was seen this session - no free VRAM figure for now");
        }
        return None; // iGPU-only / Metal / CPU → use system RAM instead
    }
    CARD_SEEN.store(true, std::sync::atomic::Ordering::Relaxed);
    let probe_free: u64 = discrete.iter().map(|d| d.free_mib).sum();
    let probe_biggest: u64 = discrete.iter().map(|d| d.free_mib).max().unwrap_or(0);
    // An NVIDIA card: the driver's device-level count is the truth; the
    // probe's figure stays as the fallback when nvidia-smi is missing.
    if discrete.iter().any(|d| d.name.to_lowercase().contains("nvidia")) {
        if let Some(d) = driver_vram().await {
            let free = d.free_mib();
            VRAM_SOURCE_DRIVER.store(true, std::sync::atomic::Ordering::Relaxed);
            if probe_free.abs_diff(free) > 512 {
                log::info!(
                    "[GPU] free VRAM {free} MiB by the driver (used {} of {} MiB); the engine probe said {probe_free} MiB",
                    d.used_mib, d.total_mib
                );
            }
            return Some((d.biggest_free_mib.min(free), free));
        }
    }
    VRAM_SOURCE_DRIVER.store(false, std::sync::atomic::Ordering::Relaxed);
    Some((probe_biggest, probe_free))
}

/// Find the multimodal projector (mmproj) paired with a chat model, if one is
/// downloaded. A projector pairs with a model family+variant (e.g. `gemma-4-E2B`),
/// not a specific quant - so we match by the projector's key (its name before
/// `-mmproj`) being a prefix of the model filename. That's variant-safe: an E2B
/// projector never pairs with an E4B model. Returns the projector path, or None
/// (the model then runs text-only).
pub(crate) fn find_projector_for(
    models_dir: &std::path::Path,
    model_filename: &str,
) -> Option<PathBuf> {
    find_projector_in(&projector_map(models_dir), model_filename)
}

/// Every projector in the folder as (pairing key, path) - one directory
/// scan, so a pass over all models (assess, the vision picker) does not
/// rescan the folder per model (Windows Defender charges every scan).
pub(crate) fn projector_map(models_dir: &std::path::Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(models_dir) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("gguf") {
            continue;
        }
        let Some(name_lc) = path.file_name().and_then(|s| s.to_str()).map(|s| s.to_lowercase()) else { continue };
        if !name_lc.contains("mmproj") {
            continue;
        }
        if let Some(key) = name_lc.split("-mmproj").next() {
            if !key.is_empty() {
                out.push((key.to_string(), path));
            }
        }
    }
    out
}

/// The projector paired with `model_filename` from a prebuilt map (see
/// find_projector_for for the pairing rule).
pub(crate) fn find_projector_in(map: &[(String, PathBuf)], model_filename: &str) -> Option<PathBuf> {
    let model_lc = model_filename.to_lowercase();
    map.iter().find(|(key, _)| model_lc.starts_with(key.as_str())).map(|(_, p)| p.clone())
}

#[allow(dead_code)]
fn find_projector_for_scan(
    models_dir: &std::path::Path,
    model_filename: &str,
) -> Option<PathBuf> {
    let model_lc = model_filename.to_lowercase();
    for entry in std::fs::read_dir(models_dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("gguf") {
            continue;
        }
        let Some(name_lc) = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_lowercase())
        else {
            continue;
        };
        if !name_lc.contains("mmproj") {
            continue;
        }
        // Key = projector name before "-mmproj" (e.g. "gemma-4-e2b"). Must prefix
        // the model filename for a valid pairing.
        if let Some(key) = name_lc.split("-mmproj").next() {
            if !key.is_empty() && model_lc.starts_with(key) {
                return Some(path);
            }
        }
    }
    None
}

/// Whether the chat server currently has a multimodal projector loaded - i.e. it
/// can accept images this run. The frontend checks this before sending an image
/// turn; if false, it reloads the model so the projector gets paired.
#[tauri::command]
pub async fn is_vision_ready(state: State<'_, LLMState>) -> Result<bool, String> {
    Ok(state.first().current_mmproj.lock().await.is_some())
}

/// Find a downloaded chat model that is vision-ready - i.e. it has its mmproj
/// projector downloaded too. Used to transparently route an image turn to a vision
/// model when the AI is in an Auto mode. Returns the model filename, or None.
#[tauri::command]
pub async fn find_vision_model(
    app_handle: AppHandle,
    query: Option<String>,
    query_vec: Option<Vec<f32>>,
) -> Result<Option<VisionPick>, String> {
    let models_dir = get_models_dir(&app_handle)?;
    // Every downloaded model with a paired projector is a candidate (skip any
    // already proven too large this session).
    let mut candidates: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&models_dir)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("gguf") {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.to_lowercase().contains("mmproj") {
            continue; // it's a projector, not a chat model
        }
        // The document reader has a projector too, and is never a chat
        // model: with no other vision model here it was picked as "your
        // vision model" and answered the question itself (2026-12-09).
        if crate::doc_reader::is_reader_file(name) {
            continue;
        }
        if is_model_too_big(name.to_string()) || is_model_rejected(name.to_string()) {
            continue;
        }
        if find_projector_for(&models_dir, name).is_some() {
            candidates.push(name.to_string());
        }
    }
    if candidates.is_empty() {
        return Ok(None);
    }

    // Keep only vision models that actually FIT this machine, so we never
    // pick a stronger medical model that won't load (leaving a smaller one
    // that would). Same discipline as pick_offline: prefer models the fit
    // check grades runnable; fall back to the full set only if none fit
    // (better to try than refuse). A vision model also carries an ~0.8GB
    // projector the weight-only fit grade doesn't see, so GREEN (full-GPU)
    // is preferred over YELLOW (partial offload) to leave that headroom.
    let fits = crate::fit::assess(&app_handle).await;
    // The grade WITH the projector: the text grade no longer counts it.
    let tier = |name: &str| -> u8 {
        fits.iter()
            .find(|f| f.name == name)
            .map(|f| f.vision_fit.unwrap_or(f.fit).tier())
            .unwrap_or(0)
    };
    let runnable: Vec<String> = candidates.iter().filter(|n| tier(n) > 0).cloned().collect();
    let candidates: Vec<String> = if runnable.is_empty() { candidates } else { runnable };

    // Health images (X-rays, skin photos, scans) prefer the medical specialist
    // - the same keep-local medical gate the router uses, on the same shared
    // turn embedding.
    let medical = match query.as_deref() {
        Some(q) if !q.trim().is_empty() => {
            crate::router::is_medical_turn_with_margin(
                &app_handle,
                q,
                query_vec.as_deref(),
                crate::router::VISION_MEDICAL_MARGIN,
            )
            .await
        }
        _ => false,
    };

    // A specialist (MedGemma) is for medical turns. For anything else a
    // generalist wins even when the specialist's image encoder scores
    // higher on the vision axis - that score reflects X-rays and scans,
    // not holiday photos - the same discipline text routing applies to
    // its general picks. The specialist is used only when it is the sole
    // vision model here.
    let candidates: Vec<String> = if medical {
        candidates
    } else {
        let general: Vec<String> = candidates
            .iter()
            .filter(|n| !crate::model_caps::is_specialist(n))
            .cloned()
            .collect();
        if general.is_empty() { candidates } else { general }
    };

    // Rank: medical turns by medical capability, others by vision capability
    // (overall as the tiebreak in both cases).
    let axis = |name: &str| -> (u8, u8, u8) {
        let c = crate::model_caps::caps_for(name);
        let capscore = if medical { c.medical } else { c.vision };
        // tier first: a model that fits always beats one that doesn't; then
        // capability; then overall as the tiebreak.
        (tier(name), capscore, c.overall)
    };
    let best = candidates
        .iter()
        .max_by_key(|n| axis(n))
        .cloned()
        .expect("non-empty");

    // Stickiness: keep the LOADED model unless the best beats it on the
    // ranking axis by the router's switch margin - same reload discipline as
    // text routing (an X-ray justifies swapping to MedGemma; a meme doesn't
    // justify swapping between two equal vision models).
    let current = app_handle
        .state::<LLMState>()
        .first().current_model
        .lock()
        .await
        .clone();
    // Keep the loaded model unless the best beats it on the ranking CAPABILITY
    // (axis.1) by the switch margin AND is at least as runnable (axis.0).
    let pick = match current.filter(|c| candidates.contains(c)) {
        Some(cur)
            if tier(&cur) >= tier(&best)
                && axis(&cur).1 + crate::router::SWITCH_MARGIN > axis(&best).1 =>
        {
            cur
        }
        _ => best,
    };

    let reason = if medical {
        if pick.to_lowercase().contains("medgemma") {
            "a health image - kept on your device, using your medical model"
        } else {
            "a health image - kept on your device"
        }
    } else {
        "an image - using your vision model"
    };
    Ok(Some(VisionPick {
        model: pick,
        reason: reason.to_string(),
    }))
}

/// The vision model chosen for an image turn, with the human reason the
/// routing receipt shows.
#[derive(serde::Serialize)]
pub struct VisionPick {
    pub model: String,
    pub reason: String,
}

/**
 * Start bundled llama-server
 */


fn chat_server_started(seat: usize, pid: u32) {
    SEAT_FLAGS[seat].pid.store(pid, std::sync::atomic::Ordering::Relaxed);
}

/// This engine lost the graphics card and answers nothing any more: stopped,
/// so the next load starts a fresh one.
fn engine_lost_the_card(app: &AppHandle, seat: usize, pid: u32) {
    if !crate::card_lost::note(pid) {
        return;
    }
    log::error!("[LLM] the engine lost the graphics card; it is stopped and the next reply starts a fresh one");
    SEAT_FLAGS[seat].load_failed.store(true, std::sync::atomic::Ordering::SeqCst);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = stop_engine_of(&app.state::<LLMState>(), seat, Some(pid)).await {
            log::warn!("[LLM] the engine that lost the card could not be stopped: {e}");
        }
    });
}

/// Real-app tests: as if the first seat's engine had just said that the card
/// is gone; `first`: for the first time in a long while. Refused in release
/// builds.
#[tauri::command]
pub fn e2e_lose_the_card(app: AppHandle, first: bool) -> Result<(), String> {
    if !cfg!(debug_assertions) {
        return Err("not available in this build".into());
    }
    if first {
        crate::card_lost::forget();
    }
    match SEAT_FLAGS[FIRST].pid.load(std::sync::atomic::Ordering::Relaxed) {
        0 => Err("no engine is running".into()),
        pid => {
            engine_lost_the_card(&app, FIRST, pid);
            Ok(())
        }
    }
}

/// A seat's chat engine with this pid ended (a later one's record is left alone).
fn chat_server_ended(seat: usize, pid: u32) {
    let _ = SEAT_FLAGS[seat].pid.compare_exchange(pid, 0, std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed);
}

/// Is an engine this app started serving in this seat?
pub(crate) fn our_engine_is_up(seat: usize) -> bool {
    SEAT_FLAGS[seat].pid.load(std::sync::atomic::Ordering::Relaxed) != 0
}

/// The first seat's engine: the model in hand.
pub(crate) fn our_chat_server_is_up() -> bool {
    our_engine_is_up(FIRST)
}

/// A seat's engine is gone: it holds no memory. When it was the second
/// seat's, the figure the idle rule compares against (what was free after
/// our latest load) no longer describes the card, and is forgotten.
pub(crate) fn seat_holds_nothing(seat: usize) {
    SEAT_FLAGS[seat].held_vram_mib.store(0, std::sync::atomic::Ordering::SeqCst);
    SEAT_FLAGS[seat].held_ram_mib.store(0, std::sync::atomic::Ordering::SeqCst);
    SEAT_FLAGS[seat].free_after_load_mib.store(0, std::sync::atomic::Ordering::SeqCst);
    if seat == SECOND {
        SEAT_FLAGS[FIRST].free_after_load_mib.store(0, std::sync::atomic::Ordering::SeqCst);
    }
}

/// What the second seat's engine holds, in GB: (on the card, in the
/// computer's own memory). It gives way before anything else the app
/// holds, so a sum made "as if the chat engine were free" counts it too.
pub(crate) fn second_seat_holds_gb() -> (f64, f64) {
    let gb = |v: &std::sync::atomic::AtomicU64| v.load(std::sync::atomic::Ordering::SeqCst) as f64 / 1024.0;
    if !our_engine_is_up(SECOND) {
        return (0.0, 0.0);
    }
    (gb(&SEAT_FLAGS[SECOND].held_vram_mib), gb(&SEAT_FLAGS[SECOND].held_ram_mib))
}

/// The seat that holds `model` now, when one does.
pub(crate) async fn seat_with(state: &LLMState, model: &str) -> Option<usize> {
    for seat in [FIRST, SECOND] {
        if state.seat(seat).current_model.lock().await.as_deref() == Some(model) {
            return Some(seat);
        }
    }
    None
}

/// The same record for the two helper servers (the memory model and the
/// helper model): the pid of the one this app started and has not seen end.
/// Nothing is sent to a helper's port, not a health check either, while the
/// app has no server of its own there.
static OUR_EMBED_SERVER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static OUR_UTIL_SERVER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn helper_started(record: &std::sync::atomic::AtomicU32, pid: u32) {
    record.store(pid, std::sync::atomic::Ordering::Relaxed);
}

/// The helper with this pid ended (a later one's record is left alone).
fn helper_ended(record: &std::sync::atomic::AtomicU32, pid: u32) {
    let _ = record.compare_exchange(pid, 0, std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed);
}

fn helper_is_ours(record: &std::sync::atomic::AtomicU32) -> bool {
    record.load(std::sync::atomic::Ordering::Relaxed) != 0
}


#[derive(serde::Serialize)]
pub struct EnsureContextResult {
    pub ctx: u32,
    pub grew: bool,
    pub model: Option<String>,
}

/// Make sure the running local model's context can hold a turn of
/// `min_tokens` (plus reply room). No-op when it already does or when no
/// local model is running; otherwise, if this machine can afford the rung
/// that holds it, reload the same model there and report `grew`. When
/// nothing affordable holds it, the error is a JSON `context_exceeded`
/// with the numbers, for a plain-words banner.
#[tauri::command]
pub async fn ensure_context(
    app_handle: AppHandle,
    state: State<'_, LLMState>,
    min_tokens: u32,
    // The model the turn is for, when the caller knows it. One kept ready
    // beside the model in hand has the room it was given there: a turn it
    // holds needs nothing, and a longer one moves it to the first seat.
    model: Option<String>,
) -> Result<EnsureContextResult, String> {
    const REPLY_ROOM: u64 = 1024;
    if let Some(m) = model.as_deref().filter(|m| m.ends_with(".gguf")) {
        if seat_with(&state, m).await == Some(SECOND) {
            let need = (min_tokens as u64).saturating_add(REPLY_ROOM);
            let have = SEAT_FLAGS[SECOND].ctx_size.load(std::sync::atomic::Ordering::Relaxed);
            if have as u64 >= need {
                return Ok(EnsureContextResult { ctx: have, grew: false, model: Some(m.to_string()) });
            }
            take_the_first_seat(&app_handle, m, need).await?;
        }
    }
    let unchanged = |model: Option<String>| EnsureContextResult {
        ctx: current_ctx_size(),
        grew: false,
        model,
    };
    let Some(filename) = state.first().current_model.lock().await.clone() else {
        return Ok(unchanged(None));
    };
    if !filename.ends_with(".gguf") {
        return Ok(unchanged(Some(filename)));
    }
    let need = (min_tokens as u64).saturating_add(REPLY_ROOM);
    let have = current_ctx_size() as u64;
    if have >= need {
        return Ok(unchanged(Some(filename)));
    }
    if crate::tuning::get(&app_handle, &filename).context.is_some() {
        // The person pinned this model's context - reading room never
        // overrides a pin. The caller's shortfall handling says so.
        log::debug!("[LLM] reading room: '{}' context is pinned by its fine-tune setting - not growing", filename);
        return Ok(unchanged(Some(filename)));
    }
    let (meta, size, total_ram_gb, free_vram_gb) = fit_inputs(&app_handle, &filename, have).await?;
    match crate::fit::ctx_for_need(&meta, size, total_ram_gb, free_vram_gb, need) {
        Some(target) => {
            log::info!(
                "[LLM] reading room: turn needs ~{need} tokens, running at {have} - reloading '{}' at {target}",
                filename
            );
            SEAT_FLAGS[FIRST].min_ctx_next_load.store(target as u32, std::sync::atomic::Ordering::SeqCst);
            let with_vision = state.first().current_mmproj.lock().await.is_some();
            if let Err(e) = load_model(app_handle, state, filename.clone(), with_vision, "context-grow".into()).await {
                SEAT_FLAGS[FIRST].min_ctx_next_load.store(0, std::sync::atomic::Ordering::SeqCst);
                return Err(e);
            }
            Ok(EnsureContextResult { ctx: current_ctx_size(), grew: true, model: Some(filename) })
        }
        None => {
            // Said in the log too: a diagnostics file from someone who saw
            // the banner should explain it.
            let ceiling = crate::fit::max_ctx(&meta, size, total_ram_gb, free_vram_gb).unwrap_or(have);
            log::warn!(
                "[LLM] reading room: nothing here holds ~{need} tokens for '{}' (running at {have}, ceiling {ceiling}) - offering elsewhere",
                filename
            );
            Err(serde_json::json!({
                "code": "context_exceeded",
                "need": need,
                "have": have,
                "ceiling": ceiling,
                "model": filename,
                "model_max": meta.context_length,
            })
            .to_string())
        }
    }
}

/// (GGUF meta, file size, total RAM GB, free VRAM GB) for the reading-room
/// fit of `filename`. Free VRAM right now excludes what the running model
/// holds; a reload frees it, so that footprint (at context `have`) is
/// handed back before judging.
/// The window `filename` serves at if the loader took it now: the running
/// window when it is the loaded model, else the loader's own sizing (a
/// fine-tune pin, else `choose_ctx` on the same free-VRAM figure the
/// loader reads). Returns (window, loaded now). The agent bridge
/// advertises this so a session's window is the SERVING model's, not the
/// one that happened to be loaded when the session opened (field 09-10:
/// a session told 128K by the chat model; the agent pick loaded at 16K).
pub(crate) async fn window_if_loaded(app: &AppHandle, filename: &str) -> Option<(u64, bool)> {
    let state = app.state::<LLMState>();
    let loaded = state.first().current_model.lock().await.clone();
    if loaded.as_deref() == Some(filename) && *state.first().is_server_running.lock().await {
        return Some((current_ctx_size() as u64, true));
    }
    let dir = get_models_dir(app).ok()?;
    let path = dir.join(filename);
    let meta = crate::gguf::read_meta(&path).ok()?;
    let size = crate::fit::model_bytes_on_disk(&path, &meta);
    // Sized AS IF the chat slot were free: loading this model evicts the
    // one on the card now. Read against the free figure with the incumbent
    // still in place, a 4B model that loads at 16k came out as 4k (09-23),
    // and the session was told a window a quarter of what served it.
    let f = crate::fit::figures_slot_free(app, &dir).await;
    Some((crate::fit::pinned_or_chosen_ctx(app, filename, &meta, size, f.total_ram_gb, f.free_vram_gb), false))
}

/// Before a load that will serve an agent session: ask the loader for at
/// least the window the session was told, when this reading says the
/// machine holds it for `filename`. Says in the log either way.
/// The window a load of `filename` asked to hold `want` would get by this
/// reading (the slot judged free) - what a session is told before the
/// pre-load that will serve it. None: the machine cannot hold `want`.
pub(crate) async fn rung_for_window(app: &AppHandle, filename: &str, want: u64) -> Option<u64> {
    let dir = get_models_dir(app).ok()?;
    let path = dir.join(filename);
    let meta = crate::gguf::read_meta(&path).ok()?;
    let size = crate::fit::model_bytes_on_disk(&path, &meta);
    let f = crate::fit::figures_slot_free(app, &dir).await;
    crate::fit::ctx_for_need(&meta, size, f.total_ram_gb, f.free_vram_gb, want)
}

pub(crate) async fn hold_window_for_next_load(app: &AppHandle, filename: &str, want: u64) -> Option<u64> {
    let dir = get_models_dir(app).ok()?;
    let path = dir.join(filename);
    let meta = crate::gguf::read_meta(&path).ok()?;
    let size = crate::fit::model_bytes_on_disk(&path, &meta);
    // The load this prepares evicts the model on the card: judge the room
    // as if the slot were free.
    let f = crate::fit::figures_slot_free(app, &dir).await;
    let (total_ram_gb, free_vram_gb) = (f.total_ram_gb, f.free_vram_gb);
    match crate::fit::ctx_for_need(&meta, size, total_ram_gb, free_vram_gb, want) {
        Some(rung) => {
            SEAT_FLAGS[FIRST].min_ctx_next_load.store(rung as u32, std::sync::atomic::Ordering::SeqCst);
            log::info!("[agent] '{filename}' loads with at least the session's {want}-token window (rung {rung})");
            Some(rung)
        }
        None => {
            log::warn!(
                "[agent] '{filename}' cannot hold the session's {want}-token window by this reading (free VRAM {free_vram_gb:?} GB) - the loader sizes it itself"
            );
            None
        }
    }
}

async fn fit_inputs(
    app_handle: &AppHandle,
    filename: &str,
    have: u64,
) -> Result<(crate::gguf::GgufMeta, u64, f64, Option<f64>), String> {
    let path = get_models_dir(app_handle)?.join(filename);
    let meta = crate::gguf::read_meta(&path).map_err(|e| e.to_string())?;
    let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
    let sys = sysinfo::System::new_with_specifics(
        sysinfo::RefreshKind::nothing().with_memory(sysinfo::MemoryRefreshKind::everything()),
    );
    let total_ram_gb = sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let reclaim = crate::fit::model_need(&meta, size, have).2;
    let free_vram_gb = available_vram_mib(app_handle)
        .await
        .map(|mib| mib as f64 / 1024.0 + reclaim);
    Ok((meta, size, total_ram_gb, free_vram_gb))
}

#[derive(serde::Serialize)]
pub struct ContextRoom {
    pub current: u32,
    pub ceiling: u64,
    pub model: Option<String>,
}

/// The running local model's context and the largest one this machine
/// affords for it (the reading room's ceiling) - what the attachment meter
/// grades against. No local model: ceiling = current.
#[tauri::command]
pub async fn context_room(
    app_handle: AppHandle,
    state: State<'_, LLMState>,
) -> Result<ContextRoom, String> {
    let current = current_ctx_size();
    let Some(filename) = state.first().current_model.lock().await.clone() else {
        return Ok(ContextRoom { current, ceiling: current as u64, model: None });
    };
    if !filename.ends_with(".gguf") {
        return Ok(ContextRoom { current, ceiling: current as u64, model: Some(filename) });
    }
    let ceiling = match fit_inputs(&app_handle, &filename, current as u64).await {
        Ok((meta, size, ram, vram)) => crate::fit::max_ctx(&meta, size, ram, vram)
            .unwrap_or(current as u64)
            .max(current as u64),
        Err(_) => current as u64,
    };
    Ok(ContextRoom { current, ceiling, model: Some(filename) })
}

/// Token count of `text` by the running local model's own tokenizer
/// (llama-server /tokenize - milliseconds even for a book). Falls back to a
/// dense-text ratio (3 characters a token) when no local server answers:
/// prose runs ~4, logs and tables ~2, so the guess leans safe.
#[tauri::command]
pub async fn count_tokens(text: String) -> Result<u64, String> {
    Ok(count_tokens_text(&text).await)
}

pub async fn count_tokens_text(text: &str) -> u64 {
    if text.is_empty() {
        return 0;
    }
    let fallback = (text.len() as f64 / 3.0).ceil() as u64;
    if SEAT_FLAGS[FIRST].ctx_size.load(std::sync::atomic::Ordering::Relaxed) == 0 || !our_chat_server_is_up() {
        return fallback;
    }
    let client = local_http();
    let res = client
        .post(format!("http://localhost:{}/tokenize", chat_port())).bearer_auth(local_api_key())
        .timeout(std::time::Duration::from_secs(8))
        .json(&serde_json::json!({ "content": text, "add_special": false, "with_pieces": false }))
        .send()
        .await;
    match res {
        Ok(r) if r.status().is_success() => match r.json::<serde_json::Value>().await {
            Ok(v) => v
                .get("tokens")
                .and_then(|t| t.as_array())
                .map(|a| a.len() as u64)
                .unwrap_or(fallback),
            Err(_) => fallback,
        },
        _ => fallback,
    }
}

/// Two user contents (plain strings or OpenAI content-part arrays) as one:
/// strings join with a blank line; anything with parts becomes one array
/// so images survive.
pub(crate) fn merge_user_content(a: serde_json::Value, b: serde_json::Value) -> serde_json::Value {
    match (a, b) {
        (serde_json::Value::String(x), serde_json::Value::String(y)) => {
            serde_json::Value::String(if x.trim().is_empty() { y } else if y.trim().is_empty() { x } else { format!("{}\n\n{}", x, y) })
        }
        (a, b) => {
            let to_parts = |v: serde_json::Value| -> Vec<serde_json::Value> {
                match v {
                    serde_json::Value::Array(parts) => parts,
                    serde_json::Value::String(s) => vec![serde_json::json!({ "type": "text", "text": s })],
                    other => vec![serde_json::json!({ "type": "text", "text": other.to_string() })],
                }
            };
            let mut parts = to_parts(a);
            parts.extend(to_parts(b));
            serde_json::Value::Array(parts)
        }
    }
}

/// Memory the OS would hand to a new allocation right now. On macOS the
/// library's figure is strict free pages, which sit near zero on any settled
/// Mac (inactive and purgeable pages are the real headroom) - a tester's
/// 8 GB Air was refused a 2 GB model for ninety minutes at "64% free". Read
/// `vm_stat` there: free + inactive + speculative + purgeable pages.
pub fn available_memory_bytes() -> u64 {
    #[cfg(target_os = "macos")]
    {
        if let Some((avail, _wired)) = macos_vm_stat() {
            return avail;
        }
    }
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    sys.available_memory()
}

/// The memory a model may be graded and gated against. Everywhere but
/// macOS that is what the OS would hand out now. On Apple unified memory
/// "available now" is the wrong ceiling: weights are memory-mapped and the
/// kernel evicts cache and compresses other apps to page them in - an 8 GB
/// Air reporting 2.0 GB available loaded five 2-4 GB models and ran them
/// at 22-40 tok/s (matrix, 2026-09-02) while the app graded every one red
/// and refused a load. The honest figure there is what is NOT wired down,
/// within Apple's own working-set budget (~65% of RAM at 8 GB, 75% above).
pub fn grading_memory_bytes() -> u64 {
    #[cfg(target_os = "macos")]
    {
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        let total = sys.total_memory();
        if total > 0 {
            let budget = if (total as f64) <= 8.5 * 1024f64.powi(3) { 0.65 } else { 0.75 };
            let cap = (total as f64 * budget) as u64;
            let unwired = macos_vm_stat()
                .map(|(_, wired)| total.saturating_sub(wired))
                .unwrap_or(cap);
            return unwired.min(cap);
        }
    }
    available_memory_bytes()
}

#[cfg(target_os = "macos")]
fn macos_vm_stat() -> Option<(u64, u64)> {
    let out = std::process::Command::new("vm_stat").output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_vm_stat(&String::from_utf8_lossy(&out.stdout))
}

/// `vm_stat` text -> available bytes (free + inactive + speculative +
/// purgeable pages, times the page size it states). None if unparseable.
#[allow(dead_code)]
/// `vm_stat` text -> (available bytes, wired bytes). Available = free +
/// inactive + speculative + purgeable pages; wired = "Pages wired down".
fn parse_vm_stat(text: &str) -> Option<(u64, u64)> {
    let mut page: u64 = 4096;
    let mut pages: u64 = 0;
    let mut wired: u64 = 0;
    let mut seen = 0;
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Mach Virtual Memory Statistics: (page size of ") {
            if let Some(n) = rest.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()) {
                page = n;
            }
            continue;
        }
        for key in ["Pages free:", "Pages inactive:", "Pages speculative:", "Pages purgeable:"] {
            if let Some(v) = l.strip_prefix(key) {
                if let Ok(n) = v.trim().trim_end_matches('.').parse::<u64>() {
                    pages += n;
                    seen += 1;
                }
            }
        }
        if let Some(v) = l.strip_prefix("Pages wired down:") {
            if let Ok(n) = v.trim().trim_end_matches('.').parse::<u64>() {
                wired = n;
            }
        }
    }
    (seen > 0).then(|| (pages * page, wired * page))
}

/// Bytes of the regular files directly inside `dir` (an MLX artifact).
fn dir_bytes(dir: &std::path::Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}


/// Our app idle this long before the chat model may unload.
const IDLE_UNLOAD_SECS: i64 = 15 * 60;
/// Another program has taken at least this much of the card since our load.
const OTHERS_TOOK_CARD_MIB: u64 = 512;

/// Has another program taken the card's memory since our model loaded?
/// `free_after_load` is the free figure right after our load, `helpers_mib`
/// what our own helpers have put on the card since, `free_now` the figure
/// now. The desktop's own share is in both figures, so it never counts.
fn others_took_card(free_after_load: u64, helpers_mib: u64, free_now: u64) -> bool {
    free_after_load > 0 && free_after_load.saturating_sub(helpers_mib).saturating_sub(free_now) >= OTHERS_TOOK_CARD_MIB
}

/// What our own helpers hold on the card right now, in GB.
async fn helpers_on_card_gb(app: &AppHandle, st: &LLMState) -> f64 {
    let mut helpers = 0f64;
    if *st.embed_place.lock().await == HelperPlace::Card {
        let f = st.embed_model.lock().await.clone().unwrap_or_else(|| crate::corpus::EMBEDDING_MODEL_FILE.to_string());
        helpers += helper_need_gb(app, &f, EMBED_CTX).unwrap_or(0.0);
    }
    if *st.util_place.lock().await == HelperPlace::Card {
        let f = st.util_model.lock().await.clone().unwrap_or_else(|| UTILITY_MODEL_FILE.to_string());
        helpers += helper_need_gb(app, &f, UTIL_CTX).unwrap_or(0.0);
    }
    helpers
}

/// Give the graphics card and the memory back: after 15 minutes with our app idle, when another program
/// is using the card or memory is short, the chat model unloads. The next
/// reply loads it again ("Loading ..." on its bubble). Never during a reply,
/// a load, a turn of the person's, or a measurement run; and never on a
/// figure from before the model now loaded.
pub fn start_idle_unload(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            let idle = crate::machine::own_idle_secs();
            if idle < IDLE_UNLOAD_SECS {
                continue;
            }
            // A measurement run loads and uses models with nobody at the
            // keyboard: that is use, not idleness.
            if crate::matrix::matrix_running() {
                continue;
            }
            let st = app.state::<LLMState>();
            if !*st.first().is_server_running.lock().await || st.first().loading_model.lock().await.is_some() {
                continue;
            }
            if FOREGROUND_TURNS.load(std::sync::atomic::Ordering::SeqCst) > 0 || st.live_streams.count() > 0 {
                continue;
            }
            let short = crate::machine::reading().is_some_and(|r| r.memory_short);
            let card = {
                let base = SEAT_FLAGS[FIRST].free_after_load_mib.load(std::sync::atomic::Ordering::SeqCst);
                if base == 0 {
                    false
                } else {
                    invalidate_vram_cache().await;
                    match available_vram_mib(&app).await {
                        Some(free_now) => {
                            let helpers = helpers_on_card_gb(&app, &st).await;
                            others_took_card(base, (helpers * 1024.0) as u64, free_now as u64)
                        }
                        None => false,
                    }
                }
            };
            if !(short || card) {
                continue;
            }
            let why = if short { "memory is short" } else { "another program is using the graphics card" };
            log::info!("[LLM] the chat model unloads after {} min with the app idle: {why}; the next reply loads it again", idle / 60);
            let was = st.first().current_model.lock().await.clone();
            stop_chat_server_for_maintenance(&st).await;
            if let Some(model) = was {
                use tauri::Emitter as _;
                let _ = app.emit("model-load", serde_json::json!({ "state": "unloaded", "model": model, "reason": why }));
            }
            SEAT_FLAGS[FIRST].free_after_load_mib.store(0, std::sync::atomic::Ordering::SeqCst);
        }
    });
}

#[cfg(test)]
mod idle_unload_tests {
    use super::others_took_card;

    #[test]
    fn our_own_model_filling_the_card_is_not_another_program() {
        // A 4 GB card our 4B model left at 180 MiB free, nothing else since.
        assert!(!others_took_card(180, 0, 170));
        // Our helpers moved onto the card after the load: still ours.
        assert!(!others_took_card(2000, 900, 1080));
    }

    #[test]
    fn another_program_taking_half_a_gig_is() {
        assert!(others_took_card(2000, 0, 1400));
        assert!(others_took_card(2000, 900, 500));
    }

    #[test]
    fn an_unmeasured_load_never_unloads_for_the_card() {
        assert!(!others_took_card(0, 0, 0));
    }
}

/// Stop the running chat server for maintenance (a storage move, a tune
/// run): the loaded model holds VRAM and its file open. The next turn
/// reloads whatever the router asks for.
/// Returns whether a server was running (and so held the card until now).
pub(crate) async fn stop_chat_server_for_maintenance(state: &LLMState) -> bool {
    helpers_off_card(state).await;
    // Both seats: the whole card and the files are given back.
    let mut was_running = false;
    for seat in [SECOND, FIRST] {
        let mut server_process = state.seat(seat).server_process.lock().await;
        was_running |= server_process.is_some();
        if let Some(child) = server_process.take() {
            let _ = child.kill();
        }
        *state.seat(seat).is_server_running.lock().await = false;
        *state.seat(seat).current_model.lock().await = None;
        *state.seat(seat).current_mmproj.lock().await = None;
        seat_holds_nothing(seat);
    }
    invalidate_vram_cache().await;
    was_running
}

/// Reload the running model so an engine change applies now. `only_model`
/// limits it to that GGUF (an artifact arrived/left for one model);
/// `only_if_backend` limits it to a currently spawned backend ("mlx" when
/// the MLX engine was removed). No model loaded: nothing to do - the next
/// load picks the new engine anyway.
pub async fn reload_for_engine_change(
    app: AppHandle,
    state: State<'_, LLMState>,
    only_model: Option<&str>,
    only_if_backend: Option<&str>,
) -> Result<(), String> {
    let current = state.first().current_model.lock().await.clone();
    let Some(cur) = current else { return Ok(()) };
    if let Some(m) = only_model {
        if m != cur {
            return Ok(());
        }
    }
    if let Some(b) = only_if_backend {
        if state.first().spawned_backend.lock().await.as_deref() != Some(b) {
            return Ok(());
        }
    }
    let with_vision = state.first().current_mmproj.lock().await.is_some();
    // A reply being written is on the engine about to be replaced: the
    // reload would restart the server under it and cut the reply off. A
    // load of another model waits for such a turn (load_model_inner); this
    // one reloads the same model, so it waits here, for as long.
    let waited = std::time::Instant::now();
    let mut said = false;
    while FOREGROUND_TURNS.load(std::sync::atomic::Ordering::SeqCst) > 0 && waited.elapsed() < FOREGROUND_SWAP_WAIT {
        if !said {
            log::info!("[LLM] engine change - the reload of '{}' waits for the reply being written", cur);
            said = true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    if said {
        log::info!(
            "[LLM] engine change - going ahead after {} ms ({} turn(s) left)",
            waited.elapsed().as_millis(),
            FOREGROUND_TURNS.load(std::sync::atomic::Ordering::SeqCst)
        );
    }
    log::info!("[LLM] engine change - reloading '{}' now so it applies", cur);
    SEAT_FLAGS[FIRST].force_reload_next.store(true, std::sync::atomic::Ordering::SeqCst);
    load_model(app, state, cur, with_vision, "engine-switch".into()).await
}

pub fn current_ctx_size() -> u32 {
    let v = SEAT_FLAGS[FIRST].ctx_size.load(std::sync::atomic::Ordering::Relaxed);
    if v == 0 { 8192 } else { v }
}





/// The program loader's own words when it will not run a binary on this OS:
/// macOS dyld ("Symbol not found", "built for macOS 15.0 which is newer than
/// running OS", "Library not loaded") and the Linux loader ("version
/// `GLIBC_2.38' not found").
pub(crate) fn looks_like_loader_refusal(text: &str) -> bool {
    let l = text.to_ascii_lowercase();
    (l.contains("dyld")
        && (l.contains("symbol not found")
            || l.contains("newer than running os")
            || l.contains("library not loaded")))
        || (l.contains("glibc") && l.contains("not found"))
        || (l.contains("glibcxx") && l.contains("not found"))
}

/// One bounded `--version` run of the engine the next load would use, kept
/// for the session: whether the OS will run it at all. Lets the app say so
/// before a model is downloaded, instead of after a failed load.
static ENGINE_START_CHECK: tokio::sync::OnceCell<bool> = tokio::sync::OnceCell::const_new();

/// True when the OS loader refuses the engine binary on this machine.
pub(crate) async fn engine_refused_by_os(app_handle: &AppHandle) -> bool {
    *ENGINE_START_CHECK
        .get_or_init(|| async {
            let dir = get_models_dir(app_handle).unwrap_or_else(|_| std::env::temp_dir());
            let Ok(cmd) = chat_server_command(app_handle, &dir) else { return false };
            let out = match tokio::time::timeout(
                std::time::Duration::from_secs(15),
                cmd.args(["--version"]).output(),
            )
            .await
            {
                Ok(Ok(o)) => o,
                _ => return false, // no answer is not a refusal - stay quiet
            };
            if out.status.success() {
                return false;
            }
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            let refused = looks_like_loader_refusal(&text);
            if refused {
                log::error!(
                    "[LLM] the operating system will not run the engine binary - no offline model can load: {}",
                    text.lines().find(|l| looks_like_loader_refusal(l)).unwrap_or("").trim()
                );
            }
            refused
        })
        .await
}

/// The oldest macOS the bundled APPLE SILICON engine is supported on. On
/// Macs the engine uses Apple's Accelerate through its newer interface
/// (`cblas_sgemm$NEWLAPACK$ILP64`), which exists only from macOS 13.3. The
/// binary still loads on older releases (the symbol is weak) and then jumps
/// to address zero on the first processor-side batch of 32+ tokens. The
/// Intel engine is built without Accelerate and has no such floor.
const APPLE_SILICON_MIN_MACOS: (u32, u32) = (13, 3);

/// Whether a macOS version string ("13.2.1") is below a (major, minor)
/// floor. Unreadable = not below: only a positive reading says anything.
fn macos_below(version: Option<&str>, floor: (u32, u32)) -> bool {
    let Some(v) = version else { return false };
    let mut parts = v.split('.').map(|p| p.trim().parse::<u32>());
    let (Some(Ok(major)), minor) = (parts.next(), parts.next()) else { return false };
    let minor = minor.and_then(|m| m.ok()).unwrap_or(0);
    (major, minor) < floor
}

/// What the UI is told about running offline models on this machine.
#[derive(serde::Serialize)]
pub struct EngineStartCheck {
    /// false = no offline model can load at all (the OS refuses the binary).
    pub ok: bool,
    /// "loader" when the OS refuses the binary; "macos-too-old" when the
    /// engine runs but this macOS is below what it is supported on and it
    /// can stop without warning.
    pub reason: Option<&'static str>,
    /// The macOS release that fixes it, for the message ("13.3").
    pub needs_macos: Option<String>,
    /// What this machine runs, for the message.
    pub os_version: Option<String>,
}

/// For the UI: whether offline models can start at all on this machine, and
/// whether this operating system is one the engine is supported on.
#[tauri::command]
pub async fn engine_start_check(app: AppHandle) -> Result<EngineStartCheck, String> {
    let os_version = sysinfo::System::os_version();
    if engine_refused_by_os(&app).await {
        return Ok(EngineStartCheck { ok: false, reason: Some("loader"), needs_macos: None, os_version });
    }
    if cfg!(all(target_os = "macos", target_arch = "aarch64"))
        && macos_below(os_version.as_deref(), APPLE_SILICON_MIN_MACOS)
    {
        log::warn!(
            "[LLM] this macOS ({}) is older than the engine is supported on ({}.{}) - offline models can stop without warning",
            os_version.as_deref().unwrap_or("?"), APPLE_SILICON_MIN_MACOS.0, APPLE_SILICON_MIN_MACOS.1
        );
        return Ok(EngineStartCheck {
            ok: true,
            reason: Some("macos-too-old"),
            needs_macos: Some(format!("{}.{}", APPLE_SILICON_MIN_MACOS.0, APPLE_SILICON_MIN_MACOS.1)),
            os_version,
        });
    }
    Ok(EngineStartCheck { ok: true, reason: None, needs_macos: None, os_version })
}

/// Engine "this file's layout is wrong" markers. Excludes the device
/// verdicts ("Unsupported device"), which classify separately.
fn looks_like_model_rejected(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.contains("check_tensor_dims")
        || l.contains("unknown model architecture")
        || l.contains("wrong number of tensors")
        || l.contains("missing tensor")
        || (l.contains("error loading model:") && !l.contains("unsupported device"))
}

/// File-open failure markers in llama.cpp output.
fn looks_like_open_failure(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.contains("failed to open gguf file")
        || l.contains("gguf_init_from_file: failed")
        || l.contains("no such file or directory")
}

/// Memory-exhaustion markers in llama.cpp / ggml / driver output.
/// The engine's own "this GPU cannot run models, period" verdicts - as seen
/// in the field: a CUDA build with no code for the GPU's generation
/// (GTX 960M vs our arch floor), and a Vulkan driver that doesn't expose
/// 16-bit storage (Windows' Dozen fallback layer on a machine without the
/// full NVIDIA driver). Deterministic, unlike OOM - retrying reproduces it.
/// Returns the reason tag the UI keys its advice on, or None.
fn looks_like_device_unsupported(line: &str) -> Option<&'static str> {
    let l = line.to_ascii_lowercase();
    if l.contains("no kernel image is available") {
        return Some("cuda-arch");
    }
    if l.contains("does not support 16-bit storage") {
        return Some("vulkan-driver");
    }
    // llama.cpp's summary line for a device rejected at load ("error loading
    // model: Unsupported device") - keep it specific enough not to match
    // unrelated words like "unsupported model".
    if l.contains("unsupported device") {
        return Some("vulkan-driver");
    }
    None
}

fn looks_like_oom(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.contains("out of memory")
        || l.contains("erroroutofdevicememory")
        || l.contains("erroroutofhostmemory")
        || l.contains("failed to allocate")
        || l.contains("cannot allocate")
        || l.contains("insufficient memory")
        || l.contains("not enough memory")
        || has_word_oom(&l)
}

/// "oom" as a word of its own (CUDA OOM, oom-killed, OOM error) - never a
/// fragment of "room", "bloom" or "zoom".
fn has_word_oom(lower: &str) -> bool {
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == "oom")
}

async fn chat_server_health_ok(seat: usize) -> bool {
    if !our_engine_is_up(seat) {
        return false;
    }
    let client = local_http();
    matches!(
        client.get(format!("http://127.0.0.1:{}/health", seat_port(seat))).bearer_auth(local_api_key()).send().await,
        Ok(r) if r.status().is_success()
    )
}

/// One measured MoE-offload load: what the estimate said would sit on the
/// card for the chosen split, and what the card actually lost. Kept per
/// model in app data; the next pick hands the difference back to the
/// budget (fit::moe_budget_correction_gb). Per machine by construction.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct LoadCalibration {
    /// The context the measured load ran at (0 = a record from before this
    /// field existed - taken as any context).
    #[serde(default)]
    pub ctx: u64,
    #[serde(default)]
    pub kv_q8: bool,
    /// Expert layers on the CPU for a split MoE load; None = dense, or every
    /// expert on the card.
    #[serde(default)]
    pub moe_cpu_layers: Option<usize>,
    pub predicted_gb: f64,
    pub actual_gb: f64,
    pub at: i64,
}

impl LoadCalibration {
    /// A record taken at the same shape of load as `ctx`/`kv_q8` describes.
    pub fn matches(&self, ctx: u64, kv_q8: bool) -> bool {
        (self.ctx == 0 || self.ctx == ctx) && self.kv_q8 == kv_q8
    }
}

/// What the last healthy load of each model actually took on the card,
/// per machine (`load-calibration.json` in app data). Written after every
/// ready by the measurement in `start_llama_server`; read by the grader's
/// incumbent credit and by the MoE split correction.
fn load_calibration_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("load-calibration.json"))
}

pub(crate) fn load_calibration_read(app: &AppHandle, model: &str) -> Option<LoadCalibration> {
    let p = load_calibration_path(app)?;
    let s = std::fs::read_to_string(p).ok()?;
    let m: std::collections::HashMap<String, LoadCalibration> = serde_json::from_str(&s).ok()?;
    m.get(model).cloned()
}

fn load_calibration_write(app: &AppHandle, model: &str, c: LoadCalibration) {
    let Some(p) = load_calibration_path(app) else { return };
    let mut m: std::collections::HashMap<String, LoadCalibration> = std::fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    m.insert(model.to_string(), c);
    if let Ok(s) = serde_json::to_string_pretty(&m) {
        let _ = std::fs::write(p, s);
    }
}

/// Models whose load ran out of graphics memory this session with expert
/// layers already in main memory: the next load keeps the passes over those
/// layers on the processor too (the working buffer on the card is what ran
/// out, not the weights). Session-scoped like the too-big set.
fn expert_passes_on_processor_set() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static S: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    S.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// Are expert layers going to main memory in these engine arguments?
pub(crate) fn args_split_experts(args: &[String]) -> bool {
    args.iter().any(|a| a == "--cpu-moe" || a == "--n-cpu-moe")
}

/// The flag that keeps passes over main-memory expert layers on the
/// processor, added once, and only to a load that splits the experts.
/// `always` = the model's family needs it; otherwise the caller decides.
pub(crate) fn keep_expert_passes_on_processor(args: &mut Vec<String>) -> bool {
    if !args_split_experts(args) || args.iter().any(|a| a == "--no-op-offload") {
        return false;
    }
    args.push("--no-op-offload".to_string());
    true
}

/// For engine starts outside the chat path (the tune bench, the report's
/// legs): the same family rule the chat load applies, read from the header
/// of the file named after `--model`.
pub(crate) fn expert_split_guard(models_dir: &std::path::Path, args: &mut Vec<String>) {
    if !args_split_experts(args) {
        return;
    }
    let Some(name) = args.iter().position(|a| a == "--model").and_then(|i| args.get(i + 1)).cloned() else { return };
    if crate::gguf::read_meta(&models_dir.join(&name)).is_ok_and(|m| m.keeps_expert_passes_on_processor()) {
        keep_expert_passes_on_processor(args);
    }
}

/// Models whose split ran out of graphics memory this session: the next
/// load pins every expert layer to the CPU instead of guessing again.
/// Session-scoped like the too-big set - the user may free VRAM.
fn moe_force_all_cpu_set() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static S: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    S.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

fn chrono_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Models that OOM'd the GPU this session. Once a model proves it won't fit, we
/// reject re-loading it instantly instead of burning ~30s for the same result.
/// Session-scoped on purpose: clears on restart, so freeing VRAM gives it another go.
fn too_big_set() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static S: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    S.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// A changed fine-tune for a model clears its "too big this session" memo:
/// the old setting was likely the cause, and the new one deserves a try.
pub(crate) fn forgive_too_big(filename: &str) {
    if let Ok(mut set) = too_big_set().lock() {
        if set.remove(filename) {
            log::info!("[LLM] '{filename}' allowed to try loading again - its fine-tune changed");
        }
    }
}

/// True if `filename` already OOM'd the GPU this session (see `too_big_set`).
#[tauri::command]
pub fn is_model_too_big(filename: String) -> bool {
    too_big_set()
        .lock()
        .map(|s| s.contains(&filename))
        .unwrap_or(false)
}

/// Models the engine REJECTED this session: a file layout it cannot read (a
/// conversion newer than the engine, or a bad conversion). Kept apart from
/// `too_big_set` on purpose - the advice is "delete and download again /
/// newer engine", never "pick a smaller model", and the fit grade for the
/// file stays honest (it would fit; it just cannot be read).
fn rejected_set() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static S: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    S.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// True if the engine rejected `filename` this session (see `rejected_set`).
#[tauri::command]
pub fn is_model_rejected(filename: String) -> bool {
    rejected_set()
        .lock()
        .map(|s| s.contains(&filename))
        .unwrap_or(false)
}

/// Set by agent/project code paths before a load: the next chat-server
/// start must be llama.cpp even when an MLX artifact exists (v1 rule:
/// MLX serves chat turns only). Loads are single-slot serialized, so a
/// one-shot flag is race-safe in practice.
/// The server's own progress line while it takes a prompt in:
/// `... prompt processing, n_tokens =   8192, progress = 0.60, ...`.
pub(crate) fn prompt_progress(line: &str) -> Option<(u64, f64)> {
    let i = line.find("prompt processing, n_tokens =")?;
    let rest = &line[i + "prompt processing, n_tokens =".len()..];
    let tokens: u64 = rest.trim_start().split(',').next()?.trim().parse().ok()?;
    let j = rest.find("progress =")?;
    let progress: f64 = rest[j + "progress =".len()..].trim_start().split(',').next()?.trim().parse().ok()?;
    Some((tokens, progress.clamp(0.0, 1.0)))
}


/// Spawn SwiftLM serving `mlx_dir` on the chat port. Same single slot,
/// same health probe, same client - a different engine underneath.
async fn start_mlx_server(
    seat: usize,
    app_handle: &AppHandle,
    state: &State<'_, LLMState>,
    is_running: &mut tokio::sync::MutexGuard<'_, bool>,
    model_name: &str,
    mlx_dir: &std::path::Path,
) -> Result<(), String> {
    let bin = crate::mlx_engine::swiftlm_binary(app_handle)
        .ok_or("MLX engine binary missing")?;
    let models_dir = get_models_dir(app_handle)?;
    // Conservative fixed context for the preview - the context-fit gate
    // stays honest without trusting an unprobed server default. Reading
    // the real window from the serving model is a spike follow-up.
    SEAT_FLAGS[seat].ctx_size.store(8192, std::sync::atomic::Ordering::Relaxed);
    log::info!(
        "[LLM] spawning chat server (MLX engine) for {} from {}",
        model_name,
        mlx_dir.display()
    );
    let t_spawn = std::time::Instant::now();
    let (mut rx, child) = crate::webview_env::strip_shell(app_handle.shell().command(&bin))
        .current_dir(models_dir)
        .args([
            "--model",
            &mlx_dir.display().to_string(),
            "--port",
            &seat_port(seat),
        ])
        .spawn()
        .map_err(|e| format!("Failed to start the MLX engine: {e}"))?;
    let mlx_pid = child.pid();
    chat_server_started(seat, mlx_pid);
    *state.seat(seat).server_process.lock().await = Some(child);
    if crate::is_closing() {
        if let Some(child) = state.seat(seat).server_process.lock().await.take() {
            let _ = child.kill();
        }
        return Err(CLOSING_NO_START.to_string());
    }
    **is_running = true;
    *state.seat(seat).spawned_backend.lock().await = Some("mlx".to_string());
    crate::gpu_safety::note_gpu_started(app_handle);
    let name_for_log = model_name.to_string();
    // Set when the engine's process ends. The running flag cannot tell this
    // wait: its lock is held here for the whole start, so an engine that
    // stopped two seconds in was waited on for the full two minutes.
    let exited = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let exited_seen = exited.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            match event {
                tauri_plugin_shell::process::CommandEvent::Stdout(line)
                | tauri_plugin_shell::process::CommandEvent::Stderr(line) => {
                    log::info!("[swiftlm] {}", String::from_utf8_lossy(&line).trim_end());
                }
                tauri_plugin_shell::process::CommandEvent::Terminated(t) => {
                    chat_server_ended(seat, mlx_pid);
                    exited_seen.store(true, std::sync::atomic::Ordering::SeqCst);
                    log::warn!("[swiftlm] process terminated: {:?}", t.code);
                    break;
                }
                _ => {}
            }
        }
    });
    // Health-wait: SwiftLM downloads nothing (the artifact is local), so
    // readiness is load time only. 120 x 1s covers big models on slow SSDs.
    for _ in 0..120 {
        if chat_server_health_ok(seat).await {
            log::info!(
                "[LLM] model ready in {:.1} s (MLX engine)",
                t_spawn.elapsed().as_secs_f64()
            );
            return Ok(());
        }
        // A dead child means it will never come healthy.
        if exited.load(std::sync::atomic::Ordering::SeqCst) || !**is_running {
            log::warn!("[LLM] the MLX engine stopped {:.1} s into the load", t_spawn.elapsed().as_secs_f64());
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    // Failed to serve: remember, tear down, and tell the caller to retry -
    // the retry lands on llama.cpp (the memo makes serving_dir_for say no).
    crate::mlx_artifacts::note_mlx_serving_failed(&name_for_log);
    if let Some(child) = state.seat(seat).server_process.lock().await.take() {
        let _ = child.kill();
    }
    **is_running = false;
    *state.seat(seat).spawned_backend.lock().await = None;
    Err(format!(
        "The MLX engine couldn't serve {} - it will use the standard engine instead. Try the request again.",
        name_for_log
    ))
}

#[tauri::command]
pub async fn start_llama_server(
    app_handle: AppHandle,
    state: State<'_, LLMState>,
    model_filename: Option<String>,
    with_vision: bool,
) -> Result<(), String> {
    start_engine(FIRST, app_handle, state, model_filename, with_vision).await
}

/// Start a seat's chat engine with a model.
pub(crate) async fn start_engine(
    seat: usize,
    app_handle: AppHandle,
    state: State<'_, LLMState>,
    model_filename: Option<String>,
    with_vision: bool,
) -> Result<(), String> {
    let mut is_running = state.seat(seat).is_server_running.lock().await;
    
    if *is_running {
        println!("[LLM] Server already running");
        return Ok(());
    }
    
    // No model, no server. A model-less llama-server (b10355: "router mode")
    // happily accepts requests and 400s every one of them - the bare-server
    // class of bug. The only caller that passed None was the old eager start
    // at app setup, now removed; the server starts on the first model load.
    if model_filename.is_none() {
        return Err("No model specified - the server starts with a model load".to_string());
    }

    // The port first. Whatever else holds it is never ended and never taken
    // for our engine (both happened: a person's own server on 8080 was
    // killed, and a root-owned Caddy that could not be killed was sent
    // every prompt); the engine moves to a free port instead.
    claim_engine_port(&app_handle, crate::ports::seat_engine(seat)).await;

    let models_dir = get_models_dir(&app_handle)?;

    // ── MLX (preview) ────────────────────────────────────────────────
    // A CHAT-context load of a model with a complete MLX artifact serves
    // via SwiftLM instead of llama.cpp. Agent/project loads set
    // FORCE_GGUF_NEXT_LOAD first (the KV-cache-rewind scar: MLX servers
    // recompute across agent turns), and any serving failure this session
    // sends the model back to llama.cpp instead of looping.
    let force_gguf = SEAT_FLAGS[seat].force_gguf_next_load.swap(false, std::sync::atomic::Ordering::SeqCst);
    // with_vision: image turns need the projector, which only llama.cpp
    // pairs - vision stays on Metal in the MLX preview (plan §0).
    if !force_gguf && !with_vision {
        if let Some(ref f) = model_filename {
            if let Some(mlx_dir) = crate::mlx_artifacts::serving_dir_for(&app_handle, f) {
                return start_mlx_server(seat, &app_handle, &state, &mut is_running, f, &mlx_dir).await;
            }
        }
    }

    // Determine safe context size based on available system RAM
    let sys = sysinfo::System::new_with_specifics(
        sysinfo::RefreshKind::nothing().with_memory(sysinfo::MemoryRefreshKind::everything()),
    );
    let total_ram_gb = sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    // Context: VRAM-aware via fit::choose_ctx - the RAM tier is the floor
    // (no machine regresses below the shipped sizes), raised when the GPU
    // carries more: the largest rung that fits fully in free VRAM, plus a
    // 16k agent floor for partial-offload models when VRAM + a bounded RAM
    // slice carry it (the agent's system prompt alone is ~9k; an 8k context
    // walls a project session on its first turn - seen live as 8270 vs 8192
    // on a 31.8GB 4060 Ti box, where the old >= 32.0 RAM check could never
    // match the hardware it targeted). Falls back to the RAM tier when the
    // model's header can't be read.
    let model_size_gb = model_filename
        .as_ref()
        .and_then(|f| std::fs::metadata(models_dir.join(f)).ok())
        .map(|m| m.len() as f64 / (1024.0 * 1024.0 * 1024.0));
    let small_model = model_size_gb.map(|s| s < 6.0).unwrap_or(false);
    let header = model_filename.as_ref().and_then(|f| {
        let path = models_dir.join(f);
        let meta = crate::gguf::read_meta(&path).ok()?;
        // Every shard of a sharded file - the engine loads the set.
        let size_bytes = crate::fit::model_bytes_on_disk(&path, &meta);
        Some((meta, size_bytes))
    });
    let ctx_size: u64 = match &header {
        Some((meta, size_bytes)) => {
            let free_vram_gb = available_vram_mib(&app_handle)
                .await
                .map(|mib| mib as f64 / 1024.0);
            crate::fit::choose_ctx(meta, *size_bytes, total_ram_gb, free_vram_gb)
        }
        None => crate::fit::ram_tier_ctx(total_ram_gb, small_model),
    };
    // A turn that needs more room than the sizing gave (ensure_context
    // checked the machine can afford it): honor the requested minimum,
    // clamped to the model's trained context.
    let min_ctx = SEAT_FLAGS[seat].min_ctx_next_load.swap(0, std::sync::atomic::Ordering::SeqCst) as u64;
    let ctx_size: u64 = if min_ctx > ctx_size {
        let cap = header
            .as_ref()
            .map(|(m, _)| m.context_length)
            .filter(|&c| c > 0)
            .unwrap_or(u64::MAX);
        min_ctx.min(cap.max(4096))
    } else {
        ctx_size
    };
    // A model kept beside another takes the room its turn needs, not all it
    // could hold. The least a turn asked for (above) still stands.
    let max_ctx = SEAT_FLAGS[seat].max_ctx_next_load.swap(0, std::sync::atomic::Ordering::SeqCst) as u64;
    let sized_alone = ctx_size;
    let ctx_size: u64 = match room_beside(ctx_size, min_ctx, max_ctx) {
        given if given < ctx_size => {
            log::info!("[LLM] context {given} - the room this load is given beside the other model (alone it would take {ctx_size})");
            given
        }
        _ => ctx_size,
    };
    // A load held to less room than the model takes alone: its footprint is
    // this seat's, and is not kept as the model's own measured figure.
    let room_was_given = ctx_size < sized_alone;
    // A fine-tune pin wins over the sizing AND over a growth request: the
    // person said this number. Clamped to the model's trained context.
    let ctx_size: u64 = if let Some(pin) = model_filename
        .as_ref()
        .and_then(|f| crate::tuning::get(&app_handle, f).context)
    {
        let cap = header
            .as_ref()
            .map(|(m, _)| m.context_length)
            .filter(|&c| c > 0)
            .unwrap_or(u64::MAX);
        let pinned = pin.clamp(4096, cap.max(4096));
        log::info!("[LLM] context {pinned} - your Performance setting (sizing said {ctx_size})");
        pinned
    } else {
        ctx_size
    };
    SEAT_FLAGS[seat].ctx_size.store(ctx_size as u32, std::sync::atomic::Ordering::Relaxed);
    println!(
        "[LLM] System RAM: {:.1}GB, model size: {}, using context size: {}",
        total_ram_gb,
        model_size_gb.map(|s| format!("{:.1}GB", s)).unwrap_or_else(|| "?".into()),
        ctx_size
    );

    // Build args
    // --reasoning: `off` for a model whose template has a thinking switch
    // (Qwen 3.5 etc.) - it answers directly, and report mode turns thinking
    // on per request via chat_template_kwargs; `auto` for a model whose
    // template has no switch, so whatever it thinks is extracted rather than
    // left in the reply. Non-thinking models (Phi-4, Gemma) are unaffected.
    // See reasoning_flag_for.
    let reasoning_flag = reasoning_flag_for(model_filename.as_deref());
    let mut args = vec![
        "--port".to_string(),
        seat_port(seat).to_string(),
        "--host".to_string(),
        "127.0.0.1".to_string(),
        "--api-key".to_string(),
        local_api_key().to_string(),
        "--no-webui".to_string(),
        "--reasoning".to_string(),
        reasoning_flag.to_string(),
        "--ctx-size".to_string(),
        ctx_size.to_string(),
        // Disable the auto-fit-to-device-memory feature (new in recent llama.cpp).
        // When a model has to be split hard between a small GPU and CPU - common
        // when the GPU has limited free VRAM (e.g. the webview is using some)  - 
        // auto-fit can blow past GGML_SCHED_MAX_SPLIT_INPUTS and crash the server
        // (GGML_ASSERT in ggml-backend.cpp). `--fit off` uses the classic offload
        // path (what the previous engine did), which loads reliably.
        "--fit".to_string(),
        "off".to_string(),
        // The engine keeps the states of past prompts in memory, so a
        // conversation that comes back is answered sooner. Left alone it
        // keeps up to 8 GB of them; here, a share of this machine's memory.
        "--cache-ram".to_string(),
        prompt_store_mib(total_ram_gb).to_string(),
    ];
    // Machine fine-tune: a chosen worker-thread count; the engine's own
    // default otherwise (settings.json engineThreads).
    if let Some(t) = crate::tuning::engine_threads(&app_handle) {
        log::info!("[LLM] worker threads: {t} - your Performance setting");
        args.push("--threads".to_string());
        args.push(t.to_string());
    }
    
    // If a model is specified, load it on startup
    *state.seat(seat).current_mmproj.lock().await = None;
    let model_specified = model_filename.is_some();
    let loading_name = model_filename.clone(); // remembered for the too-large cache
    if let Some(filename) = model_filename {
        let model_path = models_dir.join(&filename);
        if model_path.exists() {
            // Bare filename, resolved via the models-dir working directory
            // (see chat_server_command) - never an absolute path in argv.
            args.push("--model".to_string());
            args.push(filename.clone());
            // Gemma-architecture models reason in thought markers that
            // detokenize to nothing - without --special the reasoning prints
            // as normal text fused to the answer with no recoverable
            // boundary. With it, the markers reach the stream loop, which
            // rewrites them to <think> tags (translate_gemma_thought_markers).
            // Decided from the header's architecture, never the filename.
            if header.as_ref().is_some_and(|(m, _)| m.surfaces_special_tokens()) {
                args.push("--special".to_string());
            }
            // Compact KV cache (q8_0 + flash attention): half the context
            // memory. Auto sends it only where this machine's tune profile
            // measured it clean; the person's setting always wins.
            let kv = crate::tuning::kv_choice(&app_handle, &filename);
            if kv.q8 {
                args.extend(crate::tuning::kv_q8_args().iter().map(|s| s.to_string()));
                log::info!("[LLM] KV cache q8_0 with flash attention - {}", kv.reason);
            } else {
                log::debug!("[LLM] KV cache f16 - {}", kv.reason);
            }
            // A bigger micro-batch where this machine's bench proved it
            // reads faster (expert layers in main memory): ~200 MB of card.
            let ub = crate::tuning::ubatch_choice(&app_handle, &filename);
            if ub > 0 {
                args.extend(crate::tuning::ubatch_args(ub));
                log::info!("[LLM] micro-batch {ub} - the bench read prompts at least 15% faster with it here");
            }
            log::info!("[LLM] Starting server with model: {}", filename);

            // Pair the multimodal projector only when this load is FOR vision
            // (an image turn: ensure_vision / the vision reload). Text loads
            // go without it: the projector's ~1 GB tipped 6 GB models over on
            // 8 GB cards (Windows beta.17 matrix: gemma-4-E4B graded "too
            // large", ran at 67 tok/s), and the first image in a conversation
            // pays one reload instead. Decided 2026-09-03.
            if let Some(projector) = find_projector_for(&models_dir, &filename).filter(|_| with_vision) {
                let pname = projector
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                args.push("--mmproj".to_string());
                args.push(pname.clone());
                args.push("--no-mmproj-offload".to_string()); // vision tower on CPU
                log::info!("[LLM] Vision: paired projector {} for {}", pname, filename);
                *state.seat(seat).current_mmproj.lock().await = Some(pname);
            }
        } else {
            // A model was explicitly requested but its file is missing (failed
            // or partial download, cleaned disk). Starting a model-LESS server
            // here used to "work" - and then every chat request bounced off it
            // with a baffling 400 "model 'X' not found" (first seen live:
            // Muse on the 4060, 0.3.0-beta.1). Fail honestly instead; the
            // callers already map this string to the missing-model UX.
            log::error!(
                "[LLM] Requested model file missing on disk: {} - refusing to start a model-less server",
                filename
            );
            return Err("Model file not found".to_string());
        }
    }

    // Offload to the GPU whenever one is present. A model that doesn't fit will FAIL
    // to load (surfaced as "too large for your graphics card" by the load-failure
    // path) rather than crawling on the CPU - a slow CPU fallback was worse than an
    // honest stop, and small-GPU is the case we optimise for. A machine with no
    // discrete GPU gets `-ngl 0` from here and runs on the CPU (its only path).
    let plan = header.as_ref().zip(loading_name.as_ref()).map(|((meta, size), name)| GpuPlan {
        model: name.clone(),
        need_gb: crate::fit::model_need(meta, *size, ctx_size).2,
    });
    let device_args = gpu_args_for(&app_handle, plan.as_ref()).await;
    // A machine whose only graphics is integrated leaves the engine's
    // choice alone - unless the bench measured the processor faster for
    // this model here (utils: tuning `processor_choice`).
    if device_args.is_empty() && loading_name.as_deref().map(|f| crate::tuning::processor_choice(&app_handle, f)).unwrap_or(false) {
        log::info!("[LLM] on the processor - the bench measured it faster than the integrated graphics for this model");
        args.extend(["--device", "none", "-ngl", "0"].iter().map(|s| s.to_string()));
    } else {
        args.extend(device_args);
    }

    // Mixture-of-experts models that do not fit the graphics card run with
    // their expert tensors pinned to the CPU (`--cpu-moe`): attention, the
    // shared layers and the KV cache stay on the GPU, the experts - most of
    // the file, few of them active per token - are served from main memory.
    // Measured on an 8 GB RTX 4060 Ti: Qwen3.6-35B-A3B 5.9 -> 26 tok/s,
    // gpt-oss-20b 14 -> 23 tok/s, and a load that takes seconds instead of
    // most of a minute - because without this, a model that "fits" only
    // through the driver silently paging VRAM over PCIe crawls below what
    // the CPU alone would do. Never on a CPU-forced spawn (nothing to split).
    // The maker's speed-up file, when registered and present: the engine
    // drafts several tokens from it and the model verifies them in one pass.
    // Worth most when the experts live in main memory (decode is then bound
    // by reading expert weights per token). Measured per machine by the
    // tok/s stamp like everything else; the model runs without it.
    if let Some(ref filename) = loading_name {
        if crate::tuning::get(&app_handle, filename).draft_off.unwrap_or(false) {
            log::info!("[LLM] speed-up draft left out - your Performance setting");
        } else if let Some(d) = model_draft_for(&models_dir, filename) {
            log::info!("[LLM] speculative decoding: {} ({})", d.draft, d.draft_type);
            args.push("--spec-type".to_string());
            args.push(d.draft_type.clone());
            args.push("--spec-draft-model".to_string());
            args.push(d.draft.clone());
        }
    }

    // The split in play for this load (n on CPU, predicted GB on the card,
    // free GB before) - measured against the card after the load below.
    let mut moe_plan: Option<(usize, f64, f64)> = None;
    if let Some((meta, size_bytes)) = &header {
        if meta.is_moe() && !args_force_cpu(&args) {
            // A load bound for the card with no reading of the card's free
            // memory (the driver gave none in the seconds a switch stopped
            // the engine before it, 2026-12-09): read again, past the kept
            // figure, before deciding anything.
            // Only on a computer where a card of its own was seen this
            // session: a Mac, built-in graphics and a processor-only machine
            // have no such figure on purpose, and load as before.
            let has_card = CARD_SEEN.load(std::sync::atomic::Ordering::Relaxed);
            let mut free_now = available_vram_mib(&app_handle).await;
            for _ in 0..3 {
                if free_now.is_some() || !has_card {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                free_now = fresh_vram_mib(&app_handle).await;
            }
            if free_now.is_none() && has_card {
                // Still unread: the experts stay in main memory. With no
                // split asked for, the engine put all of a 35B on an 8 GB
                // card (20.6 GB of its own memory, 16 MB of 32 GB left free).
                log::warn!("[LLM] MoE offload: all experts on CPU (--cpu-moe) - the card's free memory could not be read");
                args.push("--cpu-moe".to_string());
            }
            if let Some(free_mib) = free_now {
                let free_gb = free_mib as f64 / 1024.0;
                let kv_scale = loading_name.as_ref().map(|f| crate::tuning::kv_scale_for(&app_handle, f)).unwrap_or(1.0);
                let (_, _, need_gb) = crate::fit::model_need_scaled(meta, *size_bytes, ctx_size, kv_scale);
                let tuned_moe = loading_name
                    .as_ref()
                    .and_then(|f| crate::tuning::get(&app_handle, f).moe_cpu_layers);
                if let Some(tn) = tuned_moe {
                    // The person's own split: 0 = everything on the card
                    // (no offload flags at all), N = that many expert
                    // layers' weights in main memory, clamped to the layer
                    // count (an out-of-range N is a hard abort upstream).
                    let n_layers = meta.expert_bytes_per_layer.len();
                    if tn == 0 {
                        log::info!("[LLM] MoE offload: all experts on the card - your Performance setting");
                    } else {
                        let n = (tn as usize).min(n_layers.max(1));
                        let (_, kv_gb, _) = crate::fit::model_need_scaled(meta, *size_bytes, ctx_size, kv_scale);
                        log::info!(
                            "[LLM] MoE offload: experts of {n} of {n_layers} layers on CPU (--n-cpu-moe {n}) - your Performance setting"
                        );
                        args.push("--n-cpu-moe".to_string());
                        args.push(n.to_string());
                        moe_plan = Some((n, crate::fit::moe_need_gb(meta, n, kv_gb), free_gb));
                    }
                } else if crate::fit::moe_offload_wanted(need_gb, free_gb) {
                    // How many layers' experts go to the CPU: the smallest
                    // count that leaves the headroom (from the file's own
                    // tensor table), corrected by what the last measured
                    // load on THIS machine taught us; everything when the
                    // split is unknown, nothing less fits, or the split ran
                    // out of graphics memory earlier this session. N is
                    // always within the layer count - an out-of-range N is a
                    // hard abort upstream.
                    let (_, kv_gb, _) = crate::fit::model_need(meta, *size_bytes, ctx_size);
                    let n_layers = meta.expert_bytes_per_layer.len();
                    let model_key = loading_name.clone().unwrap_or_default();
                    let forced_all = moe_force_all_cpu_set()
                        .lock()
                        .map(|s| s.contains(&model_key))
                        .unwrap_or(false);
                    let correction = load_calibration_read(&app_handle, &model_key)
                        .filter(|c| c.moe_cpu_layers.is_some())
                        .map(|c| crate::fit::moe_budget_correction_gb(c.predicted_gb, c.actual_gb))
                        .unwrap_or(0.0);
                    let pick = if forced_all {
                        Some(n_layers)
                    } else {
                        crate::fit::moe_cpu_layers_with(meta, kv_gb, free_gb, correction)
                    };
                    // The tune bench may have proven a smaller split faster
                    // on this card at this context; it wins over the
                    // estimate, never over a forced all-CPU session.
                    let measured = if forced_all { None } else {
                        pick.and_then(|n| crate::tuning::measured_moe_split_for(&app_handle, &model_key, ctx_size, n))
                    };
                    let pick = measured.or(pick);
                    match pick {
                        Some(n) if n < n_layers => {
                            let predicted = crate::fit::moe_need_gb(meta, n, kv_gb);
                            log::info!(
                                "[LLM] MoE offload: experts of {n} of {n_layers} layers on CPU (--n-cpu-moe {n}) - {:.1} GB on the card, {:.1} GB free{}{}",
                                predicted, free_gb,
                                if correction != 0.0 { format!(" (learned correction {correction:+.1} GB)") } else { String::new() },
                                if measured.is_some() { " (the split Tune on this computer measured faster)" } else { "" }
                            );
                            args.push("--n-cpu-moe".to_string());
                            args.push(n.to_string());
                            moe_plan = Some((n, predicted, free_gb));
                        }
                        pick => {
                            log::info!(
                                "[LLM] MoE offload: all experts on CPU (--cpu-moe) - needs {:.1} GB, {:.1} GB of graphics memory free{}",
                                need_gb, free_gb,
                                if forced_all { " (the split ran out of graphics memory earlier this session)" }
                                else if pick.is_none() { " (expert split unknown)" } else { "" }
                            );
                            args.push("--cpu-moe".to_string());
                            if n_layers > 0 {
                                moe_plan = Some((n_layers, crate::fit::moe_need_gb(meta, n_layers, kv_gb), free_gb));
                            }
                        }
                    }
                }
            }
        }
    }

    // Expert layers in main memory: where the passes over them run. On the
    // processor for a family that needs it, and for a model whose load ran
    // out of graphics memory earlier this session with the split in place.
    let mut expert_passes_kept = false;
    if args_split_experts(&args) {
        let family = header.as_ref().is_some_and(|(m, _)| m.keeps_expert_passes_on_processor());
        let learned = loading_name.as_ref().is_some_and(|n| {
            expert_passes_on_processor_set().lock().map(|s| s.contains(n)).unwrap_or(false)
        });
        if (family || learned) && keep_expert_passes_on_processor(&mut args) {
            expert_passes_kept = true;
            log::info!(
                "[LLM] passes over the expert layers in main memory stay on the processor (--no-op-offload) - {}",
                if family { "this model family needs it" } else { "the card's working buffer ran out earlier this session" }
            );
        }
    }

    // Where the model's weights really live decides HOW the file is loaded.
    // A full card load: the mapped file drains to the card and costs
    // nothing after - keep the map (and the page cache between restarts).
    // Weights that stay in main memory - a processor load, a split MoE
    // load with expert layers on the CPU, every load on Apple unified
    // memory - are read into memory instead: the processor engine repacks
    // them into a faster layout (a second copy) and the mapped original
    // then sits resident, never read again. Measured 2026-09-22 on the dev
    // box: a dense 4B on the processor 4.8 GB -> 3.3 GB at the same speed,
    // ready in 5.7 s instead of 13.6; a split 8B MoE (experts on the
    // processor) the same size but 67% faster reading, its experts in
    // pinned memory the card reads directly. On a 16 GB Mac a 9B model's
    // dead copy is ~5 GB - the "free 18.6 of 16.0 GB" a tester saw.
    let weights_in_ram = args_force_cpu(&args)
        || moe_plan.is_some()
        || cfg!(target_os = "macos");
    if weights_in_ram {
        args.push("--load-mode".to_string());
        args.push("none".to_string());
        log::info!("[LLM] weights stay in main memory for this load - read into memory, not mapped");
    }

    // Start the chat server on the active engine backend (downloaded CUDA
    // build when installed, else the bundled sidecar). Clear the death-flag
    // first so the wait below reads THIS load's outcome (ready vs
    // out-of-memory), not a prior one's. Record the backend for the GPU
    // safety ladder - a crash steps down the right rung next launch.
    let backend = crate::engine::active_backend(&app_handle);
    crate::gpu_safety::note_backend(
        &app_handle,
        match backend {
            crate::engine::Backend::Cuda => "cuda",
            crate::engine::Backend::Bundled => "bundled",
        },
    );
    // Open until this function returns, however the load ends: only an
    // exit of the app inside it counts toward the ladder.
    let _gpu_load = crate::gpu_safety::LoadWindow::open(&app_handle);
    SEAT_FLAGS[seat].load_failed.store(false, std::sync::atomic::Ordering::SeqCst);
    SEAT_FLAGS[seat].load_oom.store(false, std::sync::atomic::Ordering::SeqCst);
    SEAT_FLAGS[seat].open_failed.store(false, std::sync::atomic::Ordering::SeqCst);
    SEAT_FLAGS[seat].device_unsupported.store(0, std::sync::atomic::Ordering::SeqCst);
    SEAT_FLAGS[seat].model_rejected.store(false, std::sync::atomic::Ordering::SeqCst);
    SEAT_FLAGS[seat].loader_refused.store(false, std::sync::atomic::Ordering::SeqCst);
    SEAT_FLAGS[seat].any_output.store(false, std::sync::atomic::Ordering::SeqCst);
    // Resolve-and-spawn failures MUST be logged app-side: they return an
    // error to the frontend and otherwise leave no trace in the app log -
    // which read as a "silent stall" in field diagnostics for days.
    // What this load is expected to take on the card, and the free figure
    // before it starts (the outgoing server is gone and the figure fresh):
    // measured against the figure after ready, for every model. A split
    // MoE plan already carries its own prediction.
    let kv_q8_now = loading_name.as_ref().map(|f| crate::tuning::kv_choice(&app_handle, f).q8).unwrap_or(false);
    let load_plan: Option<(f64, f64, Option<usize>)> = match (&header, moe_plan) {
        (_, Some((n, predicted, free_before))) => Some((predicted, free_before, Some(n))),
        (Some((meta, size_bytes)), None) if !args_force_cpu(&args) => match available_vram_mib(&app_handle).await {
            Some(free_mib) => {
                let kv_scale = loading_name.as_ref().map(|f| crate::tuning::kv_scale_for(&app_handle, f)).unwrap_or(1.0);
                let (_, _, need_gb) = crate::fit::model_need_scaled(meta, *size_bytes, ctx_size, kv_scale);
                let need_gb = need_gb + loading_name.as_deref().map(|f| crate::tuning::ubatch_extra_gb(&app_handle, f)).unwrap_or(0.0);
                Some((need_gb, free_mib as f64 / 1024.0, None))
            }
            None => None,
        },
        _ => None,
    };
    let cmd = match chat_server_command(&app_handle, &models_dir) {
        Ok(c) => c,
        Err(e) => {
            log::error!("[LLM] cannot resolve chat server binary: {e}");
            return Err(e);
        }
    };
    log::info!("[LLM] spawning chat server ({:?} engine)", backend);
    let t_spawn = std::time::Instant::now();
    let (mut rx, child) = match cmd.args(&args).spawn() {
        Ok(pair) => pair,
        Err(e) => {
            let msg = format!("Failed to start llama-server: {}", e);
            log::error!("[LLM] {msg}");
            return Err(msg);
        }
    };
    let chat_pid = child.pid();
    chat_server_started(seat, chat_pid);
    // What this seat's engine will hold on the card, until it is measured.
    SEAT_FLAGS[seat].held_ram_mib.store(0, std::sync::atomic::Ordering::SeqCst);
    SEAT_FLAGS[seat].held_vram_mib.store(load_plan.map_or(0, |(predicted, _, _)| (predicted * 1024.0) as u64), std::sync::atomic::Ordering::SeqCst);

    *state.seat(seat).server_process.lock().await = Some(child);
    if crate::is_closing() {
        if let Some(child) = state.seat(seat).server_process.lock().await.take() {
            let _ = child.kill();
        }
        return Err(CLOSING_NO_START.to_string());
    }
    *is_running = true;
    *state.seat(seat).spawned_backend.lock().await = Some(
        match backend {
            crate::engine::Backend::Cuda => "cuda",
            crate::engine::Backend::Bundled => "bundled",
        }
        .to_string(),
    );

    println!("[LLM] llama-server started on port {} ({:?} engine)", seat_port(seat), backend);
    
    // Spawn a task to monitor server output
    let progress_app = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            match event {
                tauri_plugin_shell::process::CommandEvent::Stdout(line) => {
                    SEAT_FLAGS[seat].any_output.store(true, std::sync::atomic::Ordering::SeqCst);
                    let text = String::from_utf8_lossy(&line);
                    log::info!("[llama-server] {}", text.trim_end());
                    if crate::card_lost::says_so(&text) {
                        engine_lost_the_card(&progress_app, seat, chat_pid);
                    }
                    // ggml's raw prints (e.g. the Vulkan "does not support
                    // 16-bit storage" line) can arrive on stdout - classify
                    // both streams so the verdict is never missed.
                    if let Some(reason) = looks_like_device_unsupported(&text) {
                        let code = if reason == "cuda-arch" { 1 } else { 2 };
                        SEAT_FLAGS[seat].device_unsupported
                            .store(code, std::sync::atomic::Ordering::SeqCst);
                    }
                }
                tauri_plugin_shell::process::CommandEvent::Stderr(line) => {
                    SEAT_FLAGS[seat].any_output.store(true, std::sync::atomic::Ordering::SeqCst);
                    // llama.cpp logs most of its useful startup output (incl. the
                    // ggml_vulkan device lines + model load) to stderr.
                    let text = String::from_utf8_lossy(&line);
                    log::info!("[llama-server] {}", text.trim_end());
                    if crate::card_lost::says_so(&text) {
                        engine_lost_the_card(&progress_app, seat, chat_pid);
                    }
                    // "prompt processing, n_tokens = 8192, progress = 0.60":
                    // a long prompt going in is the one silent minute a
                    // project turn has - the rail says how far along it is.
                    if let Some((tokens, progress)) = prompt_progress(&text) {
                        use tauri::Emitter as _;
                        let _ = progress_app.emit("llm-prompt-progress", serde_json::json!({ "tokens": tokens, "progress": progress }));
                    }
                    if looks_like_oom(&text) {
                        SEAT_FLAGS[seat].load_oom.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    if looks_like_model_rejected(&text) {
                        SEAT_FLAGS[seat].model_rejected.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    if looks_like_open_failure(&text) {
                        SEAT_FLAGS[seat].open_failed.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    if looks_like_loader_refusal(&text) {
                        SEAT_FLAGS[seat].loader_refused.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    if let Some(reason) = looks_like_device_unsupported(&text) {
                        let code = if reason == "cuda-arch" { 1 } else { 2 };
                        SEAT_FLAGS[seat].device_unsupported
                            .store(code, std::sync::atomic::Ordering::SeqCst);
                    }
                }
                tauri_plugin_shell::process::CommandEvent::Error(err) => {
                    log::error!("[llama-server error] {}", err);
                }
                tauri_plugin_shell::process::CommandEvent::Terminated(payload) => {
                    chat_server_ended(seat, chat_pid);
                    log::warn!("[llama-server] Process terminated with code: {:?}", payload.code);
                    // A NON-ZERO exit means the server died on its own - almost always
                    // out of GPU memory loading a too-large model. A kill or
                    // terminate signal means WE stopped it (a model swap / shutdown),
                    // which is not a failure; flagging it would make a superseded load
                    // wrongly report "too large". Any OTHER signal (an abort from the
                    // program loader, a segfault) is the process dying on its own -
                    // unflagged, it cost the user the full timeout and a "too slow"
                    // message.
                    let own_death = matches!(payload.code, Some(code) if code != 0)
                        || matches!(payload.signal, Some(sig) if sig != 9 && sig != 15);
                    if own_death {
                        SEAT_FLAGS[seat].load_failed.store(true, std::sync::atomic::Ordering::SeqCst);
                        // It is gone: while it is still the engine on
                        // record, the record says so. (A load that has
                        // already put its own engine there is left alone.)
                        use tauri::Manager as _;
                        let st = progress_app.state::<LLMState>();
                        let mut process = st.seat(seat).server_process.lock().await;
                        if process.as_ref().is_some_and(|c| c.pid() == chat_pid) {
                            process.take();
                            seat_holds_nothing(seat);
                            *st.seat(seat).is_server_running.lock().await = false;
                            let was = st.seat(seat).current_model.lock().await.take();
                            *st.seat(seat).current_mmproj.lock().await = None;
                            if let Some(model) = was {
                                log::warn!("[LLM] the chat engine ended by itself: '{model}' is no longer loaded; the next reply loads it again");
                                use tauri::Emitter as _;
                                let _ = progress_app.emit("model-load", serde_json::json!({ "state": "unloaded", "model": model, "reason": "the engine ended by itself" }));
                            }
                        }
                    }
                    break;
                }
                _ => {}
            }
        }
    });

    // Don't hold the running-state lock across the wait below (frontend readiness
    // polls need it).
    drop(is_running);

    // If we asked for a model, wait until it's actually serving - or until the server
    // dies trying (out of GPU memory on a too-large model). Surface that as a clear,
    // recognisable error rather than leaving a dead server for the next request to
    // hit. ~60s ceiling covers a slow but legitimate load.
    if model_specified {
        use std::sync::atomic::Ordering;
        // 60 s covers a mapped load; weights READ INTO MEMORY (the processor
        // and split-MoE paths, every macOS load) arrive at disk speed, and a
        // 4.8 GB mixture model took 68 s from a cold disk under memory
        // pressure (2026-10-13, the two-device run) - a fixed bound called a
        // healthy load a failure. One extra tick per 25 MB that has to be read.
        let max_ticks: u64 = 120
            + if weights_in_ram {
                loading_name.as_deref().and_then(|n| std::fs::metadata(models_dir.join(n)).ok()).map(|m| m.len() / (25 * 1024 * 1024)).unwrap_or(0)
            } else {
                0
            };
        for i in 0..max_ticks {
            // 15s of TOTAL silence is not a slow load - the process is
            // blocked before its first print (antivirus hold, GPU init hung
            // in the driver). Say so once, so the diagnostic report carries
            // evidence instead of a bare timeout.
            if i == 30 && !SEAT_FLAGS[seat].any_output.load(Ordering::SeqCst) {
                log::warn!(
                    "[LLM] llama-server has produced NO output 15s after \
                     spawn - the binary may be blocked by antivirus or hung \
                     in graphics driver initialization"
                );
            }
            if chat_server_health_ok(seat).await {
                if let Some(ref m) = loading_name {
                    let secs = t_spawn.elapsed().as_secs_f64();
                    log::info!("[LLM] model ready in {secs:.1} s");
                    crate::model_stats::record_load(&app_handle, m, secs);
                    // The attachment meter re-reads its room on every load.
                    let _ = app_handle.emit("context-size-changed", current_ctx_size());
                }
                // The card changed shape: the next reader gets a fresh figure
                // once the driver has settled the allocation. Then the
                // helpers' placement is decided from it (after the footprint
                // measurement at 3 s has read the card).
                let app_for_helpers = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    invalidate_vram_cache().await;
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    invalidate_vram_cache().await;
                    decide_helper_placement(&app_for_helpers).await;
                    move_idle_helpers(&app_for_helpers).await;
                });
                // Measure what this load really took on the card and keep
                // it: the next grade, credit and split pick for this model
                // on this machine start from the truth, not the estimate.
                if let (Some((predicted, free_before, moe_n)), Some(model)) = (load_plan, loading_name.clone()) {
                    let app = app_handle.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                        invalidate_vram_cache().await;
                        if let Some(after_mib) = available_vram_mib(&app).await {
                            SEAT_FLAGS[seat].free_after_load_mib.store(after_mib as u64, std::sync::atomic::Ordering::SeqCst);
                            // The idle rule compares against what was free
                            // after our latest load, whichever seat it was into.
                            SEAT_FLAGS[FIRST].free_after_load_mib.store(after_mib as u64, std::sync::atomic::Ordering::SeqCst);
                            let after = after_mib as f64 / 1024.0;
                            let actual = (free_before - after).max(0.0);
                            if actual >= predicted * 0.2 {
                                SEAT_FLAGS[seat].held_vram_mib.store((actual * 1024.0) as u64, std::sync::atomic::Ordering::SeqCst);
                            }
                            log::info!(
                                "[LLM] footprint measured: '{model}' at {ctx_size}{}{}: predicted {predicted:.2} GB, measured {actual:.2} GB (free {free_before:.2} -> {after:.2}, {})",
                                if kv_q8_now { " compact cache" } else { "" },
                                match moe_n { Some(n) => format!(", {n} expert layers on CPU"), None => String::new() },
                                vram_figure_source()
                            );
                            // A figure that did not move (the engine probe under
                            // Windows' display driver model is a constant) is the
                            // driver talking, not the model - keep the estimate,
                            // learn nothing.
                            if actual < predicted * 0.2 {
                                log::info!(
                                    "[LLM] footprint measurement implausible ({actual:.2} GB for a {predicted:.2} GB load) - keeping the estimate"
                                );
                            } else if room_was_given {
                                log::info!("[LLM] footprint of '{model}' beside the other model: {actual:.2} GB at {ctx_size} (not kept as its figure when loaded alone)");
                            } else {
                                load_calibration_write(&app, &model, LoadCalibration {
                                    ctx: ctx_size,
                                    kv_q8: kv_q8_now,
                                    moe_cpu_layers: moe_n,
                                    predicted_gb: predicted,
                                    actual_gb: actual,
                                    at: chrono_now_secs(),
                                });
                            }
                        }
                    });
                }
                // What the process holds in MAIN memory, by pid, for every
                // load whose weights live there - the fit figures then come
                // from what the machine holds, not an estimate (a processor
                // load was never measured before; on Apple unified memory
                // this is the whole load).
                if let (true, Some(model)) = (weights_in_ram, loading_name.clone()) {
                    let app = app_handle.clone();
                    let moe_n = moe_plan.map(|(n, _, _)| n);
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                        let pid = sysinfo::Pid::from_u32(chat_pid);
                        let mut sys = sysinfo::System::new();
                        sys.refresh_processes_specifics(
                            sysinfo::ProcessesToUpdate::Some(&[pid]),
                            true,
                            sysinfo::ProcessRefreshKind::nothing().with_memory(),
                        );
                        let Some(bytes) = sys.process(pid).map(|p| p.memory()).filter(|b| *b > 0) else { return };
                        let actual = bytes as f64 / 1024f64.powi(3);
                        log::info!(
                            "[LLM] main memory held: '{model}' at {ctx_size}{}: {actual:.2} GB resident (by pid)",
                            match moe_n { Some(n) => format!(", {n} expert layers on CPU"), None => String::new() }
                        );
                        SEAT_FLAGS[seat].held_ram_mib.store((actual * 1024.0) as u64, std::sync::atomic::Ordering::SeqCst);
                        if room_was_given {
                            return;
                        }
                        load_calibration_write(&app, &processor_record_key(&model), LoadCalibration {
                            ctx: ctx_size,
                            kv_q8: kv_q8_now,
                            moe_cpu_layers: moe_n,
                            predicted_gb: 0.0,
                            actual_gb: actual,
                            at: chrono_now_secs(),
                        });
                    });
                }
                return Ok(());
            }
            if SEAT_FLAGS[seat].loader_refused.load(Ordering::SeqCst) {
                log::error!("[LLM] the operating system refused the engine binary - not a model or memory problem");
                return Err("MODEL_ENGINE_CANNOT_START".to_string());
            }
            if SEAT_FLAGS[seat].load_failed.load(Ordering::SeqCst) {
                match crate::card_lost::by(chat_pid) {
                    Some(crate::card_lost::Lost::Once) => return Err(crate::card_lost::DURING_LOAD.to_string()),
                    Some(crate::card_lost::Lost::Again) => return Err(crate::card_lost::AGAIN.to_string()),
                    None => {}
                }
                // Device verdict FIRST - a rejected device can also print
                // alloc-ish lines on its way down, and "too large" would
                // both mislead the user and wrongly poison the session
                // cache for a model that runs fine on CPU.
                let device_code = SEAT_FLAGS[seat].device_unsupported.load(Ordering::SeqCst);
                if device_code != 0 {
                    let reason = if device_code == 1 { "cuda-arch" } else { "vulkan-driver" };
                    crate::gpu_safety::note_device_unsupported(&app_handle, reason);
                    return Err(format!("MODEL_DEVICE_UNSUPPORTED:{reason}"));
                }
                // Only claim "too large" - and only poison the session cache -
                // when the engine's own output showed memory exhaustion. A
                // file-open failure is a disk/path condition and a silent
                // death is a crash; caching either as "too big" made every
                // retry refuse instantly for the wrong reason.
                if SEAT_FLAGS[seat].load_oom.load(Ordering::SeqCst) {
                    // A split that still ran out of graphics memory is not a
                    // too-large model: pin every expert layer to the CPU for
                    // the rest of the session and let the loader try that
                    // once, immediately.
                    // With expert layers in main memory, the first thing to
                    // give back is the card's working buffer for the passes
                    // over them: keep those on the processor and try again.
                    if let (true, false, Some(name)) = (moe_plan.is_some(), expert_passes_kept, loading_name.clone()) {
                        log::warn!("[LLM] the load ran out of graphics memory with expert layers in main memory - next attempt keeps the passes over them on the processor");
                        if let Ok(mut s) = expert_passes_on_processor_set().lock() {
                            s.insert(name);
                        }
                        return Err("MODEL_OOM_SPLIT".to_string());
                    }
                    if let (Some((n, _, _)), Some(name)) = (moe_plan, loading_name.clone()) {
                        let n_layers = header.as_ref().map(|(m, _)| m.expert_bytes_per_layer.len()).unwrap_or(0);
                        if n < n_layers {
                            log::warn!("[LLM] MoE split ({n} of {n_layers} on CPU) ran out of graphics memory - next attempt pins all experts to the CPU");
                            if let Ok(mut s) = moe_force_all_cpu_set().lock() {
                                s.insert(name);
                            }
                            return Err("MODEL_OOM_SPLIT".to_string());
                        }
                    }
                    // Remember so we don't burn ~30s loading it again this
                    // session. Clears on restart (the user may free VRAM).
                    if let Some(ref name) = loading_name {
                        if let Ok(mut set) = too_big_set().lock() {
                            set.insert(name.clone());
                        }
                    }
                    return Err("MODEL_TOO_LARGE".to_string());
                }
                if SEAT_FLAGS[seat].open_failed.load(Ordering::SeqCst) {
                    return Err("MODEL_FILE_UNREADABLE".to_string());
                }
                if SEAT_FLAGS[seat].model_rejected.load(Ordering::SeqCst) {
                    // The engine rejected the FILE, with its own words -
                    // deterministic and file-specific, so the GPU ladder
                    // must not count it, and the model sits out the rest
                    // of the session so retries don't loop the rejection.
                    if let Some(ref name) = loading_name {
                        if let Ok(mut set) = rejected_set().lock() {
                            set.insert(name.clone());
                        }
                    }
                    // Token, not prose: the chat and the models page each
                    // say it in their own words (never as "too large").
                    return Err("MODEL_FILE_REJECTED".to_string());
                }
                // Unexplained crash. If this spawn actually used the GPU,
                // feed the safety ladder - child crashes previously never
                // counted, letting a machine crash on every load forever.
                let cpu_spawn = args.windows(2).any(|w| w[0] == "-ngl" && w[1] == "0");
                if !cpu_spawn {
                    crate::gpu_safety::note_gpu_child_crash(&app_handle);
                }
                return Err("MODEL_LOAD_CRASHED".to_string());
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        // Too slow to come up on this hardware - remember for the session
        // (same memo as OOM, cleared on restart) so routing and retries
        // don't burn the full timeout window on it again and again.
        if let Some(ref name) = loading_name {
            if let Ok(mut set) = too_big_set().lock() {
                set.insert(name.clone());
            }
        }
        return Err("MODEL_LOAD_TIMEOUT".to_string());
    }

    Ok(())
}

/**
 * Stop llama-server
 */
/// Resident memory of the chat server about to be stopped by a switch
/// (its working set: weights paged in, expert layers held in RAM, KV
/// cache), or 0 when no server runs. Read from the OS by pid.
pub(crate) async fn outgoing_server_resident_bytes(state: &LLMState, seat: usize) -> u64 {
    let pid = match state.seat(seat).server_process.lock().await.as_ref() {
        Some(child) => child.pid(),
        None => return 0,
    };
    let pid = sysinfo::Pid::from_u32(pid);
    let mut sys = sysinfo::System::new();
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::Some(&[pid]),
        true,
        sysinfo::ProcessRefreshKind::nothing().with_memory(),
    );
    sys.process(pid).map(|p| p.memory()).unwrap_or(0)
}

#[tauri::command]
pub async fn stop_llama_server(
    state: State<'_, LLMState>,
) -> Result<(), String> {
    stop_engine(&state, FIRST).await
}

/// Stop a seat's chat engine.
pub(crate) async fn stop_engine(
    state: &LLMState,
    seat: usize,
) -> Result<(), String> {
    stop_engine_of(state, seat, None).await
}

/// `only`: that engine and no other that has taken its place since.
async fn stop_engine_of(state: &LLMState, seat: usize, only: Option<u32>) -> Result<(), String> {
    let mut server_process = state.seat(seat).server_process.lock().await;
    if only.is_some() && server_process.as_ref().map(|c| c.pid()) != only {
        return Ok(());
    }
    let mut is_running = state.seat(seat).is_server_running.lock().await;
    
    if let Some(child) = server_process.take() {
        log::info!("[LLM] stopping the chat engine");
        child.kill().map_err(|e| format!("Failed to stop server: {}", e))?;
        *is_running = false;
        // No engine, no loaded model: a load that follows names its own
        // when it is up, and one that fails leaves none named.
        *state.seat(seat).current_model.lock().await = None;
        *state.seat(seat).current_mmproj.lock().await = None;
        seat_holds_nothing(seat);
        log::info!("[LLM] the chat engine is stopped");
        // The card is being given back (sub-second by the driver's count,
        // audit 09-13): let it settle, then forget the figure read while
        // this server held it - the loader's sizing reads fresh next.
        tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
        invalidate_vram_cache().await;
    }

    Ok(())
}

// ── Embedding server (second llama-server, for memory retrieval) ────────────
// A separate llama-server process in `--embedding` mode on its own port. Same
// bundled binary as the chat server (no extra download), started on demand and
// CPU-only so it never competes with the chat model for GPU memory.

fn embed_port() -> String { crate::ports::embed().to_string() }

#[derive(Deserialize)]
struct EmbeddingResponse {
    data: Vec<EmbeddingDatum>,
}

#[derive(Deserialize)]
struct EmbeddingDatum {
    embedding: Vec<f32>,
    index: usize,
}

/// The pids LISTENING on `port` in `netstat -ano` output: the local
/// address must end in `:port` and the state must be LISTENING. A line
/// whose FOREIGN address is the port is one of our own client
/// connections and is left alone.
pub(crate) fn netstat_listening_pids(text: &str, port: &str) -> Vec<String> {
    let suffix = format!(":{port}");
    text.lines()
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            // Proto  Local  Foreign  State  PID
            if cols.len() < 5 || cols[0] != "TCP" {
                return None;
            }
            if !cols[1].ends_with(&suffix) || cols[3] != "LISTENING" {
                return None;
            }
            Some(cols[4].to_string())
        })
        .collect()
}

async fn embed_server_ready() -> bool {
    if !helper_is_ours(&OUR_EMBED_SERVER) {
        return false;
    }
    let client = local_http();
    // Bounded: a server that accepted the connection but never answers must
    // read as not ready, not hold every prompt that waits on its recall.
    matches!(
        client
            .get(format!("http://localhost:{}/health", embed_port()))
            .bearer_auth(local_api_key())
            .timeout(std::time::Duration::from_secs(3))
            .send()
            .await,
        Ok(r) if r.status().is_success()
    )
}

async fn stop_embedding_server_inner(state: &LLMState) {
    if let Some(child) = state.embed_process.lock().await.take() {
        let _ = child.kill();
    }
    *state.embed_running.lock().await = false;
    *state.embed_model.lock().await = None;
    *state.embed_place.lock().await = HelperPlace::Cpu;
}

/// Stop the embedding server (frees its RAM). Safe to call when not running.
#[tauri::command]
pub async fn stop_embedding_server(state: State<'_, LLMState>) -> Result<(), String> {
    stop_embedding_server_inner(&state).await;
    Ok(())
}

/// Ensure the embedding server is up and serving `model_filename`. Lazily
/// (re)starts it if it's down or running a different model, then waits for the
/// model to finish loading.
async fn ensure_embedding_server(
    app_handle: &AppHandle,
    state: &State<'_, LLMState>,
    model_filename: &str,
) -> Result<(), String> {
    if crate::is_closing() {
        return Err(CLOSING_NO_START.to_string());
    }
    // The file first, before any stop/port work: a missing model must fail
    // in microseconds, not after spawning netstat and waiting on the port
    // (the Windows beta.16 matrix made thousands of such attempts).
    {
        let models_dir = get_models_dir(app_handle)?;
        if !models_dir.join(model_filename).exists() {
            return Err(format!("Embedding model not downloaded: {}", model_filename));
        }
    }
    // Serialize startup: overlapping embed calls (e.g. recall + indexing) must
    // not both try to start the server - that's what collided on the port.
    let t_lock = std::time::Instant::now();
    let _startup = state.embed_startup.lock().await;
    if t_lock.elapsed().as_secs() >= 2 {
        log::info!("[embed] waited {} ms for another start to finish", t_lock.elapsed().as_millis());
    }

    {
        let running = *state.embed_running.lock().await;
        let same_model = state.embed_model.lock().await.as_deref() == Some(model_filename);
        // The placement it runs under stands while requests are in flight;
        // a changed verdict lands at the first idle start.
        let same_place = *state.embed_place.lock().await == helper_verdict().0
            || EMBED_INFLIGHT.load(std::sync::atomic::Ordering::SeqCst) > 0;
        if running && same_model && same_place {
            // Already serving (or still loading) this model. If ready, done; if
            // still warming up, WAIT for it rather than restarting - a restart
            // races the old process for the port. Only fall through to a real
            // restart if it never becomes ready (genuinely stuck).
            let t_ready = std::time::Instant::now();
            for _ in 0..60 {
                if embed_server_ready().await {
                    return Ok(());
                }
                tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
            }
            log::warn!("[embed] server running but not answering /health after {} ms - restarting it", t_ready.elapsed().as_millis());
        }
    }

    // Real (re)start: stop our tracked process, then claim the port: our own
    // leftover there is ended, anything else is left alone and the server
    // moves to a free port. Then wait for the port to actually release.
    stop_embedding_server_inner(state).await;
    claim_engine_port(app_handle, crate::ports::Engine::Embed).await;
    for _ in 0..20 {
        if tokio::net::TcpStream::connect(format!("127.0.0.1:{}", embed_port()))
            .await
            .is_err()
        {
            break; // port released
        }
        tokio::time::sleep(tokio::time::Duration::from_millis(250)).await;
    }

    let models_dir = get_models_dir(app_handle)?;
    let model_path = models_dir.join(model_filename);
    if !model_path.exists() {
        return Err(format!("Embedding model not downloaded: {}", model_filename));
    }

    // The memory component (embedding_model.rs). CPU-only to spare
    // the chat GPU. `--device none` and not just `-ngl 0`: with layers at 0
    // the Vulkan backend still allocates a device compute buffer, which OOMs
    // on a card the chat model has filled - and llama-server's OOM error
    // path segfaults instead of exiting. Pooling and prefixes are the
    // model's own: embedding_model.rs holds them.
    let mut args = vec![
        // Bare filename + models-dir working directory: absolute paths under
        // a non-ASCII user profile arrive mangled in llama-server's argv.
        "--model".to_string(),
        model_filename.to_string(),
        "--embedding".to_string(),
        "--port".to_string(),
        embed_port().to_string(),
        "--host".to_string(),
        "127.0.0.1".to_string(),
        "--api-key".to_string(),
        local_api_key().to_string(),
        "--ctx-size".to_string(),
        EMBED_CTX.to_string(),
        "--no-webui".to_string(),
        // No text is embedded twice: the engine's store of past prompts
        // would hold nothing of use.
        "--cache-ram".to_string(),
        "0".to_string(),
    ];
    // Pooling comes from the file's own metadata unless the model needs it
    // spelled out (embedding_model::POOLING; bge needed `cls`).
    if let Some(p) = crate::embedding_model::POOLING {
        args.push("--pooling".to_string());
        args.push(p.to_string());
    }
    // Where the verdict puts it: the chat engine on the card, else the
    // bundled engine with the card switched off.
    let mut place = helper_verdict().0;
    let mut device_args = helper_processor_args();
    if place == HelperPlace::Card {
        let d = select_gpu_device_args(app_handle).await;
        if args_force_cpu(&d) {
            place = HelperPlace::Cpu;
        } else {
            device_args = d;
        }
    }
    args.extend(device_args);
    args.extend(["--threads".to_string(), helper_threads().to_string()]);
    if place == HelperPlace::Cpu && !helper_has_ram_room(app_handle, model_filename, EMBED_CTX, "memory model", &EMBED_NO_ROOM_SAID) {
        return Err("Not enough free memory for the memory model right now".to_string());
    }
    let free_before = if place == HelperPlace::Card {
        invalidate_vram_cache().await;
        available_vram_mib(app_handle).await.map(|m| m as f64 / 1024.0)
    } else {
        None
    };
    let cmd = if place == HelperPlace::Card {
        chat_server_command(app_handle, &models_dir)?
    } else {
        bundled_llama_command(app_handle)?.current_dir(models_dir.clone())
    };
    let (mut rx, child) = cmd
        .args(&args)
        .spawn()
        .map_err(|e| format!("Failed to start embedding server: {}", e))?;
    let child_pid = child.pid();
    lower_priority(child_pid);

    helper_started(&OUR_EMBED_SERVER, child_pid);
    *state.embed_process.lock().await = Some(child);
    if crate::is_closing() {
        if let Some(child) = state.embed_process.lock().await.take() {
            let _ = child.kill();
        }
        return Err(CLOSING_NO_START.to_string());
    }
    *state.embed_running.lock().await = true;
    *state.embed_model.lock().await = Some(model_filename.to_string());
    *state.embed_place.lock().await = place;
    println!("[LLM] embedding server started on port {} ({})", embed_port(), place.word());

    tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            match event {
                tauri_plugin_shell::process::CommandEvent::Stderr(line) => {
                    log::info!("[embed-server] {}", String::from_utf8_lossy(&line).trim_end());
                }
                tauri_plugin_shell::process::CommandEvent::Terminated(payload) => {
                    log::warn!("[embed-server] terminated: {:?}", payload.code);
                    helper_ended(&OUR_EMBED_SERVER, child_pid);
                    break;
                }
                _ => {}
            }
        }
    });

    // Wait for the model to load (CPU load of a small embedder is a few seconds).
    for _ in 0..60 {
        if embed_server_ready().await {
            lower_priority(child_pid);
            if place == HelperPlace::Card {
                helper_measure_after_ready(app_handle.clone(), model_filename.to_string(), EMBED_CTX, free_before, "memory model");
            } else {
                helper_ram_measure_after_ready(app_handle.clone(), model_filename.to_string(), EMBED_CTX, child_pid, "memory model");
            }
            return Ok(());
        }
        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
    }
    if place == HelperPlace::Card {
        // The card did not take it: remember that for this machine and
        // come up on the processor instead, now.
        log::warn!("[helpers] memory model did not come up on the card - back to the processor (remembered for 30 days)");
        note_helper_card_failure(app_handle, true);
        let (_, u) = helper_verdict();
        set_helper_verdict((HelperPlace::Cpu, u));
        stop_embedding_server_inner(state).await;
        drop(_startup);
        return Box::pin(ensure_embedding_server(app_handle, state, model_filename)).await;
    }
    Err("Embedding server did not become ready in time".to_string())
}

/// A helper that came up on the card: record what it took (the next
/// verdict uses the measured figure, not the estimate).
fn helper_measure_after_ready(app: AppHandle, model: String, ctx: u64, free_before: Option<f64>, what: &'static str) {
    let Some(before) = free_before else { return };
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        invalidate_vram_cache().await;
        if let Some(after_mib) = available_vram_mib(&app).await {
            let actual = (before - after_mib as f64 / 1024.0).max(0.0);
            let predicted = helper_need_gb(&app, &model, ctx).unwrap_or(0.0);
            log::info!("[helpers] {what} on the card took {actual:.2} GB (estimate {predicted:.2}, {})", vram_figure_source());
            if predicted > 0.0 && actual >= predicted * 0.2 {
                load_calibration_write(&app, &model, LoadCalibration {
                    ctx,
                    kv_q8: false,
                    moe_cpu_layers: None,
                    predicted_gb: predicted,
                    actual_gb: actual,
                    at: chrono_now_secs(),
                });
            }
        }
    });
}

/// Embed a batch of texts → one vector each (same order as input). Lazily
/// starts the embedding server using `model` (the embedding GGUF filename).
#[tauri::command]
pub async fn embed_texts(
    app_handle: AppHandle,
    state: State<'_, LLMState>,
    texts: Vec<String>,
    model: String,
) -> Result<Vec<Vec<f32>>, String> {
    if texts.is_empty() {
        return Ok(vec![]);
    }
    // Timed, so a prompt that waits on its recall can be read in the log.
    let t0 = std::time::Instant::now();
    log::info!("[embed] {} text(s) for '{}'", texts.len(), model);
    if let Err(e) = ensure_embedding_server(&app_handle, &state, &model).await {
        log::warn!("[embed] server not available after {} ms: {e}", t0.elapsed().as_millis());
        return Err(e);
    }
    if t0.elapsed().as_secs() >= 2 {
        log::info!("[embed] server ready after {} ms", t0.elapsed().as_millis());
    }

    // The embedding model runs with a 512-token context and llama-server
    // rejects the WHOLE request when one input is longer ("input (1756
    // tokens) is too large to process") - a long user message embedded as
    // a recall query used to sink every recall in the batch, silently. Cap
    // each text at a token-safe length; for a query the opening carries the
    // meaning, and stored documents are already short chunks/facts.
    const EMBED_MAX_CHARS: usize = 1400;
    let texts: Vec<String> = texts
        .into_iter()
        .map(|t| {
            if t.chars().count() > EMBED_MAX_CHARS {
                log::debug!("[embed] truncating a {}-char input to {}", t.chars().count(), EMBED_MAX_CHARS);
                t.chars().take(EMBED_MAX_CHARS).collect()
            } else {
                t
            }
        })
        .collect();

    // One text is a question someone is waiting on; several are passages
    // or examples being prepared. The server answers in the order asked,
    // so a question that arrived behind a batch of 24 on a processor-run
    // model waited past its limit and the reply went without its search.
    // A batch therefore goes a few texts at a time, and lets any waiting
    // question in before each piece.
    if texts.len() == 1 {
        let _first = Inflight::new(&EMBED_ONE_WAITING);
        return embed_batch(&state, &model, texts).await;
    }
    let kind = if texts[0].starts_with(crate::embedding_model::DOC_PREFIX) {
        "passages"
    } else if texts[0].starts_with(crate::embedding_model::SAID_PREFIX) {
        "sayings"
    } else if texts[0].starts_with(crate::embedding_model::QUERY_PREFIX) {
        "questions"
    } else {
        "plain texts"
    };
    log::info!("[embed] the {} are {kind}; in pieces of {EMBED_PIECE}, a single question first", texts.len());
    let mut out = Vec::with_capacity(texts.len());
    for piece in texts.chunks(EMBED_PIECE) {
        let asked = std::time::Instant::now();
        while EMBED_ONE_WAITING.load(std::sync::atomic::Ordering::SeqCst) > 0 && asked.elapsed() < EMBED_GIVE_WAY {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        out.extend(embed_batch(&state, &model, piece.to_vec()).await?);
    }
    Ok(out)
}

/// How many texts of a batch go to the memory model at once (it has four
/// places), and how long a batch gives way to single questions before it
/// goes on regardless.
const EMBED_PIECE: usize = 4;
const EMBED_GIVE_WAY: std::time::Duration = std::time::Duration::from_secs(20);
static EMBED_ONE_WAITING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

async fn embed_batch(state: &State<'_, LLMState>, model: &str, texts: Vec<String>) -> Result<Vec<Vec<f32>>, String> {
    match embed_request(model, &texts).await {
        Ok(v) => Ok(v),
        Err(EmbedError::TooLarge(_)) | Err(EmbedError::Server(_)) => {
            // One input over the model's 512-token window fails the WHOLE
            // batch (a 900-char passage of dense mathematics is 540 tokens:
            // a real diffusion-models PDF, 2026-09-08). Redo this batch one
            // text at a time, shrinking any text the server still refuses
            // until it fits. The opening of a passage carries its meaning.
            let mut out = Vec::with_capacity(texts.len());
            for t in texts {
                out.push(embed_one_shrinking(model, t).await?);
            }
            Ok(out)
        }
        Err(EmbedError::Other(e)) => {
            // A request that timed out means the server took it and never
            // answered (seen with the helpers being moved while a chat model
            // filled the card): stop it, so the next request starts a fresh
            // one instead of queueing behind a server that has stopped.
            if e.contains("timed out") || e.contains("timeout") {
                log::warn!("[embed] {e} - stopping the embedding server; the next request restarts it");
                stop_embedding_server_inner(state).await;
            }
            Err(e)
        }
    }
}

enum EmbedError {
    /// The server said an input exceeds its batch/context.
    TooLarge(String),
    /// Any other non-success status.
    Server(String),
    /// Transport or parse failure.
    Other(String),
}

async fn embed_request(model: &str, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
    if !helper_is_ours(&OUR_EMBED_SERVER) {
        return Err(EmbedError::Other("The memory model is not running".to_string()));
    }
    let _busy = Inflight::new(&EMBED_INFLIGHT);
    let client = local_http();
    // Bounded: an embedding that never comes back is an error the caller
    // handles (a prompt goes without recall), never a wait with no end. A
    // batch of passages on the processor can take seconds; a minute is room.
    let resp = client
        .post(format!("http://localhost:{}/v1/embeddings", embed_port())).bearer_auth(local_api_key())
        .json(&serde_json::json!({ "model": model, "input": texts }))
        .timeout(std::time::Duration::from_secs(60))
        .send()
        .await
        .map_err(|e| EmbedError::Other(format!("Embedding request failed: {}", e)))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let msg = format!("Embedding server returned {}", status);
        return Err(if body.contains("too large") { EmbedError::TooLarge(msg) } else { EmbedError::Server(msg) });
    }
    let mut parsed: EmbeddingResponse = resp
        .json()
        .await
        .map_err(|e| EmbedError::Other(format!("Failed to parse embedding response: {}", e)))?;
    parsed.data.sort_by_key(|d| d.index);
    Ok(parsed.data.into_iter().map(|d| d.embedding).collect())
}

/// How many texts were embedded from a shortened form since launch. A job
/// that must know whether its own text was shortened reads it before and
/// after embedding that one text.
pub(crate) static EMBEDS_SHORTENED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Embed one text, halving it on each refusal down to a floor.
async fn embed_one_shrinking(model: &str, text: String) -> Result<Vec<f32>, String> {
    let whole = text.chars().count();
    let mut t = text;
    loop {
        match embed_request(model, std::slice::from_ref(&t)).await {
            Ok(mut v) => {
                if t.chars().count() < whole {
                    EMBEDS_SHORTENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                return v.pop().ok_or_else(|| "Embedding server returned no vector".to_string());
            }
            Err(EmbedError::TooLarge(msg)) | Err(EmbedError::Server(msg)) => {
                let n = t.chars().count();
                if n <= 64 {
                    return Err(msg);
                }
                let keep = n / 2;
                log::debug!("[embed] shrinking a {}-char input to {} after: {}", n, keep, msg);
                t = t.chars().take(keep).collect();
            }
            Err(EmbedError::Other(e)) => return Err(e),
        }
    }
}

// ── Utility-model server ────────────────────────────────────────────────────
// A third llama-server running a small GENERATIVE model on its own port, for
// on-device fact extraction + report/code classification. Same bundled binary
// as the chat server (no extra download), started on demand and CPU-only so it
// never competes with the chat model for GPU memory. Optional: when this model
// isn't installed, the caller rides the chat/online model instead.

fn util_port() -> String { crate::ports::util().to_string() }

async fn util_server_ready() -> bool {
    if !helper_is_ours(&OUR_UTIL_SERVER) {
        return false;
    }
    let client = local_http();
    matches!(
        client.get(format!("http://localhost:{}/health", util_port())).bearer_auth(local_api_key()).send().await,
        Ok(r) if r.status().is_success()
    )
}

async fn stop_utility_server_inner(state: &LLMState) {
    if let Some(child) = state.util_process.lock().await.take() {
        let _ = child.kill();
    }
    *state.util_running.lock().await = false;
    *state.util_model.lock().await = None;
    *state.util_place.lock().await = HelperPlace::Cpu;
}

/// Stop the utility server (frees its RAM). Safe to call when not running.
#[tauri::command]
pub async fn stop_utility_server(state: State<'_, LLMState>) -> Result<(), String> {
    stop_utility_server_inner(&state).await;
    Ok(())
}

/// Ensure the utility server is up and serving `model_filename`. Lazily
/// (re)starts it if it's down or running a different model, then waits for the
/// model to finish loading. Same startup serialization + orphaned-port guard as
/// the embedding server.
async fn ensure_utility_server(
    app_handle: &AppHandle,
    state: &State<'_, LLMState>,
    model_filename: &str,
) -> Result<(), String> {
    // The file first, before any stop/port work: a missing model must fail
    // in microseconds, not after spawning netstat and waiting on the port
    // (the Windows beta.16 matrix made thousands of such attempts).
    {
        let models_dir = get_models_dir(app_handle)?;
        if !models_dir.join(model_filename).exists() {
            return Err(format!("Utility model not downloaded: {}", model_filename));
        }
    }
    let _startup = state.util_startup.lock().await;

    {
        let running = *state.util_running.lock().await;
        let same_model = state.util_model.lock().await.as_deref() == Some(model_filename);
        let same_place = *state.util_place.lock().await == helper_verdict().1
            || UTIL_INFLIGHT.load(std::sync::atomic::Ordering::SeqCst) > 0;
        if running && same_model && same_place {
            for _ in 0..120 {
                if util_server_ready().await {
                    return Ok(());
                }
                tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
            }
        }
    }

    stop_utility_server_inner(state).await;
    claim_engine_port(app_handle, crate::ports::Engine::Util).await;
    for _ in 0..20 {
        if tokio::net::TcpStream::connect(format!("127.0.0.1:{}", util_port()))
            .await
            .is_err()
        {
            break;
        }
        tokio::time::sleep(tokio::time::Duration::from_millis(250)).await;
    }

    let models_dir = get_models_dir(app_handle)?;
    let model_path = models_dir.join(model_filename);
    if !model_path.exists() {
        return Err(format!("Utility model not downloaded: {}", model_filename));
    }

    // Small generative model for extraction + classification. CPU-only to
    // spare the chat GPU - `--device none` and not just `-ngl 0`, because
    // the Vulkan backend still allocates a device compute buffer at zero
    // layers, which OOMs on a card the chat model has filled and trips a
    // segfault in llama-server's OOM error path. Reasoning off (these tasks
    // don't reason); modest context fits the extraction prompt + one turn.
    let mut args = vec![
        // Bare filename + models-dir working directory (same rationale as
        // the chat and embedding servers).
        "--model".to_string(),
        model_filename.to_string(),
        "--port".to_string(),
        util_port().to_string(),
        "--host".to_string(),
        "127.0.0.1".to_string(),
        "--api-key".to_string(),
        local_api_key().to_string(),
        "--ctx-size".to_string(),
        "4096".to_string(),
        "--reasoning".to_string(),
        reasoning_flag_for(Some(model_filename)).to_string(),
        "--no-webui".to_string(),
        // The engine keeps the states of past prompts in memory, up to
        // 8 GB unless told otherwise. Every task here is asked once and
        // never comes back, so the store only grows (measured: about
        // 70 MB a minute while document cards were written). Off.
        "--cache-ram".to_string(),
        "0".to_string(),
    ];
    let mut place = helper_verdict().1;
    let mut device_args = helper_processor_args();
    if place == HelperPlace::Card {
        let d = select_gpu_device_args(app_handle).await;
        if args_force_cpu(&d) {
            place = HelperPlace::Cpu;
        } else {
            device_args = d;
        }
    }
    args.extend(device_args);
    args.extend(["--threads".to_string(), helper_threads().to_string()]);
    if place == HelperPlace::Cpu && !helper_has_ram_room(app_handle, model_filename, UTIL_CTX, "helper model", &UTIL_NO_ROOM_SAID) {
        return Err("Not enough free memory for the helper model right now".to_string());
    }
    let free_before = if place == HelperPlace::Card {
        invalidate_vram_cache().await;
        available_vram_mib(app_handle).await.map(|m| m as f64 / 1024.0)
    } else {
        None
    };
    let cmd = if place == HelperPlace::Card {
        chat_server_command(app_handle, &models_dir)?
    } else {
        bundled_llama_command(app_handle)?.current_dir(models_dir.clone())
    };
    let (mut rx, child) = cmd
        .args(&args)
        .spawn()
        .map_err(|e| format!("Failed to start utility server: {}", e))?;
    let child_pid = child.pid();
    lower_priority(child_pid);

    helper_started(&OUR_UTIL_SERVER, child_pid);
    *state.util_process.lock().await = Some(child);
    if crate::is_closing() {
        if let Some(child) = state.util_process.lock().await.take() {
            let _ = child.kill();
        }
        return Err(CLOSING_NO_START.to_string());
    }
    *state.util_running.lock().await = true;
    *state.util_model.lock().await = Some(model_filename.to_string());
    *state.util_place.lock().await = place;
    println!("[LLM] utility server started on port {} ({})", util_port(), place.word());

    tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            match event {
                tauri_plugin_shell::process::CommandEvent::Stderr(line) => {
                    log::info!("[util-server] {}", String::from_utf8_lossy(&line).trim_end());
                }
                tauri_plugin_shell::process::CommandEvent::Terminated(payload) => {
                    log::warn!("[util-server] terminated: {:?}", payload.code);
                    helper_ended(&OUR_UTIL_SERVER, child_pid);
                    break;
                }
                _ => {}
            }
        }
    });

    // CPU load of a ~2 GB model is a few seconds; allow generous headroom.
    for _ in 0..120 {
        if util_server_ready().await {
            lower_priority(child_pid);
            if place == HelperPlace::Card {
                helper_measure_after_ready(app_handle.clone(), model_filename.to_string(), UTIL_CTX, free_before, "helper model");
            } else {
                helper_ram_measure_after_ready(app_handle.clone(), model_filename.to_string(), UTIL_CTX, child_pid, "helper model");
            }
            return Ok(());
        }
        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
    }
    if place == HelperPlace::Card {
        log::warn!("[helpers] helper model did not come up on the card - back to the processor (remembered for 30 days)");
        note_helper_card_failure(app_handle, false);
        let (e, _) = helper_verdict();
        set_helper_verdict((e, HelperPlace::Cpu));
        stop_utility_server_inner(state).await;
        drop(_startup);
        return Box::pin(ensure_utility_server(app_handle, state, model_filename)).await;
    }
    Err("Utility server did not become ready in time".to_string())
}

/// One-shot generation on the utility server → the full text (non-streamed).
/// Lazily starts the server with `model` (the utility GGUF filename). An optional
/// Held for the whole of a warm-up. A real turn takes it for an instant
/// before it sends, so it WAITS for the warm-up and then hits the cache
/// instead of racing it: on a 2-core Mac the two processed the same 481
/// tokens side by side, 90 s each, and the warm-up's work was thrown away
/// (task 0 cancelled) - the first reply took three minutes.
static WARM_IN_FLIGHT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One request at a time on each local server. Every server keeps four
/// slots over ONE unified cache, so two requests together can exceed the
/// window while each alone fits: 10,323 + 6,144 tokens on a 16,384-token
/// session (both failed, 09-20); three ~1,390-token extractions on the
/// 4,096-token helper (09-21). One at a time, each sees the whole window;
/// the slots still keep their cached prefixes for the next turn. Held for
/// the whole of a request, its streamed reply included.
pub(crate) static CHAT_ONE_AT_A_TIME: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
pub(crate) static UTIL_ONE_AT_A_TIME: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// Turns of the PERSON running on the local chat server right now.
/// Background work that rides the chat model (memory extraction when no
/// helper model is installed) waits for zero: side by side they share the
/// same few cores and both crawl (a 965-token extraction ran 233 s beside
/// a reply on a 2-core Mac).
static FOREGROUND_TURNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Is a reply of the person's being written, or about to be, on this
/// engine? Work that would change the loaded model asks first.
pub(crate) fn person_turn_in_flight(state: &LLMState) -> bool {
    FOREGROUND_TURNS.load(std::sync::atomic::Ordering::SeqCst) > 0 || state.live_streams.count() > 0
}
/// How long a load waits for replies in progress before it goes ahead
/// anyway (the UI's own ceiling is 150 s).
const FOREGROUND_SWAP_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// A load's place in the line of replies. A load ends the running engine,
/// so it waits for the reply in progress, whoever asked for it (the chat,
/// another program through the endpoint, a project's agent, memory's own
/// work), and keeps its place until the new engine is up: no reply starts
/// on an engine that is about to be ended. Bounded: a reply that never
/// ends does not hold a load for good. None when the wait ran out.
async fn load_takes_its_turn(filename: &str) -> Option<tokio::sync::SemaphorePermit<'static>> {
    if let Ok(turn) = CHAT_ONE_AT_A_TIME.try_acquire() {
        return Some(turn);
    }
    log::info!("[LLM] load of '{filename}' waits for the reply in progress");
    let waited = std::time::Instant::now();
    match tokio::time::timeout(FOREGROUND_SWAP_WAIT, CHAT_ONE_AT_A_TIME.acquire()).await {
        Ok(Ok(turn)) => {
            log::info!("[LLM] load of '{filename}' goes ahead after {} ms: the reply has ended", waited.elapsed().as_millis());
            Some(turn)
        }
        _ => {
            log::warn!("[LLM] load of '{filename}' goes ahead after {} s with a reply still in progress", waited.elapsed().as_secs());
            None
        }
    }
}

/// The conversation room a load takes when it may take `at_most` (0: no
/// limit): what the sizing gave, held to the limit, and never under what a
/// turn asked the load to reach (`at_least`).
pub(crate) fn room_beside(sized: u64, at_least: u64, at_most: u64) -> u64 {
    if at_most == 0 {
        return sized;
    }
    sized.min(at_most.max(at_least))
}

/// Is `model` loaded right now, in either seat?
pub(crate) async fn loaded_is(state: &LLMState, model: &str) -> bool {
    seat_with(state, model).await.is_some()
}

/// What a background request does when its model is not the loaded one.
#[derive(Debug, PartialEq)]
pub(crate) enum BackgroundChoice {
    /// Run on this (loaded, healthy) model instead.
    Serve(String),
    /// Nothing is up: do not load for work nobody is waiting on.
    StepAside,
}

/// Background work (memory keeping, titles, tidying) is model-agnostic
/// enough to ride whatever is loaded; it must never move the engine.
pub(crate) fn background_model_choice(wanted: &str, current: Option<&str>, healthy: bool) -> BackgroundChoice {
    match current {
        Some(cur) if healthy && !cur.is_empty() => {
            if cur == wanted { BackgroundChoice::Serve(wanted.to_string()) } else { BackgroundChoice::Serve(cur.to_string()) }
        }
        _ => BackgroundChoice::StepAside,
    }
}
struct ForegroundTurn;
impl ForegroundTurn {
    fn start() -> Self {
        FOREGROUND_TURNS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        ForegroundTurn
    }
}
impl Drop for ForegroundTurn {
    fn drop(&mut self) {
        FOREGROUND_TURNS.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Warm the chat server's prompt cache with an AI's instructions right
/// after a load, so the first real question only pays for its own words.
/// A one-token request straight to llama-server (not the streaming path,
/// so no writing-speed sample is recorded; the reading speed is noted).
/// Silent no-op when nothing is serving.
#[tauri::command]
pub async fn warm_chat_prompt(app: AppHandle, state: State<'_, LLMState>, system: String) -> Result<u64, String> {
    if !*state.first().is_server_running.lock().await || system.trim().is_empty() {
        return Ok(0);
    }
    if state.first().spawned_backend.lock().await.as_deref() == Some("mlx") {
        return Ok(0); // the MLX preview keeps its own cache rules
    }
    let body = serde_json::json!({
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": "Hi" }
        ],
        "max_tokens": 1,
        "stream": false,
        "cache_prompt": true
    });
    // No chat server of ours to warm: the persona and memory in this prompt
    // go to nobody else's program on that port.
    if !our_chat_server_is_up() {
        return Ok(0);
    }
    // A turn already running: its own prefix is being computed - do not
    // add a second copy of the same work beside it.
    if FOREGROUND_TURNS.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        log::info!("[LLM] warm-up skipped - a turn is already running");
        return Ok(0);
    }
    let _warming = WARM_IN_FLIGHT.lock().await;
    let _turn = CHAT_ONE_AT_A_TIME.acquire().await.map_err(|e| e.to_string())?;
    let started = std::time::Instant::now();
    let resp = local_http()
        .post(format!("http://localhost:{}/v1/chat/completions", chat_port())).bearer_auth(local_api_key())
        .timeout(std::time::Duration::from_secs(120))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("warm request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("warm request returned {}", resp.status()));
    }
    let parsed: serde_json::Value = resp.json().await.unwrap_or_default();
    let tokens = parsed["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
    // How fast this model reads here, known before the first question:
    // what memory gives that question is sized by it.
    if let Some(model) = state.first().current_model.lock().await.clone() {
        crate::read_speed::note(&app, &model, parsed["timings"]["prompt_per_second"].as_f64(), parsed["timings"]["prompt_n"].as_u64());
    }
    log::info!(
        "[LLM] warmed the AI's instructions: {tokens} tokens in {} ms",
        started.elapsed().as_millis()
    );
    Ok(tokens)
}

/// GBNF `grammar` constrains the output (extraction JSON / classifier one-word).
#[tauri::command]
pub async fn utility_chat(
    app_handle: AppHandle,
    state: State<'_, LLMState>,
    model: String,
    system: String,
    user: String,
    grammar: Option<String>,
    max_tokens: u32,
    yields: Option<bool>,
) -> Result<String, String> {
    let _ = state;
    // A grammar means a fixed-form answer - the routing classifier's two
    // words, memory extraction's lines: greedy, so the same message gets the
    // same verdict on every run and every machine (10-20: at 0.7 the Windows
    // matrix read "debug my sourdough starter" as CODE, Linux as GENERAL).
    // Free prose (summaries, portraits) keeps its warmth.
    let temperature = if grammar.is_some() { 0.0 } else { 0.7 };
    if yields != Some(true) {
        return memory_complete(&app_handle, &model, &system, &user, grammar.as_deref(), max_tokens, temperature).await;
    }
    // Work nobody waits on: dropped when the person asks something (the
    // request to the helper closes, and the helper ends that task).
    tokio::select! {
        done = memory_complete(&app_handle, &model, &system, &user, grammar.as_deref(), max_tokens, temperature) => done,
        _ = STEP_ASIDE.notified() => Err("set aside for the person's question".to_string()),
    }
}

/// Told when the person asks something: helper work that yields ends now.
static STEP_ASIDE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// The person has just asked something: helper work marked as yielding
/// (a document's card) is dropped, so their question's search and reply do
/// not wait behind it.
#[tauri::command]
pub fn helper_step_aside() {
    // Asking is being here: background work that waits for the person to
    // be away waits from this moment, not from when the reply starts.
    crate::machine::note_activity();
    STEP_ASIDE.notify_waiters();
}

/// One memory-work completion through the memory slot (the memory design
/// §7): the warm chat model when it grades high enough, else the helper
/// (`fallback_model`, started if needed). Never a load, never online. The
/// helper command above and dreaming's model-assisted steps both use it.
pub(crate) async fn memory_complete(
    app_handle: &AppHandle,
    fallback_model: &str,
    system: &str,
    user: &str,
    grammar: Option<&str>,
    max_tokens: u32,
    temperature: f32,
) -> Result<String, String> {
    use tauri::Manager;
    let task = if grammar.is_some() || max_tokens <= 64 { "memory-precision" } else { "memory-prose" };
    let pick = crate::memory_slot::pick(app_handle, task);
    let (port, model) = if pick.via == "loaded" {
        log::info!("[LLM] memory work on the loaded model: {}", pick.reason);
        (chat_port(), pick.model.clone())
    } else {
        let state = app_handle.state::<LLMState>();
        ensure_utility_server(app_handle, &state, fallback_model).await?;
        (util_port(), fallback_model.to_string())
    };
    let _busy = Inflight::new(&UTIL_INFLIGHT);

    let mut body = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ],
        "max_tokens": max_tokens,
        "temperature": temperature,
        "stream": false,
        "cache_prompt": true,
        // The same stops as chat: the chat model stands in here when the
        // helper is missing, and its turn closer leaked into the memory
        // portrait without them.
        "stop": chat_stop_strings(&model)
    });
    if let Some(g) = grammar {
        body["grammar"] = serde_json::Value::String(g.to_string());
    }

    let _turn = UTIL_ONE_AT_A_TIME.acquire().await.map_err(|e| e.to_string())?;
    let client = local_http();
    let resp = client
        .post(format!("http://localhost:{}/v1/chat/completions", port)).bearer_auth(local_api_key())
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Utility request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Utility server returned {}", resp.status()));
    }

    let parsed: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse utility response: {}", e))?;
    Ok(completion_text(&parsed))
}

/// The text a non-streamed completion answered with. A model whose template
/// always opens a thinking block (Qwen3.5-4B-Opus-Distilled, 2026-10-12)
/// ignores `--reasoning off`; the server then files everything it wrote,
/// grammar-forced word included, under `reasoning_content` and leaves
/// `content` empty - which read as "nothing extracted" / NEITHER. Read the
/// field the server filled: content first, else the reasoning. Format, not
/// a model name.
pub fn completion_text(v: &serde_json::Value) -> String {
    let m = &v["choices"][0]["message"];
    let content = m["content"].as_str().unwrap_or("").trim();
    if !content.is_empty() {
        return strip_turn_markers(content);
    }
    strip_turn_markers(m["reasoning_content"].as_str().unwrap_or("").trim())
}

/// The Apple Silicon chip name ("Apple M2"), for the system-info GPU field.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn mac_chip_name() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "Apple Silicon".to_string())
}

/// One line for a set of cards: a single card by name; several of one kind
/// as "2× <name>"; mixed cards each by name with their size, biggest first.
pub(crate) fn gpu_summary_name(cards: &[(String, u64)]) -> String {
    let gib = |b: u64| b as f64 / 1024_f64.powi(3);
    let mut kinds: Vec<(String, u64, usize)> = Vec::new();
    for (n, v) in cards {
        match kinds.iter_mut().find(|(k, _, _)| k == n) {
            Some(k) => k.2 += 1,
            None => kinds.push((n.clone(), *v, 1)),
        }
    }
    kinds.sort_by(|a, b| b.1.cmp(&a.1));
    match kinds.as_slice() {
        [] => String::new(),
        [(n, _, 1)] => n.clone(),
        [(n, _, c)] => format!("{c}× {n}"),
        many => many
            .iter()
            .map(|(n, v, c)| if *c > 1 { format!("{c}× {n} ({:.0} GB each)", gib(*v)) } else { format!("{n} ({:.0} GB)", gib(*v)) })
            .collect::<Vec<_>>()
            .join(" + "),
    }
}

/// The size of the biggest card, as last read (`get_gpu_info`); 0 before
/// the first read and on a computer with no card.
#[cfg_attr(all(target_os = "macos", target_arch = "aarch64"), allow(dead_code))]
static CARD_TOTAL_MIB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The size of the card models are sized against, in GB, when it has been
/// read: no figure for free memory on it can be larger.
pub(crate) fn card_total_gb() -> Option<f64> {
    match CARD_TOTAL_MIB.load(std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        mib => Some(mib as f64 / 1024.0),
    }
}

/**
 * Get GPU information using Vulkan
 */
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]

fn get_gpu_info() -> (Option<String>, Option<f64>) {
    use ash::{vk, Entry};
    use std::ffi::CStr;

    // Try to initialize Vulkan
    let entry = match unsafe { Entry::load() } {
        Ok(entry) => entry,
        Err(_) => return (None, None),
    };

    // Create Vulkan instance
    let app_info = vk::ApplicationInfo::default()
        .api_version(vk::make_api_version(0, 1, 0, 0));

    let create_info = vk::InstanceCreateInfo::default()
        .application_info(&app_info);

    let instance = match unsafe { entry.create_instance(&create_info, None) } {
        Ok(instance) => instance,
        Err(_) => return (None, None),
    };

    // Enumerate physical devices
    let physical_devices = match unsafe { instance.enumerate_physical_devices() } {
        Ok(devices) => devices,
        Err(_) => {
            unsafe { instance.destroy_instance(None) };
            return (None, None);
        }
    };

    if physical_devices.is_empty() {
        unsafe { instance.destroy_instance(None) };
        return (None, None);
    }

    // Gather every device: (type, name, device-local VRAM bytes)
    let mut all: Vec<(vk::PhysicalDeviceType, String, u64)> = Vec::new();
    for &device in &physical_devices {
        let props = unsafe { instance.get_physical_device_properties(device) };
        let mem = unsafe { instance.get_physical_device_memory_properties(device) };
        let name = unsafe {
            CStr::from_ptr(props.device_name.as_ptr())
                .to_string_lossy()
                .into_owned()
        };
        let mut vram = 0u64;
        for i in 0..mem.memory_heap_count as usize {
            let heap = mem.memory_heaps[i];
            if heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL) {
                vram += heap.size;
            }
        }
        all.push((props.device_type, name, vram));
    }
    unsafe { instance.destroy_instance(None) };

    // Report the DISCRETE pool when present - this matches the offload
    // device-selection policy (integrated GPUs are excluded when a discrete one
    // exists), and VRAM is SUMMED so multi-GPU sizing reflects the pooled
    // capacity we actually use. Falls back to the best single device otherwise.
    let discrete: Vec<&(vk::PhysicalDeviceType, String, u64)> = all
        .iter()
        .filter(|(t, _, _)| *t == vk::PhysicalDeviceType::DISCRETE_GPU)
        .collect();

    let selected: Vec<&(vk::PhysicalDeviceType, String, u64)> = if !discrete.is_empty() {
        discrete
    } else {
        let priority = |t: vk::PhysicalDeviceType| match t {
            vk::PhysicalDeviceType::VIRTUAL_GPU => 3,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
            vk::PhysicalDeviceType::CPU => 0,
            _ => 1,
        };
        match all.iter().max_by_key(|(t, _, _)| priority(*t)) {
            Some(d) => vec![d],
            None => return (None, None),
        }
    };

    // The figure the app sizes with is ONE card's: the engine loads a
    // model onto the biggest card (a 23 GB model split across mismatched
    // cards would be slower than the big card alone - a three-card
    // Blackwell box measured 174 tok/s on its RTX PRO 6000 alone). A
    // pooled sum credited that box with 128.9 GB nobody could use. The
    // name lists every distinct card with its own size - "2× RTX 5060 Ti"
    // named the FIRST card twice on a box with one of them.
    let biggest_gb = selected.iter().map(|(_, _, v)| *v).max().unwrap_or(0) as f64 / 1024_f64.powi(3);
    CARD_TOTAL_MIB.store((biggest_gb * 1024.0) as u64, std::sync::atomic::Ordering::Relaxed);
    let name = gpu_summary_name(&selected.iter().map(|(_, n, v)| (n.clone(), *v)).collect::<Vec<_>>());
    log::info!(
        "[LLM] GPU detected: {} - {:.1} GB on the biggest card is what models are sized against ({} device(s))",
        name,
        biggest_gb,
        selected.len()
    );

    (Some(name), Some(biggest_gb))
}

/// Test builds only: a graphics card memory size to pretend, in GB
/// (`YOAI_TEST_PRETEND_VRAM_GB`), so the welcome step and the catalog can
/// be seen as on a computer with a larger card. It changes what is
/// recommended, never how a model is loaded. Always `None` in a release.
pub(crate) fn pretend_vram_gb() -> Option<f64> {
    #[cfg(feature = "e2e")]
    {
        std::env::var("YOAI_TEST_PRETEND_VRAM_GB")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| *v > 0.0)
    }
    #[cfg(not(feature = "e2e"))]
    {
        None
    }
}

/// Test builds only: a main memory size to pretend, in GB
/// (`YOAI_TEST_PRETEND_RAM_GB`), beside `pretend_vram_gb`: a larger card
/// is only recommended for when the computer's memory can stage the file.
pub(crate) fn pretend_ram_gb() -> Option<f64> {
    #[cfg(feature = "e2e")]
    {
        std::env::var("YOAI_TEST_PRETEND_RAM_GB")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| *v > 0.0)
    }
    #[cfg(not(feature = "e2e"))]
    {
        None
    }
}

/**
 * Get system information (RAM, CPU, OS, GPU, VRAM)
 */
#[tauri::command]
pub fn get_system_info() -> Result<SystemInfo, String> {
    use sysinfo::System;
    
    let mut sys = System::new_all();
    sys.refresh_all();
    
    let total_memory = sys.total_memory();
    let used_memory = sys.used_memory();
    let total_memory_gb = total_memory as f64 / (1024_f64.powi(3));
    let used_memory_gb = used_memory as f64 / (1024_f64.powi(3));
    let available_memory_gb = available_memory_bytes() as f64 / (1024_f64.powi(3));
    let (total_memory_gb, available_memory_gb) = match pretend_ram_gb() {
        Some(gb) => (gb, gb * 0.85),
        None => (total_memory_gb, available_memory_gb),
    };
    
    // Get GPU info via Vulkan. Apple Silicon has NO Vulkan (get_gpu_info
    // returns nothing there), but its GPU shares unified memory - so report
    // the chip as the GPU with a conservative slice of RAM as its budget,
    // mirroring Metal's recommendedMaxWorkingSetSize (~65% of RAM on 8GB
    // machines, ~75% above). Without this, an M-series Mac looks CPU-only,
    // the 7GB desktop RAM reserve marks every model too big, and the welcome
    // screen falls through to a wild fallback pick.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    let (gpu_name, total_vram_gb) = (
        Some(mac_chip_name()),
        Some(if total_memory_gb <= 8.5 {
            total_memory_gb * 0.65
        } else {
            total_memory_gb * 0.75
        }),
    );
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    let (gpu_name, total_vram_gb) = get_gpu_info();
    let (gpu_name, total_vram_gb) = match pretend_vram_gb() {
        Some(gb) => (Some(gpu_name.unwrap_or_else(|| "Test graphics card".to_string())), Some(gb)),
        None => (gpu_name, total_vram_gb),
    };
    // How many discrete cards the engine last saw (0 until a probe ran).
    let gpu_count = discrete_card_count();

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    let gpu_integrated = false;
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    let gpu_integrated = gpu_name.as_deref().map(is_integrated_gpu).unwrap_or(false);

    Ok(SystemInfo {
        total_memory_gb,
        used_memory_gb,
        available_memory_gb,
        cpu_count: sys.cpus().len(),
        cpu_brand: sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_default(),
        os_name: System::name().unwrap_or_else(|| "Unknown".to_string()),
        os_version: System::os_version().unwrap_or_else(|| "Unknown".to_string()),
        gpu_name,
        total_vram_gb,
        gpu_integrated,
        gpu_count,
    })
}

/**
 * List downloaded models in the models directory
 */
#[tauri::command]
pub async fn list_local_models(
    app_handle: AppHandle,
) -> Result<Vec<LocalModel>, String> {
    let models_dir = get_models_dir(&app_handle)?;
    
    let mut models = Vec::new();
    
    // Read directory
    let entries = std::fs::read_dir(&models_dir)
        .map_err(|e| format!("Failed to read models directory: {}", e))?;
    
    for entry in entries {
        // One entry that cannot be read is passed over, never the whole
        // folder: a link to a model on a drive that is not plugged in (or a
        // file removed while the folder is read) made this fail, and the app
        // then held no model at all beside good ones (12-16).
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        
        // Only include .gguf files
        if path.extension().and_then(|s| s.to_str()) == Some("gguf") {
            let metadata = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(e) => {
                    log::warn!("[LLM] models folder: {} cannot be read ({e}) - passed over", path.file_name().and_then(|s| s.to_str()).unwrap_or("an entry"));
                    continue;
                }
            };
            
            let size_bytes = metadata.len();
            
            let filename = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();

            // Skip capability dependencies that live in the same dir but aren't
            // chat models: vision projectors (mmproj) and embedding models (bge).
            // They must never appear in the model picker or as a routing candidate.
            if filename.to_lowercase().contains("mmproj") {
                continue;
            }
            // Speed-up drafts ride beside their model; never a chat model.
            if is_draft_file(&models_dir, &filename) {
                continue;
            }
            // The document reader is a component with its own card, never a chat model.
            if crate::doc_reader::is_reader_file(&filename) {
                continue;
            }
            // One bounded header read decides everything below: a readable
            // header upgrades the labels, a damaged file is listed AS damaged
            // (so the user can see and delete it), an unsupported-but-intact
            // file just keeps its filename labels.
            let (meta, mut damaged) = match crate::gguf::read_meta_classified(&path) {
                Ok(m) => (Some(m), None),
                Err(crate::gguf::MetaError::Damaged(reason)) => {
                    log::warn!("[LLM] damaged model file {filename}: {reason}");
                    (None, Some(reason))
                }
                Err(crate::gguf::MetaError::Unsupported(_)) => (None, None),
            };
            if meta.as_ref().is_some_and(|m| m.is_embedding()) {
                continue;
            }
            // Shards of a sharded model: the first shard IS the model (its
            // size is the whole set; a missing or damaged sibling makes the
            // set unusable and says so); the other shards are parts - never
            // listed on their own.
            if meta.as_ref().is_some_and(|m| m.is_secondary_shard()) {
                continue;
            }
            let mut shard_count: Option<u32> = None;
            let mut size_bytes = size_bytes;
            if let Some(m) = meta.as_ref().filter(|m| m.split_count > 1) {
                shard_count = Some(m.split_count);
                size_bytes = m.total_bytes;
                let sibs = crate::gguf::shard_paths(&path, m.split_count);
                let missing: Vec<u32> = sibs
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| !p.exists())
                    .map(|(i, _)| i as u32 + 1)
                    .collect();
                if !missing.is_empty() {
                    damaged = Some(format!(
                        "incomplete: missing part{} {} of {}",
                        if missing.len() == 1 { "" } else { "s" },
                        missing.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", "),
                        m.split_count
                    ));
                } else if let Some(bad) = sibs.iter().skip(1).find_map(|p| crate::gguf::damage(p)) {
                    damaged = Some(format!("a part of this model is damaged ({bad})"));
                }
            }
            let size_gb = size_bytes as f64 / (1024_f64.powi(3));

            // Quant/param labels: start from the filename, then upgrade with the
            // GGUF header where it's better - the exact quant from `file_type`,
            // and `size_label` as a fallback when the filename has no numeric
            // param tag (e.g. "E2B"/"E4B" names the filename parser can't read).
            let (mut param_size, mut quant) = parse_model_info(&filename);
            if let Some(meta) = &meta {
                let gq = meta.quant_label();
                if gq != "Unknown" {
                    quant = gq.to_string();
                }
                if param_size == "Unknown" {
                    let s = meta.size_label.trim();
                    if s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                        param_size = s.to_uppercase();
                    }
                }
            }

            models.push(LocalModel {
                name: filename.clone(),
                size: format!("{:.1}GB", size_gb),
                size_bytes,
                parameter_size: param_size,
                quantization: quant,
                modified_at: metadata.modified().ok().map(|t| format!("{:?}", t)),
                damaged,
                shard_count,
                draft: model_draft_for(&models_dir, &filename).map(|d| d.draft),
                sha256: crate::model_hash::get(&app_handle, &filename),
            });
        }
    }
    
    // Sort by size (largest first)
    models.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    
    Ok(models)
}

/**
 * Parse model information from filename using regex.
 * Extracts parameter size (e.g. "3.8B", "0.8B", "27B") and quantization (e.g. "Q4_K_M", "Q5_0").
 * Examples:
 *   "Phi-4-mini-instruct-Q4_K_M.gguf"           → ("3.8B", "Q4_K_M")  - via known model lookup
 *   "Qwen3.5-2B-Q4_K_M.gguf"                    → ("2B", "Q4_K_M")
 *   "DeepSeek-R1-0528-Qwen3-8B-Q4_K_M.gguf"     → ("8B", "Q4_K_M")
 */
fn parse_model_info(filename: &str) -> (String, String) {
    let lower = filename.to_lowercase();

    // Extract parameter size - look for patterns like "0.8b", "3.8b", "27b"
    // Use regex-like matching: find a number (with optional decimal) followed by 'b'
    // but NOT preceded by another letter (to avoid matching "q4_k_m" as "4b")
    let param_size = {
        let mut found = String::from("Unknown");
        let chars: Vec<char> = lower.chars().collect();
        for i in 0..chars.len() {
            // Must start with a digit or be preceded by a non-alphanumeric char
            if !chars[i].is_ascii_digit() { continue; }
            if i > 0 && chars[i - 1].is_ascii_alphabetic() { continue; }

            // Read the number (with optional decimal)
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                j += 1;
            }

            // Must be followed by 'b' (case-insensitive)
            if j < chars.len() && chars[j] == 'b' {
                let num_str: String = chars[i..j].iter().collect();
                // Verify it's a valid number
                if num_str.parse::<f64>().is_ok() {
                    found = format!("{}B", num_str.to_uppercase());
                    // Prefer larger matches later in the string (parameter size
                    // usually comes after version numbers like "3.5" in "Qwen3.5-9B")
                }
            }
        }
        found
    };

    // Extract quantization - look for Q followed by a number and optional suffix
    let quant = {
        let mut found = String::from("Unknown");
        // Common patterns: Q4_K_M, Q4_K_S, Q5_0, Q6_K, Q8_0, etc.
        let parts: Vec<&str> = lower.split(|c: char| c == '-' || c == '.' || c == '_').collect();
        for (i, part) in parts.iter().enumerate() {
            if part.starts_with('q') && part.len() >= 2 && part.chars().nth(1).map_or(false, |c| c.is_ascii_digit()) {
                // Collect this part and any following underscore-connected parts (e.g., q4_k_m)
                let mut quant_parts = vec![*part];
                // Check if the original filename has underscore-connected parts after this
                let re_lower = &lower;
                if let Some(pos) = re_lower.find(part) {
                    let after = &re_lower[pos..];
                    // Find the full quantization string (e.g., "q4_k_m")
                    let end = after.find(|c: char| c == '-' || c == '.').unwrap_or(after.len());
                    found = after[..end].to_uppercase();
                }
                break;
            }
        }
        found
    };

    (param_size, quant)
}

/// Filenames with an in-flight `download_model` - prevents two concurrent
/// downloads writing the same `.part` (corruption), and lets the UI reattach to a
/// download in progress after the user navigates away.
fn downloading_set() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static S: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    S.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// RAII: clears the in-flight mark on every return path of `download_model`.
struct DownloadGuard(String);
impl Drop for DownloadGuard {
    fn drop(&mut self) {
        if let Ok(mut s) = downloading_set().lock() {
            s.remove(&self.0);
        }
        if let Ok(mut p) = progress_map().lock() {
            p.remove(&self.0);
        }
    }
}

/// Bytes so far / total for every in-flight download, so a surface that
/// reattaches (navigated away and back) shows the real figure at once
/// instead of waiting for the next whole-percent event - on a 17 GB file a
/// percent is ~170 MB, long enough to read as "stuck at Downloading..".
/// Is any download in flight whose key starts with `prefix`? Lets a
/// directory-shaped artifact answer "still downloading" across UI
/// remounts (the per-file keys are "<dir>/<file>").
pub(crate) fn any_download_in_flight_under(prefix: &str) -> bool {
    downloading_set()
        .lock()
        .map(|s| s.iter().any(|k| k.starts_with(prefix)))
        .unwrap_or(false)
}

/// Live (downloaded, total) of one in-flight download, for surfaces that
/// aggregate several files into one bar (MLX artifacts).
pub(crate) fn download_progress_of(filename: &str) -> Option<(u64, u64)> {
    progress_map().lock().ok()?.get(filename).copied()
}

fn progress_map() -> &'static std::sync::Mutex<std::collections::HashMap<String, (u64, u64)>> {
    static P: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (u64, u64)>>> =
        std::sync::OnceLock::new();
    P.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

#[derive(serde::Serialize)]
pub struct DownloadStatus {
    pub downloading: bool,  // a download_model call is running for this file
    pub has_partial: bool,  // a resumable `.part` exists (e.g. after an app restart)
    /// Bytes on disk so far: the live figure while downloading, else the
    /// size of the resumable `.part` (0 if none).
    pub downloaded_bytes: u64,
    /// Total size when known (the live download's Content-Length), else 0.
    pub total_bytes: u64,
}

/// Lets the UI reattach to / resume a download started elsewhere - the parity fix
/// so Settings → Components survives navigation like the other download surfaces.
#[tauri::command]
pub async fn download_status(
    app_handle: AppHandle,
    filename: String,
) -> Result<DownloadStatus, String> {
    let downloading = downloading_set()
        .lock()
        .map(|s| s.contains(&filename))
        .unwrap_or(false);
    let models_dir = get_models_dir(&app_handle)?;
    let part = models_dir.join(format!("{}.part", filename));
    let has_partial = part.exists();
    let live = progress_map().lock().ok().and_then(|p| p.get(&filename).copied());
    let (downloaded_bytes, total_bytes) = match live {
        Some(v) => v,
        None => (std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0), 0),
    };
    Ok(DownloadStatus { downloading, has_partial, downloaded_bytes, total_bytes })
}

/**
 * Download a model from Hugging Face with progress tracking. Progress
 * rides `model-download-progress`, the end `model-download-complete`, and a
 * failure `model-download-failed` - the activity tray draws all three on
 * every page, and a caller that navigated away still learns the outcome.
 */
/// `YOAI_BLOCK_MODEL_DOWNLOADS=1` refuses every model download (managed
/// installs; the UI test harness).
pub(crate) fn downloads_blocked() -> bool {
    std::env::var("YOAI_BLOCK_MODEL_DOWNLOADS").map(|v| v != "0").unwrap_or(false)
}

#[tauri::command]
pub async fn download_model(
    app_handle: AppHandle,
    url: String,
    filename: String,
    // A background fetch nobody pressed: a failure is not an error row.
    // The tray is told the download was put off, and its row goes.
    quiet: Option<bool>,
) -> Result<(), String> {
    let failed = if quiet.unwrap_or(false) { "model-download-put-off" } else { "model-download-failed" };
    // A managed or test install can switch model downloads off entirely:
    // the UI tests run a fresh profile that must never fetch gigabytes.
    if downloads_blocked() {
        let e = "Model downloads are switched off on this install.".to_string();
        // A background fetch never started: there is no row to take away.
        if !quiet.unwrap_or(false) {
            let _ = app_handle.emit(failed, serde_json::json!({ "filename": filename, "error": e }));
        }
        return Err(e);
    }
    let result = download_model_inner(app_handle.clone(), url, filename.clone()).await;
    if let Err(e) = &result {
        let _ = app_handle.emit(failed, serde_json::json!({ "filename": filename, "error": e }));
    }
    result
}

pub(crate) async fn download_model_inner(
    app_handle: AppHandle,
    url: String,
    filename: String,
) -> Result<(), String> {
    use futures::StreamExt;
    use std::fs::File;
    use std::io::Write;
    
    println!("[LLM] Downloading model from: {}", url);
    println!("[LLM] Saving as: {}", filename);
    
    let models_dir = get_models_dir(&app_handle)?;
    let file_path = models_dir.join(&filename);
    // Download into a `.part` file and only rename to the final name once the
    // download completes AND its size checks out. A partial/interrupted download
    // therefore never appears as a usable model (list_local_models only lists
    // `.gguf`), which is what made an interrupted download look "corrupted".
    let part_path = models_dir.join(format!("{}.part", filename));
    let etag_path = part_path.with_extension("part.etag");

    // Check if file already exists (fully downloaded). A damaged file under
    // the final name (a half-copied manual download, a corrupted file) is
    // not a model - clear it so this download can replace it.
    if file_path.exists() {
        match crate::gguf::damage(&file_path) {
            Some(reason) => {
                log::warn!(
                    "[LLM] replacing damaged model file {} ({reason})",
                    file_path.display()
                );
                std::fs::remove_file(&file_path)
                    .map_err(|e| format!("Cannot replace the damaged file: {}", e))?;
            }
            None => return Err("Model already downloaded".to_string()),
        }
    }
    // NOTE: we deliberately do NOT delete an existing `.part` - a partial from a
    // dropped connection is RESUMED via an HTTP Range request below. HF model
    // files are immutable per URL, so resuming is safe.

    // Refuse a second concurrent download of the same file - two writers would
    // corrupt the `.part`. A caller that finds it already running should reattach
    // (download_status), not restart. The guard clears the mark on every exit.
    {
        let mut set = downloading_set()
            .lock()
            .map_err(|_| "download registry lock poisoned".to_string())?;
        if set.contains(&filename) {
            return Err("Download already in progress".to_string());
        }
        set.insert(filename.clone());
    }
    let _guard = DownloadGuard(filename.clone());

    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {}", e))?;

    // Resumable download with auto-retry: if the connection drops mid-stream we
    // wait (backoff) and resume from the bytes already on disk, so a flaky or
    // briefly-dropped connection no longer kills a multi-GB download.
    const MAX_RETRIES: u32 = 10;
    let mut total_size: u64 = 0;
    let mut last_progress_percent = 0u32;
    let mut last_progress_emit = std::time::Instant::now();
    let mut attempt: u32 = 0;

    loop {
        let resume_from = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
        // Revision guard: a resume must continue the SAME file the first
        // bytes came from. If-Range with the stored ETag makes the server
        // answer 200 (fresh start) when the repo re-uploaded in between -
        // without it, a byte-offset resume can stitch two revisions into
        // one coherent-looking, unloadable model (field 08-24: Nemotron
        // re-uploaded mid-download).
        let stored_etag = std::fs::read_to_string(&etag_path).ok().filter(|e| !e.is_empty());

        let mut req = client.get(&url);
        if resume_from > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={}-", resume_from));
            if let Some(ref etag) = stored_etag {
                req = req.header(reqwest::header::IF_RANGE, etag.trim());
            }
        }

        // One attempt; `break 'attempt Some(err)` on any failure so we retry.
        let attempt_err: Option<String> = 'attempt: {
            let response = match req.send().await {
                Ok(r) => r,
                Err(e) => break 'attempt Some(format!("connection error: {}", e)),
            };
            let status = response.status();
            // 416 = our resume offset is at/past EOF → the .part is already whole.
            if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
                break 'attempt None;
            }
            if !status.is_success() {
                break 'attempt Some(format!("server returned {}", status));
            }
            let is_partial = status == reqwest::StatusCode::PARTIAL_CONTENT;
            if !is_partial {
                // A full answer starts the file over - remember whose bytes
                // these are so a later resume can prove it's the same file.
                match response.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()) {
                    Some(etag) => { let _ = std::fs::write(&etag_path, etag); }
                    None => { let _ = std::fs::remove_file(&etag_path); }
                }
                if resume_from > 0 {
                    log::info!("[LLM] {} changed upstream since the partial download - starting over", filename);
                }
            }
            if total_size == 0 {
                let body_len = response.content_length().unwrap_or(0);
                total_size = if is_partial { resume_from + body_len } else { body_len };
                log::info!("[LLM] Downloading {} ({:.1}GB)", filename, total_size as f64 / 1024_f64.powi(3));
            }
            // Disk gate: refuse in plain words before writing rather than
            // dying at "no space left" mid-file. 1 GB of headroom stays free.
            if total_size > 0 {
                let needed = total_size.saturating_sub(resume_from).saturating_add(1u64 << 30);
                if let Some((free, _)) = disk_space_for(&models_dir) {
                    if free < needed {
                        return Err(format!(
                            "Download Failed: {} needs {:.1} GB free on the models drive and only {:.1} GB is available. Free some space, or move your models to a roomier drive from the models page.",
                            filename,
                            needed as f64 / 1e9,
                            free as f64 / 1e9
                        ));
                    }
                }
            }
            // Append when resuming (206); fresh file otherwise (200 = full restart).
            let raw = match if resume_from > 0 && is_partial {
                std::fs::OpenOptions::new().append(true).open(&part_path)
            } else {
                File::create(&part_path)
            } {
                Ok(f) => f,
                Err(e) => break 'attempt Some(format!("file open failed: {}", e)),
            };
            // The network hands over ~16 KB TLS records; writing each one and
            // taking the progress lock each time cost 30% of the loop's CPU
            // (release build, measured 2026-10-13: 15.8 -> 11.0 ms of CPU per
            // MB; a 60 MB/s connection was a full core - the Holochain team's
            // 0.8.0 report). Buffer 8 MB per write; progress every 4 MB. The
            // rest is TLS and HTTP in the networking stack, per record.
            let mut file = std::io::BufWriter::with_capacity(8 * 1024 * 1024, raw);
            let mut downloaded = if is_partial { resume_from } else { 0 };
            let mut since_progress: u64 = 0;
            let mut stream = response.bytes_stream();
            loop {
                // Per-chunk read timeout: a dropped connection often *stalls*
                // rather than erroring, so bound the wait and let the retry loop
                // resume instead of hanging forever.
                let next = tokio::time::timeout(std::time::Duration::from_secs(60), stream.next()).await;
                match next {
                    Ok(Some(Ok(chunk))) => {
                        if let Err(e) = file.write_all(&chunk) {
                            break 'attempt Some(format!("write failed: {}", e));
                        }
                        downloaded += chunk.len() as u64;
                        since_progress += chunk.len() as u64;
                        if since_progress >= 4 * 1024 * 1024 || downloaded >= total_size {
                            since_progress = 0;
                            if let Ok(mut p) = progress_map().lock() {
                                p.insert(filename.clone(), (downloaded, total_size));
                            }
                        }
                        let pct = if total_size > 0 {
                            ((downloaded as f64 / total_size as f64) * 100.0) as u32
                        } else { 0 };
                        // Emit on every whole percent, and at least every 2 s
                        // so a slow large download still visibly moves.
                        if pct != last_progress_percent || last_progress_emit.elapsed().as_secs() >= 2 {
                            let _ = app_handle.emit("model-download-progress", serde_json::json!({
                                "filename": filename, "downloaded": downloaded, "total": total_size, "percent": pct
                            }));
                            last_progress_percent = pct;
                            last_progress_emit = std::time::Instant::now();
                        }
                    }
                    Ok(Some(Err(e))) => break 'attempt Some(format!("stream error: {}", e)),
                    Ok(None) => break, // stream finished cleanly
                    Err(_) => break 'attempt Some("read timed out (connection stalled)".to_string()),
                }
            }
            if let Err(e) = file.flush() {
                break 'attempt Some(format!("write failed: {}", e));
            }
            if let Ok(mut p) = progress_map().lock() {
                p.insert(filename.clone(), (downloaded, total_size));
            }
            None
        };

        let part_len = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
        let complete = attempt_err.is_none() && (total_size == 0 || part_len >= total_size);
        if complete {
            break;
        }
        attempt += 1;
        if attempt > MAX_RETRIES {
            return Err(format!(
                "Download failed after {} retries ({:.1} of {:.1} GB). Your connection may be down - the partial download is saved, so trying again resumes it.",
                MAX_RETRIES, part_len as f64 / 1024_f64.powi(3), total_size as f64 / 1024_f64.powi(3)
            ));
        }
        if let Some(e) = &attempt_err {
            log::warn!("[LLM] Download attempt {} interrupted: {} - resuming in a moment", attempt, e);
        }
        let backoff = std::cmp::min(2u64.saturating_pow(attempt), 30);
        tokio::time::sleep(std::time::Duration::from_secs(backoff)).await;
    }

    // Final size check before publishing.
    let downloaded = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
    if total_size > 0 && downloaded > total_size {
        let _ = std::fs::remove_file(&part_path);
        let _ = std::fs::remove_file(&etag_path);
        return Err("Download corrupted (size mismatch). Please try again.".to_string());
    }
    // The bytes must read as a model file: a stream that ended early
    // without a length, or a server that answered with something other
    // than the file, must never be published under a .gguf name. GGUF
    // names only - this transport also carries engine zips/tarballs and
    // (MLX) safetensors, which are no less complete for not being GGUF.
    if filename.ends_with(".gguf") {
        if let Some(reason) = crate::gguf::damage(&part_path) {
            log::error!("[LLM] downloaded bytes for {} do not read as a model: {reason}", filename);
            let _ = std::fs::remove_file(&part_path);
            let _ = std::fs::remove_file(&etag_path);
            return Err("Download corrupted (the file does not read as a model). Please try again.".to_string());
        }
    }

    // Atomically publish: only now does the model appear in list_local_models.
    let _ = std::fs::remove_file(&etag_path);
    std::fs::rename(&part_path, &file_path)
        .map_err(|e| format!("Failed to finalize download: {}", e))?;

    log::info!("[LLM] Download complete: {} ({} bytes)", filename, downloaded);

    // Emit completion event
    let _ = app_handle.emit("model-download-complete", serde_json::json!({
        "filename": filename,
        "path": file_path.to_string_lossy().to_string()
    }));

    // Hash the fresh artifact in the background so this model's turns
    // can carry provenance from its first answer (model_hash module).
    crate::model_hash::backfill_async(app_handle.clone());

    Ok(())
}

/**
 * Delete a downloaded model
 */
#[tauri::command]
pub async fn delete_model(
    app_handle: AppHandle,
    filename: String,
) -> Result<(), String> {
    let models_dir = get_models_dir(&app_handle)?;
    let file_path = models_dir.join(&filename);
    
    if !file_path.exists() {
        return Err("Model file not found".to_string());
    }
    
    // A sharded model is deleted as a set (every sibling shard, present or
    // partial); a single file is just that file.
    let mut targets = vec![file_path.clone()];
    if let Some((_, _, n)) = crate::gguf::shard_name_parts(&file_path) {
        targets = crate::gguf::shard_paths(&file_path, n);
    }
    for t in targets {
        if t.exists() {
            std::fs::remove_file(&t)
                .map_err(|e| format!("Failed to delete model: {}", e))?;
        }
        let part = t.with_extension("gguf.part");
        if part.exists() {
            let _ = std::fs::remove_file(&part);
        }
    }
    // Its speed-up file and the sidecar go with it.
    if let Some(d) = model_draft_for(&models_dir, &filename) {
        let _ = std::fs::remove_file(models_dir.join(&d.draft));
    }
    let _ = std::fs::remove_file(draft_sidecar_path(&models_dir, &filename));
    
    println!("[LLM] Deleted model: {}", filename);
    Ok(())
}

/**
 * Get the path to the models directory
 */
#[tauri::command]
pub async fn get_models_directory(app_handle: AppHandle) -> Result<String, String> {
    let models_dir = get_models_dir(&app_handle)?;
    Ok(models_dir.to_string_lossy().to_string())
}

/// A model's registered speed-up file (speculative-decoding draft) and its
/// engine type, from the `<model>.draft.json` sidecar the downloader writes
/// beside the model. Only returned when the draft file is present and sound.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct ModelDraft {
    pub draft: String,
    pub draft_type: String,
}

fn draft_sidecar_path(models_dir: &std::path::Path, model: &str) -> std::path::PathBuf {
    models_dir.join(format!("{model}.draft.json"))
}

pub(crate) fn model_draft_for(models_dir: &std::path::Path, model: &str) -> Option<ModelDraft> {
    let raw = std::fs::read_to_string(draft_sidecar_path(models_dir, model)).ok()?;
    let d: ModelDraft = serde_json::from_str(&raw).ok()?;
    // Only the engine's draft kinds we ship files for; a junk sidecar is ignored.
    if !matches!(d.draft_type.as_str(), "draft-mtp" | "draft-dspark" | "draft-dflash" | "draft-simple") {
        return None;
    }
    let path = models_dir.join(&d.draft);
    if !path.exists() || crate::gguf::damage(&path).is_some() {
        return None;
    }
    Some(d)
}

/// True for files that are speed-up drafts, not chat models (the maker's
/// naming, and anything a sidecar points at).
pub(crate) fn is_draft_file(models_dir: &std::path::Path, filename: &str) -> bool {
    let lower = filename.to_lowercase();
    if ["mtp-", "dspark-", "dflash-", "eagle3-", "draft-"].iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    // Referenced by some model's sidecar.
    std::fs::read_dir(models_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".draft.json"))
        .any(|e| {
            std::fs::read_to_string(e.path())
                .ok()
                .and_then(|s| serde_json::from_str::<ModelDraft>(&s).ok())
                .map(|d| d.draft == filename)
                .unwrap_or(false)
        })
}

/// Record which speed-up file goes with a model (written by the downloader
/// after it fetches the maker's draft). The loader reads it at every start.
#[tauri::command]
pub async fn register_model_draft(
    app_handle: AppHandle,
    model: String,
    draft: String,
    draft_type: String,
) -> Result<(), String> {
    if !matches!(draft_type.as_str(), "draft-mtp" | "draft-dspark" | "draft-dflash" | "draft-simple") {
        return Err(format!("unknown draft type {draft_type}"));
    }
    let models_dir = get_models_dir(&app_handle)?;
    let d = ModelDraft { draft, draft_type };
    std::fs::write(
        draft_sidecar_path(&models_dir, &model),
        serde_json::to_string_pretty(&d).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("Failed to record the speed-up file: {e}"))?;
    log::info!("[LLM] speed-up file registered for {model}: {} ({})", d.draft, d.draft_type);
    Ok(())
}

/**
 * Check if a specific model is downloaded
 */
#[tauri::command]
pub async fn is_model_downloaded(
    app_handle: AppHandle,
    filename: String,
) -> Result<bool, String> {
    let models_dir = get_models_dir(&app_handle)?;
    Ok(file_is_downloaded(&models_dir.join(&filename)))
}

/// Whether a catalog file is here and whole. A damaged model file
/// (incomplete or corrupted) is not a downloaded model - the download
/// surfaces offer to fetch it again - and a sharded model is downloaded
/// only when every shard is present and sound. A component's file that is
/// not a model at all (the scanned-document readers' `.rten` files) is
/// downloaded when it is here: read as a model it would always be
/// "damaged", and its card never said Installed.
fn file_is_downloaded(file_path: &std::path::Path) -> bool {
    if !file_path.exists() {
        return false;
    }
    let is_model = file_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf"));
    if !is_model {
        return true;
    }
    if crate::gguf::damage(file_path).is_some() {
        return false;
    }
    if let Ok(m) = crate::gguf::read_meta(file_path) {
        if m.split_count > 1 {
            return crate::gguf::shard_paths(file_path, m.split_count)
                .iter()
                .all(|p| p.exists() && crate::gguf::damage(p).is_none());
        }
    }
    true
}

#[cfg(test)]
mod downloaded_tests {
    #[test]
    fn a_component_file_that_is_not_a_model_is_downloaded_when_it_is_here() {
        let dir = std::env::temp_dir().join(format!("yoai-downloaded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let reader = dir.join("text-detection.rten");
        assert!(!super::file_is_downloaded(&reader));
        std::fs::write(&reader, b"RTEN not a model file").unwrap();
        assert!(super::file_is_downloaded(&reader));
        // A model file with the same bytes is damaged, so not downloaded.
        let model = dir.join("broken.gguf");
        std::fs::write(&model, b"RTEN not a model file").unwrap();
        assert!(!super::file_is_downloaded(&model));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/**
 * Load a model for inference
 * Restarts llama-server with the specified model
 */
/// Sentinel marking a chat-model load in flight. Written just before the
/// load, removed the moment the attempt resolves either way - so the file
/// existing at the NEXT load means the process died mid-load.
fn load_sentinel_path(app_handle: &AppHandle) -> Option<std::path::PathBuf> {
    Some(app_handle.path().app_data_dir().ok()?.join("model-load.pending"))
}

/// A deliberate quit is not a crash: drop the load marker so the next
/// launch auto-loads as usual. Closing the window mid-load used to leave it
/// behind, and the next launch then refused the model.
pub fn clear_load_sentinel(app_handle: &AppHandle) {
    if let Some(p) = load_sentinel_path(app_handle) {
        let _ = std::fs::remove_file(p);
    }
}

/// A load in flight announced to the screen (`model-load` events), so any
/// path that loads - a project turn's switch, the vision sidecar, the
/// session's pre-load - shows in the header chip and the action bar the
/// way chat's own loads always did (field, 2026-09-24).
static LOAD_ANNOUNCED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True when no reading-room request is pending, or the running window
/// already gives it (then the request is cleared as met).
fn held_window_satisfied() -> bool {
    let want = SEAT_FLAGS[FIRST].min_ctx_next_load.load(std::sync::atomic::Ordering::SeqCst) as u64;
    if want == 0 {
        return true;
    }
    let have = current_ctx_size() as u64;
    if have >= want {
        SEAT_FLAGS[FIRST].min_ctx_next_load.store(0, std::sync::atomic::Ordering::SeqCst);
        log::info!("[LLM] the running window ({have}) already gives the {want} asked for - nothing to reload");
        return true;
    }
    false
}

// ── A second model kept ready beside the one in hand ─────────────────
// When the computer has room, a model a turn is routed to is loaded into
// the second seat instead of in place of the model in hand: both stay
// ready and neither turn waits for a load. It is given the conversation
// room its turn needs (fit::second_seat_ctx), it must fit whole with a
// margin left, it never moves the helpers, and it gives way before
// anything else the app holds. Where there is no room the models are
// swapped, as they always were.

/// Settings › Engines: "off" keeps one model loaded at a time.
pub(crate) fn second_seat_allowed(app: &AppHandle) -> bool {
    use tauri_plugin_store::StoreExt;
    app.store("settings.json")
        .ok()
        .and_then(|s| s.get("secondModel"))
        .and_then(|v| v.as_str().map(|s| s != "off"))
        .unwrap_or(true)
}

/// The loads that may go into the second seat: an ordinary turn of the
/// chat or of a program at the endpoint. A project's agent, a picture, a
/// load that asks for more room or another engine, and maintenance all
/// load into the first seat.
pub(crate) fn may_load_beside(reason: &str, with_vision: bool) -> bool {
    !with_vision && matches!(reason, "chat" | "chat-switch" | "page-ensure" | "inference-api")
}

/// The next load takes the first seat whatever the room: a turn outgrew
/// the room its model had in the second seat.
static SWAP_NEXT_LOAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Models that could not be loaded beside another in this run of the app.
/// The sums said they fit and the load failed: a second try costs the
/// same wait and fails the same way, so they are swapped from then on.
static FAILED_BESIDE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn failed_beside(filename: &str) -> bool {
    FAILED_BESIDE.lock().map(|f| f.iter().any(|m| m == filename)).unwrap_or(false)
}

fn note_failed_beside(filename: &str) {
    if let Ok(mut f) = FAILED_BESIDE.lock() {
        if !f.iter().any(|m| m == filename) {
            f.push(filename.to_string());
        }
    }
}

/// The room `filename` would be given beside the model in hand, when it may
/// be loaded there and fits. None: swap.
pub(crate) async fn room_to_load_beside(app: &AppHandle, state: &LLMState, filename: &str, with_vision: bool, reason: &str) -> Option<u64> {
    use std::sync::atomic::Ordering::SeqCst;
    if SWAP_NEXT_LOAD.swap(false, SeqCst) || !may_load_beside(reason, with_vision) || !second_seat_allowed(app) || failed_beside(filename) {
        return None;
    }
    // A model in hand, up, and not this one.
    let in_hand = state.first().current_model.lock().await.clone()?;
    if in_hand == filename || !chat_server_health_ok(FIRST).await {
        return None;
    }
    // A load that was asked to reach a room, to restart, or to use another
    // engine is the first seat's.
    if SEAT_FLAGS[FIRST].min_ctx_next_load.load(SeqCst) > 0 || SEAT_FLAGS[FIRST].force_gguf_next_load.load(SeqCst) || machine_short_now() {
        return None;
    }
    let dir = get_models_dir(app).ok()?;
    let path = dir.join(filename);
    let meta = crate::gguf::read_meta(&path).ok()?;
    let size = crate::fit::model_bytes_on_disk(&path, &meta);
    // What it would take alone, sized as if the engine were free.
    let alone = crate::fit::figures_slot_free(app, &dir).await;
    let alone_ctx = crate::fit::pinned_or_chosen_ctx(app, filename, &meta, size, alone.total_ram_gb, alone.free_vram_gb);
    // What is free right now, with nothing counted as about to be freed
    // but a model already in the second seat, which this one replaces.
    let now = crate::fit::machine_figures(app).await;
    let (free_gb, margin_gb) = crate::fit::room_beside_now(&now, HELPER_MARGIN_GB, HELPER_RAM_MARGIN_GB);
    let (held_card, held_ram) = second_seat_holds_gb();
    let free_gb = free_gb + if now.free_vram_gb.is_some() { held_card } else { held_ram.max(held_card) };
    // The person's own fine-tune setting is the room it gets, here too.
    let pinned = crate::tuning::get(app, filename).context.is_some();
    let room = if pinned {
        (crate::fit::model_need(&meta, size, alone_ctx).2 + margin_gb <= free_gb).then_some(alone_ctx)
    } else {
        crate::fit::second_seat_ctx(&meta, size, crate::fit::SECOND_SEAT_FLOOR, alone_ctx, free_gb, margin_gb)
    };
    match room {
        Some(ctx) => log::info!("[LLM] '{filename}' fits beside '{in_hand}': {:.2} GB at {ctx} with {margin_gb:.2} GB kept free, {free_gb:.2} GB free now", crate::fit::model_need(&meta, size, ctx).2),
        None => log::info!("[LLM] '{filename}' does not fit beside '{in_hand}' ({free_gb:.2} GB free now, {margin_gb:.2} GB to keep): the models are swapped"),
    }
    room
}

/// Start the second seat's engine with `filename`, on the standard engine
/// or (when `allow_mlx`, and the model has an MLX version) on MLX.
async fn start_second_seat(app_handle: &AppHandle, state: &State<'_, LLMState>, filename: &str, ctx: u64, allow_mlx: bool) -> Result<(), String> {
    use std::sync::atomic::Ordering::SeqCst;
    *state.seat(SECOND).is_server_running.lock().await = false;
    *state.seat(SECOND).loading_model.lock().await = Some(filename.to_string());
    SEAT_FLAGS[SECOND].max_ctx_next_load.store(ctx as u32, SeqCst);
    SEAT_FLAGS[SECOND].min_ctx_next_load.store(0, SeqCst);
    SEAT_FLAGS[SECOND].force_gguf_next_load.store(!allow_mlx, SeqCst);
    let started = start_engine(SECOND, app_handle.clone(), state.clone(), Some(filename.to_string()), false).await;
    *state.seat(SECOND).loading_model.lock().await = None;
    SEAT_FLAGS[SECOND].max_ctx_next_load.store(0, SeqCst);
    SEAT_FLAGS[SECOND].force_gguf_next_load.store(false, SeqCst);
    if started.is_err() {
        // Nothing is left half up in the seat.
        if let Some(child) = state.seat(SECOND).server_process.lock().await.take() {
            let _ = child.kill();
        }
        *state.seat(SECOND).is_server_running.lock().await = false;
        *state.seat(SECOND).current_model.lock().await = None;
        seat_holds_nothing(SECOND);
        invalidate_vram_cache().await;
    }
    started
}

/// Load `filename` into the second seat with `ctx` of conversation room.
/// The model in hand and the helpers are left as they are. A model with an
/// MLX version is served by MLX there, as it is in the first seat; if that
/// does not start, the standard engine is tried once before giving up.
pub(crate) async fn load_beside(app_handle: &AppHandle, state: &State<'_, LLMState>, filename: &str, ctx: u64) -> Result<(), String> {
    use std::sync::atomic::Ordering::SeqCst;
    // A model already there gives its seat up.
    if state.seat(SECOND).server_process.lock().await.is_some() {
        log::info!("[LLM] the second seat gives up its model for '{filename}'");
        stop_engine(state, SECOND).await.ok();
    }
    let mlx = crate::mlx_artifacts::serving_dir_for(app_handle, filename).is_some();
    let mut started = start_second_seat(app_handle, state, filename, ctx, mlx).await;
    if let (true, Err(e)) = (mlx, &started) {
        log::warn!("[LLM] '{filename}' did not start on MLX beside the model in hand ({e}): trying the standard engine there");
        started = start_second_seat(app_handle, state, filename, ctx, false).await;
    }
    match started {
        Ok(()) => {
            *state.seat(SECOND).current_model.lock().await = Some(filename.to_string());
            // An engine start that measures nothing (MLX) leaves the seat
            // with no figure: the sum that let the model in stands for it.
            if SEAT_FLAGS[SECOND].held_vram_mib.load(SeqCst) == 0 && SEAT_FLAGS[SECOND].held_ram_mib.load(SeqCst) == 0 {
                let predicted_mib = get_models_dir(app_handle)
                    .ok()
                    .map(|dir| dir.join(filename))
                    .and_then(|path| crate::gguf::read_meta(&path).ok().map(|meta| (crate::fit::model_bytes_on_disk(&path, &meta), meta)))
                    .map_or(0, |(size, meta)| (crate::fit::model_need(&meta, size, ctx).2 * 1024.0) as u64);
                let on_card = crate::fit::machine_figures(app_handle).await.free_vram_gb.is_some();
                if on_card { &SEAT_FLAGS[SECOND].held_vram_mib } else { &SEAT_FLAGS[SECOND].held_ram_mib }.store(predicted_mib, SeqCst);
            }
            log::info!("[LLM] '{filename}' is ready beside the model in hand");
            Ok(())
        }
        Err(e) => {
            note_failed_beside(filename);
            Err(e)
        }
    }
}

/// A model that is loaded: which seat holds it and the conversation room
/// it has there.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LoadedModel {
    pub model: String,
    /// 0 the model in hand, 1 the one kept ready beside it.
    pub seat: usize,
    pub context: u32,
}

/// The models loaded now, the model in hand first.
#[tauri::command]
pub async fn get_loaded_models(state: State<'_, LLMState>) -> Result<Vec<LoadedModel>, String> {
    let mut out = Vec::new();
    for seat in [FIRST, SECOND] {
        if let Some(model) = state.seat(seat).current_model.lock().await.clone() {
            if our_engine_is_up(seat) {
                out.push(LoadedModel { model, seat, context: SEAT_FLAGS[seat].ctx_size.load(std::sync::atomic::Ordering::Relaxed) });
            }
        }
    }
    Ok(out)
}

/// The seat whose model wrote, or is writing, the latest reply.
static ANSWERING_SEAT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(FIRST);

/// A reply starts in this seat.
pub(crate) fn note_answering(seat: usize) {
    ANSWERING_SEAT.store(seat, std::sync::atomic::Ordering::Relaxed);
}

/// The model that is answering: the one whose seat wrote the latest reply,
/// while it is still loaded; otherwise the model in hand. What the
/// header's chip names. None when no model is loaded.
#[tauri::command]
pub async fn get_answering_model(state: State<'_, LLMState>) -> Result<Option<String>, String> {
    let latest = ANSWERING_SEAT.load(std::sync::atomic::Ordering::Relaxed);
    for seat in [latest, FIRST, SECOND] {
        if our_engine_is_up(seat) {
            if let Some(model) = state.seat(seat).current_model.lock().await.clone() {
                return Ok(Some(model));
            }
        }
    }
    Ok(None)
}

/// Is this model loaded and its engine answering, in either seat?
#[tauri::command]
pub async fn is_model_ready(state: State<'_, LLMState>, model: String) -> Result<bool, String> {
    Ok(match seat_with(&state, &model).await {
        Some(seat) => chat_server_health_ok(seat).await,
        None => false,
    })
}

/// Development builds only: the second seat gives way as it does when
/// memory is short, for the UI harness. A release answers that it is not
/// there.
#[tauri::command]
pub async fn second_seat_gives_way_dev(app: AppHandle) -> Result<bool, String> {
    if !cfg!(debug_assertions) {
        return Err("not found".into());
    }
    Ok(second_seat_gives_way(&app, "asked by a test").await)
}

/// The second seat gives its memory back. Not while it is writing a reply
/// or a load is under way. Answers whether a model was unloaded.
pub(crate) async fn second_seat_gives_way(app: &AppHandle, why: &str) -> bool {
    let state = app.state::<LLMState>();
    if state.seat(SECOND).server_process.lock().await.is_none() {
        return false;
    }
    // The line of replies is free: nothing is being written by either seat.
    let Ok(_turn) = CHAT_ONE_AT_A_TIME.try_acquire() else { return false };
    if state.seat(SECOND).loading_model.lock().await.is_some() {
        return false;
    }
    let was = state.seat(SECOND).current_model.lock().await.clone();
    stop_engine(&state, SECOND).await.ok();
    if let Some(model) = was {
        log::info!("[LLM] '{model}', kept ready beside the model in hand, is unloaded: {why}; a reply that needs it loads it again");
        use tauri::Emitter as _;
        let _ = app.emit("model-load", serde_json::json!({ "state": "unloaded", "model": model, "reason": why }));
    }
    true
}

/// The room kept for the reply when deciding whether the second seat
/// holds a turn. The chat allows a reply as long as its whole room, which
/// no turn uses: counted in full, every turn would outgrow the seat.
const SECOND_SEAT_REPLY_ROOM: u64 = 2048;

/// A turn's size in tokens, from what it sends and the reply it allows
/// (up to the room kept for a reply): a careful over-count of what is
/// sent (three characters to a token) for deciding whether the second
/// seat's room holds it.
pub(crate) fn turn_tokens_estimate(sent_chars: usize, reply_tokens: u64) -> u64 {
    (sent_chars as u64).div_ceil(3) + reply_tokens.min(SECOND_SEAT_REPLY_ROOM)
}

/// Does a turn of this size outgrow the room its model has in the second
/// seat? Then the model takes the first seat, at the room it has alone.
pub(crate) fn outgrows_second_seat(seat: usize, turn_tokens: u64) -> bool {
    seat == SECOND && turn_tokens > SEAT_FLAGS[SECOND].ctx_size.load(std::sync::atomic::Ordering::Relaxed) as u64
}

/// Move a model from the second seat to the first: its turn needs more
/// room than it was given beside the other model.
pub(crate) async fn take_the_first_seat(app: &AppHandle, model: &str, turn_tokens: u64) -> Result<(), String> {
    let state = app.state::<LLMState>();
    log::info!("[LLM] a turn of about {turn_tokens} tokens outgrows the room '{model}' has beside the other model ({}): it takes the first seat", SEAT_FLAGS[SECOND].ctx_size.load(std::sync::atomic::Ordering::Relaxed));
    SWAP_NEXT_LOAD.store(true, std::sync::atomic::Ordering::SeqCst);
    load_model(app.clone(), state, model.to_string(), false, "chat".to_string()).await
}

#[tauri::command]
pub async fn load_model(
    app_handle: AppHandle,
    state: State<'_, LLMState>,
    filename: String,
    with_vision: bool,
    reason: String,
) -> Result<(), String> {
    use tauri::Emitter as _;
    if crate::matrix::matrix_running() && !reason.starts_with("matrix") {
        log::info!("[LLM] load of '{}' ({}) held: the truth matrix is running", filename, reason);
        return Err("The truth matrix is running - models load again when it finishes.".to_string());
    }
    let announce_app = app_handle.clone();
    let announced_file = filename.clone();
    let announced_reason = reason.clone();
    // A load asked to hold a window (an agent session's room) that then ran
    // out of graphics memory is tried ONCE more at the loader's own sizing:
    // the window was the ask, not the model, and a session with no model
    // is worse than one that compacts early (10-13: the pick was marked too
    // large for the whole session and the first turn had nothing to load).
    let held = SEAT_FLAGS[FIRST].min_ctx_next_load.load(std::sync::atomic::Ordering::SeqCst) as u64;
    let mut result = load_model_inner(app_handle.clone(), state, filename.clone(), with_vision, reason.clone()).await;
    if held > 0 && result.as_ref().err().map(|e| e == "MODEL_TOO_LARGE").unwrap_or(false) {
        log::warn!("[LLM] '{filename}' did not fit at the {held}-token window asked for - trying once at the loader's own sizing");
        forgive_too_big(&filename);
        SEAT_FLAGS[FIRST].min_ctx_next_load.store(0, std::sync::atomic::Ordering::SeqCst);
        let keeper = app_handle.clone();
        let state = keeper.state::<LLMState>();
        result = load_model_inner(app_handle, state, filename, with_vision, reason).await;
    }
    if LOAD_ANNOUNCED.swap(false, std::sync::atomic::Ordering::SeqCst) {
        let _ = announce_app.emit(
            "model-load",
            serde_json::json!({
                "state": if result.is_ok() { "ready" } else { "failed" },
                "model": announced_file,
                "reason": announced_reason,
                "error": result.as_ref().err().cloned(),
            }),
        );
    }
    result
}

async fn load_model_inner(
    app_handle: AppHandle,
    state: State<'_, LLMState>,
    filename: String,
    with_vision: bool,
    reason: String,
) -> Result<(), String> {
    // TRACE: who asked for this chat-model (re)load, and with what flags. Lets us
    // see model thrash (A→B→A) and pin the trigger that fires an unwanted reload.
    log::info!(
        "[LLM] load_model '{}' - reason: {} (with_vision={})",
        filename, reason, with_vision
    );

    // ONE load at a time - ever. Two concurrent load_models used to fight
    // over the chat port with stop/force-kill, each killing the other's
    // freshly spawned child: the survivor waited on a server that no
    // longer existed and the caller never got an answer (field case: a
    // download's finalize racing its own resume path - the whole models
    // page wedged). The gate serializes callers; the short-circuit below
    // makes the duplicate a no-op instead of a pointless reload.
    static LOAD_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _load_gate = LOAD_GATE.lock().await;
    {
        let current = state.first().current_model.lock().await.clone();
        if current.as_deref() == Some(filename.as_str())
            && (!with_vision || state.first().current_mmproj.lock().await.is_some())
            // A pending reading-room request means "reload with more" - not a
            // duplicate; one the running window already gives is satisfied
            // (10-15: two agent calls arriving under a session's pre-load
            // each re-held the window and reloaded the model it had just got).
            && held_window_satisfied()
            // An engine change (MLX artifact arrived or removed, engine
            // installed or removed) asks for the same model on the new engine.
            && !SEAT_FLAGS[FIRST].force_reload_next.swap(false, std::sync::atomic::Ordering::SeqCst)
            && chat_server_health_ok(FIRST).await
        {
            log::info!("[LLM] '{}' already loaded and healthy - nothing to do", filename);
            return Ok(());
        }
        // Ready in the second seat, and this load is one that may be served
        // from there: nothing to do either.
        if !with_vision
            && may_load_beside(&reason, with_vision)
            && !SWAP_NEXT_LOAD.load(std::sync::atomic::Ordering::SeqCst)
            && state.seat(SECOND).current_model.lock().await.as_deref() == Some(filename.as_str())
            && chat_server_health_ok(SECOND).await
        {
            log::info!("[LLM] '{}' already ready beside the model in hand - nothing to do", filename);
            return Ok(());
        }
    }
    // The reply in progress ends first, whoever asked for it, and none
    // starts until this load is done.
    let _no_reply_meanwhile = load_takes_its_turn(&filename).await;
    // A real load follows: say so (the wrapper says how it ended).
    {
        use tauri::Emitter as _;
        LOAD_ANNOUNCED.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = app_handle.emit(
            "model-load",
            serde_json::json!({ "state": "loading", "model": filename, "reason": reason }),
        );
    }
    // Beside the model in hand when there is room; a load that fails there
    // is tried as a swap, as every load was before.
    if let Some(ctx) = room_to_load_beside(&app_handle, &state, &filename, with_vision, &reason).await {
        match load_beside(&app_handle, &state, &filename, ctx).await {
            Ok(()) => return Ok(()),
            Err(e) => log::warn!("[LLM] '{filename}' could not be loaded beside the model in hand ({e}): the models are swapped"),
        }
    }
    // A swap: the model kept ready in the second seat gives way first. The
    // model coming in is sized as if both seats were free.
    if state.seat(SECOND).server_process.lock().await.is_some() {
        let was = state.seat(SECOND).current_model.lock().await.clone();
        log::info!("[LLM] the switch to '{}' unloads {:?}, kept ready in the second seat", filename, was);
        stop_engine(&state, SECOND).await.ok();
        if let Some(model) = was {
            use tauri::Emitter as _;
            let _ = app_handle.emit("model-load", serde_json::json!({ "state": "unloaded", "model": model, "reason": "another model needs the room" }));
        }
    }

    let models_dir = get_models_dir(&app_handle)?;
    let model_path = models_dir.join(&filename);

    if !model_path.exists() {
        return Err("Model file not found".to_string());
    }

    // After an update that brought a newer NVIDIA engine, it is on its way:
    // the model loads when it is in place (bounded), not on the standard
    // engine first.
    crate::engine::wait_while_arriving(&app_handle).await;

    // Never load an embedding/encoder model (bge etc.) into the chat server  - 
    // it can't do causal generation, so completions 500 with "context does not
    // [support] logits computation". The embedding server (port 8091) loads it
    // separately. This is a safety net behind the router, which already excludes
    // these from its candidates.
    if let Ok(meta) = crate::gguf::read_meta(&model_path) {
        if meta.is_embedding() {
            return Err(format!(
                "'{}' is an embedding model and can't be used for chat",
                filename
            ));
        }
    }

    // Already proven too large for the GPU this session - reject instantly instead of
    // tearing down the running server to spend ~30s re-confirming the OOM. Returns
    // BEFORE the stop below, so a working model stays loaded. Clears on restart.
    if is_model_too_big(filename.clone()) {
        log::info!("[LLM] '{}' is known too-large this session - skipping load", filename);
        return Err("MODEL_TOO_LARGE".to_string());
    }
    if is_model_rejected(filename.clone()) {
        log::info!("[LLM] '{}' was rejected by the engine this session - skipping load", filename);
        return Err("MODEL_FILE_REJECTED".to_string());
    }

    // Crash sentinel: if the process DIED mid-load of this same model (the
    // OS out-of-memory killer leaves no error path - the sentinel file is
    // the only witness), refuse the AUTOMATIC reload instead of crash-
    // looping until the user hunts down the model files on disk. Explicit
    // loads (user picked it again) proceed and get a fresh attempt.
    let sentinel = load_sentinel_path(&app_handle);
    // Every AUTOMATIC reason is gated - the welcome flow's post-crash
    // relaunch used to slip past a page-ensure-only check and loop.
    if reason == "page-ensure" || reason == "welcome" || reason == "vision-auto-switch" {
        if let Some(p) = &sentinel {
            if let Ok(prev) = std::fs::read_to_string(p) {
                if prev.trim() == filename {
                    log::warn!(
                        "[LLM] '{}' was mid-load when the app last stopped - skipping the automatic reload this once (the next launch tries again; picking it loads it now)",
                        filename
                    );
                    // One-shot: the guard exists to break a crash LOOP, not
                    // to refuse forever. Field 09-03: a killed run left the
                    // marker and every later launch refused a model that fits.
                    let _ = std::fs::remove_file(p);
                    return Err("MODEL_LOAD_CRASHED_LAST_RUN".to_string());
                }
            }
        }
    }

    // Free-memory gate: an allocation failure mid-load is a hard abort
    // (0xc0000409 on Windows) with no error path - refuse up front when
    // the system clearly cannot stage this file. Conservative on purpose:
    // blocks only under 2 GiB free plus a tenth of the model, so healthy
    // machines never see it.
    {
        // Size the thing that will actually load: the MLX artifact when the
        // MLX engine will serve this model, else the GGUF (field 08-26: the
        // gate quoted the GGUF's size while the row's engine was MLX).
        let model_bytes = crate::mlx_artifacts::serving_dir_for(&app_handle, &filename)
            .map(|d| dir_bytes(&d))
            .filter(|&b| b > 0)
            .unwrap_or_else(|| match crate::gguf::read_meta(&model_path) {
                Ok(meta) => crate::fit::model_bytes_on_disk(&model_path, &meta),
                Err(_) => std::fs::metadata(&model_path).map(|m| m.len()).unwrap_or(0),
            });
        let needed = 2u64 * 1024 * 1024 * 1024 + model_bytes / 10;
        // The same figure the grader uses (on macOS: unwired memory within
        // Apple's working-set budget - "available now" refused loads that
        // the matrix proved run fine on an 8 GB Air).
        // A switch releases the outgoing server's memory before the new
        // file stages: credit it, or a 20 GB MoE resident in main memory
        // refuses every 2 GB model that follows it (4060 Ti, 09-06: "2.1 GB
        // available, about 2.5 GB needed" with Qwen3.6-35B still serving).
        let releasing = outgoing_server_resident_bytes(&state, FIRST).await;
        let mut avail = grading_memory_bytes().saturating_add(releasing);
        if releasing > 0 {
            log::info!(
                "[LLM] memory gate counts the {:.1} GB the running server releases on this switch",
                releasing as f64 / 1024f64.powi(3)
            );
        }
        if avail > 0 && avail < needed {
            // The previous server may still be releasing its memory, or the
            // OS may reclaim in a moment - one short re-sample before refusing.
            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            avail = grading_memory_bytes().saturating_add(releasing);
        }
        if avail > 0 && avail < needed {
            let msg = format!(
                "Not enough free memory to load this model safely right now ({:.1} GB available, about {:.1} GB needed). Close some other apps and try again in a moment.",
                avail as f64 / 1024f64.powi(3),
                needed as f64 / 1024f64.powi(3)
            );
            log::warn!("[LLM] {}", msg);
            return Err(msg);
        }
    }

    log::info!("[LLM] loading model: {}", filename);

    // Mark the load in flight so routing sees an incumbent for the whole
    // load window (cleared at the single exit below).
    *state.first().loading_model.lock().await = Some(filename.clone());
    // The figure kept from the last load says nothing about this one: until
    // this load is measured, its own fill of the card must not read as
    // another program's.
    SEAT_FLAGS[FIRST].free_after_load_mib.store(0, std::sync::atomic::Ordering::SeqCst);

    // Stop existing server if running - and the helpers leave the card
    // first: the incoming model gets all of it.
    log::info!("[LLM] the switch to '{}' stops the running engine", filename);
    helpers_off_card(&state).await;
    stop_llama_server(state.clone()).await.ok();

    // Wait for the chat port to be released
    for attempt in 1..=10 {
        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
        match is_llama_server_running().await {
            Ok(false) => {
                log::info!("[LLM] port {} free after {} ms", chat_port(), attempt * 500);
                break;
            }
            _ => {
                if attempt == 10 {
                    // Our stopped engine has not exited: end it. Anything else
                    // on the port is left alone (the start moves to a free port).
                    log::info!("[LLM] port {} still in use after 5 s: ending our own engine there", chat_port());
                    end_our_engines_on(&app_handle, crate::ports::chat());
                    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
                }
            }
        }
    }

    // Reset running flag so start_llama_server doesn't skip
    *state.first().is_server_running.lock().await = false;

    // Start server with the model - the sentinel is armed only around the
    // load itself, and cleared on every outcome the process survives.
    if let Some(p) = &sentinel {
        let _ = std::fs::write(p, &filename);
    }
    let mut started =
        start_llama_server(app_handle.clone(), state.clone(), Some(filename.clone()), with_vision)
            .await;

    // The engine declared the GPU unusable (crippled Vulkan driver, CUDA
    // build with no code for this card). The verdict is already persisted,
    // so a retry now spawns CPU-only - do it immediately instead of handing
    // the user an error for a model their machine CAN run. The banner
    // telling them what happened rides the gpu-fallback event.
    if let Err(ref e) = started {
        if let Some(reason) = e.strip_prefix("MODEL_DEVICE_UNSUPPORTED:") {
            log::warn!(
                "[LLM] GPU rejected the load ({reason}) - retrying '{}' on CPU",
                filename
            );
            let reason = reason.to_string();
            *state.first().is_server_running.lock().await = false;
            started = start_llama_server(
                app_handle.clone(),
                state.clone(),
                Some(filename.clone()),
                with_vision,
            )
            .await;
            if started.is_ok() {
                use tauri::Emitter;
                let _ = app_handle.emit(
                    "gpu-fallback",
                    serde_json::json!({ "reason": reason, "model": filename }),
                );
            }
        }
    }

    // The expert split ran out of graphics memory: the model is not too
    // large, the split was too generous. The session now pins every expert
    // layer to the CPU for this model - try that once before giving up.
    // Two steps at most: the passes over the expert layers move to the
    // processor, then every expert layer does.
    for _ in 0..2 {
        if !matches!(&started, Err(e) if e == "MODEL_OOM_SPLIT") {
            break;
        }
        log::warn!("[LLM] retrying '{}' with less on the graphics card", filename);
        *state.first().is_server_running.lock().await = false;
        started = start_llama_server(
            app_handle.clone(),
            state.clone(),
            Some(filename.clone()),
            with_vision,
        )
        .await;
    }

    // The graphics card went away while the model was going in: once more,
    // on a fresh engine. A second time is said in words (card_lost.rs).
    if matches!(&started, Err(e) if e == crate::card_lost::DURING_LOAD) {
        log::warn!("[LLM] loading '{}' again after the graphics card was lost", filename);
        *state.first().is_server_running.lock().await = false;
        started = start_llama_server(app_handle.clone(), state.clone(), Some(filename.clone()), with_vision).await;
    }

    if let Some(p) = &sentinel {
        let _ = std::fs::remove_file(p);
    }
    *state.first().loading_model.lock().await = None;
    // Every load failure gets an app-side log line - errors that only
    // travel to the frontend are invisible in diagnostic reports.
    if let Err(ref e) = started {
        log::error!("[LLM] load failed for '{}': {}", filename, e);
    }
    started?;

    // Store the current model filename
    *state.first().current_model.lock().await = Some(filename.clone());
    
    println!("[LLM] Model loaded and server restarted: {}", filename);
    Ok(())
}

/// Make the loaded model's vision state match what this turn needs, reloading only
/// when it must change - so text turns stay fast and image turns get the projector.
/// No-op when nothing needs to change (e.g. a vision model that fits the GPU stays
/// put). The frontend calls this each turn with `want_vision = turn has an image`.
#[tauri::command]
pub async fn ensure_vision(
    app_handle: AppHandle,
    state: State<'_, LLMState>,
    want_vision: bool,
) -> Result<(), String> {
    let current = state.first().current_model.lock().await.clone();
    let Some(model) = current else { return Ok(()); };
    let vision_loaded = state.first().current_mmproj.lock().await.is_some();
    // Reload only when an image turn needs the projector and it isn't loaded yet.
    // (No CPU fallback now: a model either fits the GPU or is reported too-large, so
    // there's no "reclaim the GPU for text" case to handle.)
    let need_reload = want_vision && !vision_loaded;
    if need_reload {
        load_model(app_handle, state, model, want_vision, "ensure-vision".to_string()).await?;
    }
    Ok(())
}

/**
 * Get currently loaded model
 */
#[tauri::command]
pub async fn get_current_model(
    state: State<'_, LLMState>,
) -> Result<Option<String>, String> {
    let current = state.first().current_model.lock().await;
    Ok(current.clone())
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChatMessage {
    pub role: String,
    /// A plain string for text turns, or an OpenAI multimodal content array
    /// (`[{ "type": "text", ... }, { "type": "image_url", ... }]`) for image
    /// turns. Kept as a raw `Value` so it forwards to llama-server unchanged.
    pub content: serde_json::Value,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct StreamChunkData {
    chunk: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct StreamErrorData {
    error: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct StreamUsageData {
    prompt_tokens: u32,
    completion_tokens: u32,
    total_tokens: u32,
    /// The provider's own fingerprint for the backend configuration that
    /// produced this reply (`system_fingerprint` in the stream), when one
    /// was sent. Recorded with the turn as the provider's claim - the
    /// online sibling of the offline model-file hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider_fingerprint: Option<String>,
    /// Prompt-reading speed (llama-server's `timings.prompt_per_second`),
    /// when the engine reports it - the panel's "reading" figure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prompt_per_second: Option<f64>,
    /// Which local engine served the turn ("llama" | "mlx"), for the stamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    engine: Option<String>,
    /// Generation speed as the local server measured it (llama-server's
    /// `timings.predicted_per_second` on the final chunk). The app's own
    /// wall-clock figure is wrong for short replies - content is streamed
    /// in whole lines, so a one-line answer arrives as a single chunk and
    /// "first chunk to last chunk" is near zero (a 21-token reply once read
    /// as 21,000 tok/s). Absent for online providers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tokens_per_second: Option<f64>,
}

/// A web source returned by search-grounded online models (Perplexity/Sonar).
#[derive(Debug, Serialize, Deserialize, Clone)]
struct SourceItem {
    url: String,
    title: String,
}

/// Shared client for chat streams. Keep-alive means turns after the first
/// reuse the TCP+TLS connection to the online proxy - a fresh handshake to
/// a far region costs ~0.4s per turn, every turn, and Client::new() paid
/// it every time. Deliberately NO total timeout (a stream runs as long as
/// generation does); the connect timeout still bounds a dead network.
fn streaming_http() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .pool_idle_timeout(std::time::Duration::from_secs(300))
            .pool_max_idle_per_host(2)
            .tcp_keepalive(std::time::Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// MedGemma 1.5 reasons in Gemma's thought markers: the reply is
/// `<unused94>thought\n{reasoning}<unused95>{answer}`. Those markers
/// detokenize to NOTHING by default, so the reasoning printed as normal
/// text glued straight onto the answer (visible as a reply starting with
/// the bare word "thought"). The chat server runs MedGemma with --special
/// so the markers survive as text; this rewrites them into the
/// <think>…</think> tags the frontend already renders as the thinking box.
/// The markers contain no newline, so line-based emission never splits one.
/// No other model produces these strings - a no-op elsewhere.
pub(crate) fn translate_gemma_thought_markers(chunk: &str) -> String {
    if !chunk.contains("<unused9") {
        return chunk.to_string();
    }
    chunk
        .replace("<unused94>thought\n", "<think>\n")
        .replace("<unused94>", "<think>\n")
        .replace("<unused95>", "\n</think>\n")
}

/// Stream chat completion from llama-server
/// This bypasses CORS by making the HTTP request from Rust
/// and forwarding chunks to the frontend via Tauri events
/// The one place sampling reaches a request body. Local: the app's
/// constants as the fallback, min_p only when chosen (the engine's own
/// default rules otherwise). Remote: a minimal standard body - temperature
/// always, top_p only when chosen, nothing provider-specific.
pub(crate) fn apply_sampling(body: &mut serde_json::Value, s: Option<&SamplingParams>, remote: bool) {
    let t = s.and_then(|s| s.temperature).unwrap_or(0.7);
    body["temperature"] = serde_json::json!(t);
    if remote {
        if let Some(tp) = s.and_then(|s| s.top_p) {
            body["top_p"] = serde_json::json!(tp);
        }
        return;
    }
    body["top_p"] = serde_json::json!(s.and_then(|s| s.top_p).unwrap_or(0.9));
    body["repeat_penalty"] = serde_json::json!(s.and_then(|s| s.repeat_penalty).unwrap_or(1.1));
    if let Some(mp) = s.and_then(|s| s.min_p) {
        body["min_p"] = serde_json::json!(mp);
    }
}

static LAST_CHAT_REQUEST: std::sync::Mutex<Option<serde_json::Value>> = std::sync::Mutex::new(None);

/// The last request a person's own chat turn sent (dev builds only keep it).
pub(crate) fn last_chat_request() -> Option<serde_json::Value> {
    LAST_CHAT_REQUEST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

static LAST_AGENT_REQUEST: std::sync::Mutex<Option<serde_json::Value>> = std::sync::Mutex::new(None);

/// The last call of the app's own session as it left for the model (dev
/// builds only keep it), so a test can read what a session's step carried.
pub(crate) fn note_agent_request(body: &serde_json::Value) {
    if cfg!(debug_assertions) {
        *LAST_AGENT_REQUEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(body.clone());
    }
}

pub(crate) fn last_agent_request() -> Option<serde_json::Value> {
    LAST_AGENT_REQUEST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// One chat turn on the loaded local model, not streamed, with the settings
/// an ordinary chat turn uses (no thinking, the chat sampling, the chat
/// stops). Answers with the request as sent and the model's message. For
/// measuring only: nothing is recorded and the page hears nothing.
pub(crate) async fn chat_turn_once(state: &LLMState, messages: Vec<serde_json::Value>) -> Result<(serde_json::Value, serde_json::Value), String> {
    let model = state.first().current_model.lock().await.clone().ok_or("no model is loaded")?;
    if !our_chat_server_is_up() {
        return Err("the local engine is not running".into());
    }
    let mut body = serde_json::json!({
        "model": model,
        "messages": messages,
        "stream": false,
        "max_tokens": 4096,
        "top_k": 40,
        "stop": chat_stop_strings(&model),
    });
    apply_sampling(&mut body, None, false);
    apply_no_think_here(&mut body, &model);
    let _turn = CHAT_ONE_AT_A_TIME.acquire().await.map_err(|e| e.to_string())?;
    let resp = local_http()
        .post(format!("http://localhost:{}/v1/chat/completions", chat_port()))
        .bearer_auth(local_api_key())
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("the local engine did not answer: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("the local engine answered {}", resp.status()));
    }
    let parsed: serde_json::Value = resp.json().await.map_err(|e| format!("the local engine's answer did not parse: {e}"))?;
    Ok((body, parsed["choices"][0]["message"].clone()))
}

/// One fixed-form answer from the loaded local model: the reply is held
/// to a JSON schema, with no thinking. Answers with the reply's text (the
/// content, or what the engine filed as reasoning when a template that
/// always thinks left the content empty). For memory's own judging.
pub(crate) async fn fixed_form_once(state: &LLMState, system: &str, user: &str, schema: serde_json::Value, temperature: f64, max_tokens: u32, seed: Option<u64>) -> Result<String, String> {
    let model = state.first().current_model.lock().await.clone().ok_or("no model is loaded")?;
    if !our_chat_server_is_up() {
        return Err("the local engine is not running".into());
    }
    let mut body = serde_json::json!({
        "model": model,
        "messages": [{ "role": "system", "content": system }, { "role": "user", "content": user }],
        "stream": false,
        "max_tokens": max_tokens,
        "temperature": temperature,
        "top_p": 0.9,
        "response_format": { "type": "json_schema", "json_schema": { "name": "v", "schema": schema } },
        "stop": chat_stop_strings(&model),
    });
    if let Some(s) = seed {
        body["seed"] = serde_json::json!(s);
    }
    apply_no_think_here(&mut body, &model);
    let _turn = CHAT_ONE_AT_A_TIME.acquire().await.map_err(|e| e.to_string())?;
    let resp = local_http()
        .post(format!("http://localhost:{}/v1/chat/completions", chat_port()))
        .bearer_auth(local_api_key())
        .json(&body)
        .timeout(std::time::Duration::from_secs(300))
        .send()
        .await
        .map_err(|e| format!("the local engine did not answer: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("the local engine answered {}", resp.status()));
    }
    let parsed: serde_json::Value = resp.json().await.map_err(|e| format!("the local engine's answer did not parse: {e}"))?;
    Ok(completion_text(&parsed))
}

#[derive(serde::Deserialize, Clone, Copy, Default)]
pub struct SamplingParams {
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub min_p: Option<f64>,
    pub repeat_penalty: Option<f64>,
}

/// After the graphics card went away: the reply's model on a fresh engine,
/// and the reply's turn on it. The caller lets go of the turn it holds first,
/// since a load waits for the reply in progress.
async fn fresh_engine(app: &AppHandle, state: &State<'_, LLMState>, wanted: &str) -> Result<(usize, Option<tokio::sync::SemaphorePermit<'static>>), String> {
    log::info!("[LLM] the reply is asked again of a fresh engine");
    load_model(app.clone(), app.state(), wanted.to_string(), false, "chat".into()).await?;
    let turn = CHAT_ONE_AT_A_TIME.acquire().await.map_err(|e| e.to_string())?;
    Ok((seat_with(state, wanted).await.unwrap_or(FIRST), Some(turn)))
}

#[tauri::command]
pub async fn stream_chat_completion(
    app: AppHandle,
    state: State<'_, LLMState>,
    request_id: String,
    messages: Vec<ChatMessage>,
    system_prompt: Option<String>,
    max_tokens: Option<u32>,
    capture_thinking: Option<bool>,
    model: Option<String>,
    grammar: Option<String>,
    reasoning_effort: Option<String>,
    conversation_key: Option<String>,
    // Per-AI generation settings (FINE_TUNE_PANEL layer 3): only overridden
    // fields arrive; the constants below stay the fallback.
    sampling: Option<SamplingParams>,
    // Work nobody is waiting on (memory extraction riding the chat model
    // when no helper is installed): it yields to the person's turns.
    background: Option<bool>,
) -> Result<(), String> {
    // What this turn sends, in characters: for deciding whether the room
    // its model has holds it.
    let sent_chars = serde_json::to_string(&messages).map(|m| m.len()).unwrap_or(0) + system_prompt.as_deref().map_or(0, str::len);
    // The person's own replies count as activity; work nobody is waiting
    // on (memory extraction riding the chat model) does not.
    if background != Some(true) {
        crate::machine::note_activity();
    }
    // Online models ("online:<id>") route to the YOAI proxy with the
    // Flowsta (Vault-grant) token; external models ("external:<id>") post to
    // the user's own connected OpenAI-compatible server (no auth, their
    // hardware); everything else is local llama.cpp.
    let online_model: Option<String> = model
        .as_deref()
        .filter(|m| m.starts_with("online:"))
        .map(|m| m["online:".len()..].to_string());
    let external_model: Option<String> = model
        .as_deref()
        .filter(|m| m.starts_with("external:"))
        .map(|m| m["external:".len()..].to_string());
    // One stream per request id: a second invoke with the same id (seen
    // 10-13 on a resend: two identical requests in the same second, chunks
    // of both landing on one listener, an empty reply) is refused here,
    // and the first stream goes on untouched.
    if state.live_streams.is_live(&request_id) {
        log::warn!("[LLM] request {request_id} is already streaming - the second invoke is refused");
        return Err("DUPLICATE_REQUEST".into());
    }
    // This reply's own stop handle, released when the function returns.
    let stop = state.live_streams.register(&request_id);

    println!("[LLM] Starting stream_chat_completion for request: {}", request_id);

    // A question is a first-class reason to load the model. The UI's
    // page-ensure is refused by the crash sentinel after an unclean stop,
    // and waiting for a server nobody starts was the "couldn't be loaded"
    // dead end (fit-truth 09-01, round 5). Reason "chat" is deliberate -
    // the sentinel only blocks automatic reasons.
    let mut model = model;
    {
        let is_remote = model
            .as_deref()
            .map(|m| m.starts_with("online:") || m.starts_with("external:"))
            .unwrap_or(false);
        if !is_remote {
            if let Some(wanted) = model.clone().filter(|m| m.ends_with(".gguf")) {
                // Ready: a seat holds it and that seat's engine answers.
                let held_at = seat_with(&state, &wanted).await;
                let healthy = chat_server_health_ok(held_at.unwrap_or(FIRST)).await;
                let cur = state.first().current_model.lock().await.clone();
                if !healthy || held_at.is_none() {
                    if background.unwrap_or(false) {
                        // Work nobody is waiting on never moves the engine: the
                        // AI that just answered may no longer hold it (another
                        // AI's queued reply is loading its model). Run on what is
                        // loaded, or step aside when nothing is - a load here
                        // raced the switch and took the server down (10-13).
                        match background_model_choice(&wanted, cur.as_deref(), healthy) {
                            BackgroundChoice::Serve(on) => {
                                log::info!("[LLM] background work asked for '{wanted}' - runs on the loaded '{on}' instead");
                                model = Some(on);
                            }
                            BackgroundChoice::StepAside => {
                                log::info!("[LLM] background work asked for '{wanted}' with no model up - skipped, never a load");
                                return Err("ENGINE_IDLE_BACKGROUND".into());
                            }
                        }
                    } else {
                        log::info!(
                            "[LLM] the question loads '{wanted}' (server {}, current {:?})",
                            if healthy { "up" } else { "down" },
                            cur
                        );
                        load_model(app.clone(), app.state(), wanted, false, "chat".into()).await?;
                    }
                }
            }
        }
    }

    // The seat this reply is written in: the one that holds its model (the
    // first, for a turn that names no model of ours).
    let mut seat = match model.as_deref().filter(|m| m.ends_with(".gguf")) {
        Some(m) => seat_with(&state, m).await.unwrap_or(FIRST),
        None => FIRST,
    };

    // Local turns take their place in line here. A person's turn waits for
    // an in-flight warm-up (then uses its cache); background work waits for
    // every person's turn to finish, up to five minutes, then goes anyway.
    let is_local = online_model.is_none() && external_model.is_none();
    let _foreground = if is_local && !background.unwrap_or(false) {
        {
            let waited = std::time::Instant::now();
            let held = WARM_IN_FLIGHT.try_lock().is_err();
            let _g = WARM_IN_FLIGHT.lock().await;
            if held {
                log::info!("[LLM] the turn waited {} ms for the warm-up, so it starts from the cached instructions", waited.elapsed().as_millis());
            }
        }
        Some(ForegroundTurn::start())
    } else {
        if is_local {
            let waited = std::time::Instant::now();
            while FOREGROUND_TURNS.load(std::sync::atomic::Ordering::SeqCst) > 0
                && waited.elapsed() < std::time::Duration::from_secs(300)
                && !stop.is_stopped()
            {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
            if waited.elapsed().as_millis() > 50 {
                log::info!("[LLM] background work waited {} ms for the person's turn to finish", waited.elapsed().as_millis());
            }
        }
        None
    };

    // Build messages with system prompt if provided
    let mut all_messages = Vec::new();
    if let Some(prompt) = system_prompt {
        all_messages.push(serde_json::json!({
            "role": "system",
            "content": prompt
        }));
    }
    for msg in messages {
        // A refused send leaves its user turn in the conversation (records
        // at send), so the next attempt would carry user, user, user - a
        // shape strict templates (Mistral's) reject and lenient ones swallow
        // silently. Fold consecutive user turns into one for the request;
        // the records keep every turn as it happened.
        if msg.role == "user" {
            if let Some(prev) = all_messages.last_mut() {
                if prev["role"] == "user" {
                    let merged = merge_user_content(prev["content"].take(), msg.content.clone());
                    prev["content"] = merged;
                    continue;
                }
            }
        }
        // Assistant history is sanitized of channel-marker spans: a turn
        // that leaked its tool channel once must not teach the model to
        // do it again (generic across formats, never per model).
        let content = match (&msg.role[..], &msg.content) {
            ("assistant", serde_json::Value::String(t)) if contains_channel_marker(t) => {
                log::warn!("[LLM] channel markers stripped from an assistant history turn");
                serde_json::Value::String(strip_channel_markers(t))
            }
            _ => msg.content.clone(),
        };
        all_messages.push(serde_json::json!({
            "role": msg.role,
            "content": content
        }));
    }

    // Build request body
    // Server starts with --reasoning off (thinking disabled by default).
    // For report mode, we enable thinking per-request via chat_template_kwargs.
    // This works universally: thinking models use it, others ignore it.
    let should_think = capture_thinking.unwrap_or(false);

    // Get model name: prefer Rust state, fall back to querying llama-server.
    // Remote turns never use it (their body carries the remote id) - skip
    // the lookup entirely rather than probing a llama-server that may not
    // even be running.
    let model_name = if online_model.is_some() || external_model.is_some() {
        String::from("remote")
    } else {
        let cached = state.seat(seat).current_model.lock().await.clone();
        if let Some(name) = cached {
            name
        } else {
            // Query the running server for its model name
            let client_tmp = local_http();
            if !our_engine_is_up(seat) {
                "default".to_string()
            } else { match client_tmp.get(format!("http://localhost:{}/v1/models", seat_port(seat))).bearer_auth(local_api_key()).send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(body) = resp.json::<serde_json::Value>().await {
                        body["data"][0]["id"].as_str()
                            .unwrap_or("default")
                            .to_string()
                    } else {
                        "default".to_string()
                    }
                }
                _ => "default".to_string(),
            } }
        }
    };
    // A template that always opens a thought and has no switch: prefill an
    // empty one for chat turns, so the reply starts with words (see
    // model_forces_thought). Report turns leave the thought open.
    // The same prefill opens the reply as words for a template that leaves
    // the model to open its own turn (see opens_reply_as_text); a chat turn
    // offers no tools.
    let local_chat_turn = online_model.is_none() && external_model.is_none() && !should_think;
    let forced_thought = local_chat_turn && model_forces_thought(&model_name);
    let opened_as_text = local_chat_turn && !forced_thought && chat_turn_reasoning_controls(&model_name).opens_reply_as_text(&serde_json::Value::Null);
    let prefilled_thought = forced_thought || opened_as_text;
    if prefilled_thought {
        all_messages.push(serde_json::json!({ "role": "assistant", "content": REPLY_PREFILL }));
        if forced_thought {
            log::info!("[LLM] empty thought prefilled for '{}' - its template opens a thinking block with no switch", model_name);
        } else {
            log::info!("[LLM] reply opened as text for '{}' - its template leaves the model to open its own turn", model_name);
        }
    }
    let mut body = serde_json::json!({
        "model": model_name,
        "messages": all_messages,
        "stream": true,
        "stream_options": { "include_usage": true },
        "max_tokens": max_tokens.unwrap_or(4096),
        "top_k": 40,
        // Explicit stop sequences - ensures generation stops even when
        // llama-server applies -inf logit bias to EOS tokens (which
        // prevents models like Phi-4 from ever stopping on their own).
        "stop": chat_stop_strings(&model_name),
    });
    apply_sampling(&mut body, sampling.as_ref(), false);
    {
        let mut tpl_kwargs = serde_json::Map::new();
        if should_think {
            tpl_kwargs.insert("enable_thinking".to_string(), serde_json::json!(true));
        }
        // Muse Glimmer's template reasons at "high" strength BY DEFAULT, so
        // the latency dial matters even more locally than online. Plain
        // conversational turns pass low (the same classifier decision that
        // sets online reasoning_effort); report/code turns keep the model's
        // default depth. The template also accepts the current date.
        if current_meta_flag_reasoning_strength(&model_name) {
            if let Some(effort) = reasoning_effort.as_deref().filter(|e| !e.is_empty()) {
                tpl_kwargs.insert(
                    "reasoning_strength".to_string(),
                    serde_json::json!(effort),
                );
            }
            let date = crate::diagnostics::utc_now_string()
                .chars()
                .take(10)
                .collect::<String>();
            tpl_kwargs.insert("current_date".to_string(), serde_json::json!(date));
        }
        if !tpl_kwargs.is_empty() {
            body["chat_template_kwargs"] = serde_json::Value::Object(tpl_kwargs);
        }
    }
    // Chat turns answer directly; Report turns think. `--reasoning off` only
    // reaches templates with a thinking switch - always-reasoning models
    // (LFM2.5, ...) ignore it and can spend the whole reply thinking with
    // nothing visible (seen on the dev-box matrix: 800 tokens of reasoning,
    // 0 answer). The server's per-request reasoning budget closes that for
    // any model whose thinking tags it knows: budget 0 = straight to the
    // answer. gpt-oss takes effort "low" instead (see is_harmony_model).
    // Report mode leaves thinking open.
    if !should_think {
        chat_turn_reasoning_controls(&model_name).apply(&mut body);
    }
    // Optional GBNF grammar to constrain output (local llama.cpp only - used by
    // memory extraction to force schema-valid JSON). Online providers don't take
    // it; their minimal body below omits it.
    if let Some(g) = grammar.filter(|g| !g.is_empty()) {
        body["grammar"] = serde_json::Value::String(g);
    }
    let request_body = if let Some(remote_id) = online_model.as_ref().or(external_model.as_ref()) {
        // Minimal standard body - provider-specific extras (stop lists,
        // chat_template_kwargs, top_k/repeat_penalty) stay local-only.
        let mut remote_body = serde_json::json!({
            "model": remote_id,
            "messages": all_messages,
            "stream": true,
            "stream_options": { "include_usage": true },
            "max_tokens": max_tokens.unwrap_or(4096),
        });
        apply_sampling(&mut remote_body, sampling.as_ref(), true);
        // Latency/quality dial for reasoning models: plain conversational
        // turns ask for low effort so the first token isn't behind seconds
        // of default-depth thinking. Online only - the proxy strips it for
        // providers that reject the param.
        if online_model.is_some() {
            if let Some(effort) = reasoning_effort.as_deref().filter(|e| !e.is_empty()) {
                remote_body["reasoning_effort"] = serde_json::Value::String(effort.to_string());
            }
            // Prompt-cache routing key: one opaque id per conversation, so
            // each turn lands on the provider machine holding the cached
            // prefix of the turns before it (a warm turn bills at the cached
            // rate - a tenth of a cold one on the frontier models). The proxy
            // forwards it only to providers that document the field.
            if let Some(key) = conversation_key.as_deref().filter(|k| !k.is_empty()) {
                remote_body["prompt_cache_key"] = serde_json::Value::String(key.chars().take(128).collect());
            }
        }
        remote_body
    } else {
        body
    };
    // Dev builds keep the last request of a person's own turn, so a test
    // can read exactly what the page sent.
    if cfg!(debug_assertions) && background != Some(true) && request_body.get("grammar").is_none() {
        *LAST_CHAT_REQUEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(request_body.clone());
    }

    // Log a COMPACT summary to the log file - never the full body, whose base64
    // image data floods the console and buries everything useful.
    let summary: Vec<String> = all_messages
        .iter()
        .map(|m| {
            let role = m.get("role").and_then(|r| r.as_str()).unwrap_or("?");
            match &m["content"] {
                serde_json::Value::Array(parts) => {
                    let kinds: Vec<&str> = parts
                        .iter()
                        .map(|p| match p.get("type").and_then(|t| t.as_str()) {
                            Some("image_url") => "image",
                            Some("text") => "text",
                            _ => "?",
                        })
                        .collect();
                    format!("{}:[{}]", role, kinds.join(","))
                }
                serde_json::Value::String(s) => format!("{}:text({}c)", role, s.len()),
                _ => format!("{}:?", role),
            }
        })
        .collect();
    log::info!(
        "[LLM] request → model={:?} vision_ready={:?} messages=[{}]",
        model,
        *state.seat(seat).current_mmproj.lock().await,
        summary.join(" ")
    );

    // Wait for model to be fully loaded by polling health endpoint
    let client = streaming_http();
    // Remote models (online proxy / external server) have no local model to wait for.
    let max_health_checks = if online_model.is_some() || external_model.is_some() { 0 } else { 60 };
    
    println!("[LLM] Waiting for model to be fully loaded...");
    for attempt in 1..=max_health_checks {
        match client.get(format!("http://localhost:{}/health", seat_port(seat))).bearer_auth(local_api_key()).send().await {
            Ok(health_resp) if health_resp.status().is_success() => {
                println!("[LLM] Model is fully loaded and ready!");
                break;
            }
            _ => {
                if attempt % 5 == 0 {
                    println!("[LLM] Still waiting for model... ({}/{})", attempt, max_health_checks);
                }
                if attempt >= max_health_checks {
                    return Err(format!("Model took too long to load (>2 minutes)"));
                }
                tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
            }
        }
    }
    
    // Now send the actual chat completion request
    // Local: one request at a time on the chat server (see CHAT_ONE_AT_A_TIME);
    // held through the streamed reply below.
    let mut _turn = if is_local { Some(CHAT_ONE_AT_A_TIME.acquire().await.map_err(|e| e.to_string())?) } else { None };
    // Between this reply's load and its turn, another caller's load can
    // have taken the engine: the reply would be written by that model under
    // this one's name. Its model is loaded again, and the turn taken again.
    if is_local && !background.unwrap_or(false) {
        if let Some(wanted) = model.clone().filter(|m| m.ends_with(".gguf")) {
            for _ in 0..2 {
                if loaded_is(&state, &wanted).await {
                    break;
                }
                log::info!("[LLM] the engine was moved to another model before this reply's turn: '{wanted}' is loaded again");
                _turn = None;
                load_model(app.clone(), app.state(), wanted.clone(), false, "chat".into()).await?;
                _turn = Some(CHAT_ONE_AT_A_TIME.acquire().await.map_err(|e| e.to_string())?);
            }
            seat = seat_with(&state, &wanted).await.unwrap_or(FIRST);
            // A turn too long for the room its model has beside the other
            // one: the model takes the first seat, at the room it has alone.
            let turn_tokens = turn_tokens_estimate(sent_chars, max_tokens.unwrap_or(1024) as u64);
            if outgrows_second_seat(seat, turn_tokens) {
                _turn = None;
                take_the_first_seat(&app, &wanted, turn_tokens).await?;
                _turn = Some(CHAT_ONE_AT_A_TIME.acquire().await.map_err(|e| e.to_string())?);
                seat = seat_with(&state, &wanted).await.unwrap_or(FIRST);
            }
        }
    }
    if is_local {
        note_answering(seat);
    }
    let ask_engine = |seat: usize| {
        client
            .post(format!("http://localhost:{}/v1/chat/completions", seat_port(seat)))
            .bearer_auth(local_api_key())
            .header("Content-Type", "application/json")
            .json(&request_body)
            .send()
    };
    // One reply is asked again once when the graphics card goes away.
    let mut tried_again = false;
    // The token this online reply started with: its Stop is sent with it.
    // After an identity switch the session check refuses a fresh one, and a
    // stop that cannot reach the service leaves the old identity metered.
    let mut online_token: Option<String> = None;
    let response = if online_model.is_some() {
        let token = crate::flowsta::get_access_token(&app).await.map_err(|_| {
            // Structured error so the UI can raise the sign-in modal.
            let _ = app.emit(
                &format!("chat-stream-error-{}", request_id),
                StreamErrorData {
                    error: r#"{"code":"auth_required","message":"Sign in with Flowsta to use online models"}"#.to_string(),
                },
            );
            "auth_required".to_string()
        })?;
        crate::flowsta::with_test_failure(client.post(format!("{}/v1/chat/completions", crate::flowsta::proxy_url())))
            .header("Content-Type", "application/json")
            // The id Stop names, so the service can end the provider call.
            .header("x-yoai-request-id", &request_id)
            .bearer_auth({
                online_token = Some(token.clone());
                token
            })
            .json(&request_body)
            .send()
            .await
            .map_err(|e| format!("Failed to reach the online-model service: {}", e))?
    } else if external_model.is_some() {
        let base = crate::engine::external_engine_url(&app)
            .ok_or("external_engine_not_configured")?;
        // Nothing is sent to an address that is not private.
        if let Some(words) = crate::engine::external_send_refusal(&app).await {
            crate::engine::mark_external_failed();
            return Err(words);
        }
        let key = crate::engine::external_engine_key(&app);
        crate::engine::with_external_key(client.post(format!("{}/v1/chat/completions", base)), key.as_deref())
            .header("Content-Type", "application/json")
            .json(&request_body)
            .send()
            .await
            .map_err(|e| {
                crate::engine::mark_external_failed();
                format!("Your server did not answer ({e}). It is set aside for a minute - send again to use this computer.")
            })?
    } else {
        loop {
            let sent = ask_engine(seat).await;
            let lost = match &sent {
                Ok(r) if r.status().is_success() => None,
                _ => crate::card_lost::after_failure().await,
            };
            match (lost, model.clone().filter(|m| m.ends_with(".gguf"))) {
                (None, _) => break sent.map_err(|e| format!("Failed to connect to llama-server: {}", e))?,
                (Some(crate::card_lost::Lost::Once), Some(wanted)) if !tried_again => {
                    tried_again = true;
                    _turn = None;
                    (seat, _turn) = fresh_engine(&app, &state, &wanted).await?;
                }
                (Some(lost), _) => return Err(lost.words().into()),
            }
        }
    };
    
    // Check for errors
    if !response.status().is_success() {
        let status = response.status();
        let error_text = response.text().await.unwrap_or_default();
        println!("[LLM] Error response status: {}", status);
        println!("[LLM] Error response body: {}", error_text);
        // The person's own server turned the chat away over its access key:
        // say that and where to put it right, and set the server aside so
        // the next message is answered on this computer.
        if external_model.is_some() {
            if let Some(problem) = crate::engine::key_problem(status, crate::engine::external_engine_key(&app).is_some()) {
                crate::engine::mark_external_failed();
                return Err(crate::engine::key_problem_in_chat(problem));
            }
        }
        if online_model.is_some() {
            // Relay the proxy's structured error (code: entitlement_required /
            // allowance_exceeded / overage_settlement_failed / auth) so the
            // frontend can show the right modal instead of a raw string.
            let payload = serde_json::from_str::<serde_json::Value>(&error_text)
                .ok()
                .and_then(|v| v.get("error").cloned())
                .map(|e| e.to_string())
                .unwrap_or_else(|| {
                    format!(r#"{{"code":"online_error","message":"Online model error ({})"}}"#, status)
                });
            let _ = app.emit(
                &format!("chat-stream-error-{}", request_id),
                StreamErrorData { error: payload },
            );
            return Ok(());
        }
        // An engine that rejects the request itself (SwiftLM's Mistral
        // template on an illegal turn shape, field 08-26) can leave its one
        // slot wedged - the next request is accepted and never answered.
        // Stop it so the next turn spawns a fresh server (seconds).
        let mlx = state.seat(seat).spawned_backend.lock().await.as_deref() == Some("mlx");
        if mlx {
            log::warn!("[LLM] MLX server rejected a request ({}) - stopping it so the next turn starts clean", status);
            let _ = stop_engine(&state, seat).await;
        }
        if error_text.to_ascii_lowercase().contains("template") {
            return Err(format!(
                "The engine could not accept this conversation's shape ({}). It has been tidied - please send your message again.",
                status
            ));
        }
        return Err(format!("{} error ({}): {}", if mlx { "MLX engine" } else { "llama-server" }, status, error_text));
    }
    
    // Stream response with line-by-line buffering
    use futures::StreamExt;
    let mut stream = response.bytes_stream();
    // Stall watchdog: a reply that produces no bytes for this long is a
    // wedged engine, not a slow one - surface it instead of waiting forever
    // (prefill of a very long turn on a slow machine is minutes, not this).
    const STALL: std::time::Duration = std::time::Duration::from_secs(600);
    let mut sse_buffer = String::new();
    let mut content_buffer = String::new();
    let mut usage_data: Option<StreamUsageData> = None;
    let mut provider_fingerprint: Option<String> = None;
    let mut server_tps: Option<f64> = None;
    let mut prompt_tps: Option<f64> = None;
    // Tokens the engine read for this turn (not counting what it already held).
    let mut prompt_read: Option<u64> = None;
    let mut sources: Vec<SourceItem> = Vec::new();
    let mut in_reasoning = false;
    // A word of the reply, or of its thinking, has gone to the page.
    let mut wrote = false;
    // The empty-thought prefill puts a space before the reply's first
    // character; drop leading whitespace until the first word arrives.
    let mut trim_lead = prefilled_thought;
    // One definition of "tokens per second" for every engine: completion
    // tokens over the span from the first streamed bytes to the last.
    // llama-server's `predicted_per_second` is that same span; SwiftLM's is
    // completion over prefill + generation (field 08-26: three numbers for
    // one reply), so the MLX path uses the app's own span instead.
    let mlx_serving = state.seat(seat).spawned_backend.lock().await.as_deref() == Some("mlx");
    let mut first_bytes_at: Option<std::time::Instant> = None;
    let mut last_bytes_at: Option<std::time::Instant> = None;
    let finish_usage = |usage: &mut StreamUsageData, server_tps: Option<f64>, prompt_tps: Option<f64>, first: Option<std::time::Instant>, last: Option<std::time::Instant>| {
        let ours = match (first, last) {
            (Some(f), Some(l)) => {
                let secs = l.duration_since(f).as_secs_f64();
                (secs >= 0.5 && usage.completion_tokens >= 16).then(|| usage.completion_tokens as f64 / secs)
            }
            _ => None,
        };
        if usage.tokens_per_second.is_none() {
            usage.tokens_per_second = if mlx_serving { ours.or(server_tps) } else { server_tps.or(ours) };
        }
        if usage.prompt_per_second.is_none() {
            usage.prompt_per_second = prompt_tps;
        }
        if usage.engine.is_none() && model_name != "remote" {
            usage.engine = Some(if mlx_serving { "mlx".to_string() } else { "llama".to_string() });
        }
    };

    // An online reply stops on an identity switch too (identity_watch).
    let _online_live = online_token.as_ref().map(|_| crate::identity_watch::OnlineChat::register(&request_id));
    'reading: loop {
        // Stop is heard at once, not at the next chunk: a model thinking
        // quietly (or a stalled engine) would otherwise ignore it.
        let waited = tokio::select! {
            biased;
            _ = stop.stopped() => None,
            n = tokio::time::timeout(STALL, stream.next()) => Some(n),
        };
        let Some(waited) = waited else {
            log::info!("[LLM] reply {} stopped by the person", request_id);
            if online_model.is_some() {
                stop_online_reply(app.clone(), client.clone(), request_id.clone(), online_token.clone());
            }
            let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
                chunk: "[DONE]".to_string(),
            });
            return Ok(());
        };
        let next = match waited {
            Ok(n) => n,
            Err(_) => {
                log::warn!("[LLM] no bytes from the engine for {}s on request {} - giving up on the stream", STALL.as_secs(), request_id);
                let _ = app.emit(
                    &format!("chat-stream-error-{}", request_id),
                    StreamErrorData { error: r#"{"code":"engine_stalled","message":"The engine stopped responding. Please send your message again."}"#.to_string() },
                );
                let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData { chunk: "[DONE]".to_string() });
                return Ok(());
            }
        };
        let Some(chunk_result) = next else { break };
        // Check for cancellation
        if stop.is_stopped() {
            log::info!("[LLM] reply {} stopped by the person", request_id);
            if online_model.is_some() {
                stop_online_reply(app.clone(), client.clone(), request_id.clone(), online_token.clone());
            }
            let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
                chunk: "[DONE]".to_string(),
            });
            return Ok(());
        }

        match chunk_result {
            Ok(chunk) => {
                let now = std::time::Instant::now();
                if first_bytes_at.is_none() {
                    first_bytes_at = Some(now);
                }
                last_bytes_at = Some(now);
                // Convert bytes to string
                let chunk_str = String::from_utf8_lossy(&chunk);
                sse_buffer.push_str(&chunk_str);

                // Process complete SSE lines
                while let Some(newline_pos) = sse_buffer.find('\n') {
                    let line = sse_buffer[..newline_pos].to_string();
                    sse_buffer = sse_buffer[newline_pos + 1..].to_string();

                    if line.trim().is_empty() {
                        continue;
                    }

                    if let Some(data) = line.strip_prefix("data: ") {
                        if data.trim() == "[DONE]" {
                            // Emit any remaining buffered content
                            if !content_buffer.is_empty() {
                                let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
                                    chunk: {
                                        // Leak telemetry: a channel marker in a plain
                                        // chat reply is a format leak - log the SHAPE
                                        // (model + message count, never content).
                                        if contains_channel_marker(&content_buffer) {
                                            log::warn!(
                                                "[LLM] channel marker leaked into a chat reply (model {}, {} messages) - stops were {:?}",
                                                model_name, all_messages.len(), chat_stop_strings(&model_name)
                                            );
                                        }
                                        translate_gemma_thought_markers(&content_buffer)
                                    },
                                });
                                content_buffer.clear();
                            }

                            // Emit usage data if captured
                            if let Some(ref mut usage) = usage_data {
                                finish_usage(usage, server_tps, prompt_tps, first_bytes_at, last_bytes_at);
                                crate::read_speed::note(&app, &model_name, prompt_tps, prompt_read);
                                // Stamp the engine that served: the GGUF name
                                // for llama.cpp (routing ranks by it), an
                                // "mlx:" key for MLX, so the row can show both.
                                if model_name != "remote" {
                                    if let Some(tps) = usage.tokens_per_second {
                                        let key = if mlx_serving { format!("mlx:{}", model_name) } else { model_name.clone() };
                                        crate::model_stats::record_speed(&app, &key, usage.completion_tokens, tps);
                                    }
                                }
                            }
                            if let Some(ref usage) = usage_data {
                                println!("[LLM] Emitting usage: prompt={}, completion={}, total={}",
                                    usage.prompt_tokens, usage.completion_tokens, usage.total_tokens);
                                let _ = app.emit(&format!("chat-stream-usage-{}", request_id), usage.clone());
                            }

                            // Emit web sources if captured
                            if !sources.is_empty() {
                                let _ = app.emit(&format!("chat-stream-sources-{}", request_id), sources.clone());
                            }

                            println!("[LLM] Stream complete for request: {}", request_id);
                            let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
                                chunk: "[DONE]".to_string(),
                            });
                            return Ok(());
                        }

                        // Parse JSON chunk
                        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(data) {
                            // An error event inside the stream: the provider
                            // failed after the reply started (the proxy says so
                            // with a coded error, never as a finished reply), or
                            // llama-server failed mid-generation. End the turn
                            // with it - it was read past before, and a cut-off
                            // reply looked complete.
                            if let Some(err) = parsed.get("error").filter(|e| !e.is_null()) {
                                let lost = if is_local { crate::card_lost::after_failure().await } else { None };
                                if let (Some(crate::card_lost::Lost::Once), false, false, Some(wanted)) = (lost, wrote, tried_again, model.clone().filter(|m| m.ends_with(".gguf"))) {
                                    tried_again = true;
                                    _turn = None;
                                    (seat, _turn) = fresh_engine(&app, &state, &wanted).await?;
                                    stream = ask_engine(seat).await.and_then(|r| r.error_for_status()).map_err(|e| format!("Failed to connect to llama-server: {e}"))?.bytes_stream();
                                    sse_buffer.clear();
                                    continue 'reading;
                                }
                                let payload = if let Some(lost) = lost {
                                    lost.words().to_string()
                                } else if err.is_object() {
                                    err.to_string()
                                } else {
                                    serde_json::json!({ "code": "stream_error", "message": err.to_string() }).to_string()
                                };
                                log::warn!("[LLM] the stream ended with an error: {}", payload.chars().take(200).collect::<String>());
                                let _ = app.emit(
                                    &format!("chat-stream-error-{}", request_id),
                                    StreamErrorData { error: payload },
                                );
                                return Ok(());
                            }
                            // Why the reply ends: said on its last piece. "length"
                            // is the reply's own limit or the end of the context,
                            // and the page asks for the rest (replyGoesOn.ts).
                            if let Some(why) = parsed["choices"][0]["finish_reason"].as_str() {
                                if why != "stop" {
                                    log::info!("[LLM] the reply ended with '{why}'");
                                }
                                if why == "length" {
                                    let _ = app.emit(&format!("chat-stream-cut-{}", request_id), ());
                                }
                            }
                            // The provider's backend fingerprint rides on every
                            // chunk (OpenAI-compatible `system_fingerprint`);
                            // keep the first non-empty one for the record.
                            if provider_fingerprint.is_none() {
                                if let Some(fp) = parsed.get("system_fingerprint").and_then(|v| v.as_str()) {
                                    if !fp.is_empty() {
                                        provider_fingerprint = Some(fp.to_string());
                                    }
                                }
                            }
                            // llama-server's own generation timing (final chunk).
                            if let Some(tps) = parsed
                                .get("timings")
                                .and_then(|t| t.get("predicted_per_second"))
                                .and_then(|v| v.as_f64())
                            {
                                if tps.is_finite() && tps > 0.0 {
                                    server_tps = Some(tps);
                                }
                            }
                            if let Some(pp) = parsed
                                .get("timings")
                                .and_then(|t| t.get("prompt_per_second"))
                                .and_then(|v| v.as_f64())
                            {
                                if pp.is_finite() && pp > 0.0 {
                                    prompt_tps = Some(pp);
                                }
                            }
                            if let Some(n) = parsed.get("timings").and_then(|t| t.get("prompt_n")).and_then(|v| v.as_u64()) {
                                prompt_read = Some(n);
                            }
                            // If the server streams reasoning_content (native thinking from
                            // reasoning models like Grok), always wrap it in <think> tags and
                            // forward it. The UI decides how to present it - expanded in report
                            // mode, collapsed-but-live in chat. Online reasoning models bill for
                            // these tokens whether shown or not, so we never discard them.
                            // (Local models don't emit reasoning_content in chat, so they stay
                            // direct/snappy; in report mode they reason via enable_thinking.)
                            if let Some(reasoning) = parsed["choices"][0]["delta"]["reasoning_content"].as_str() {
                                if !reasoning.is_empty() {
                                    wrote = true;
                                    if !in_reasoning {
                                        in_reasoning = true;
                                        let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
                                            chunk: "<think>\n".to_string(),
                                        });
                                    }
                                    content_buffer.push_str(reasoning);
                                    while let Some(line_end) = content_buffer.find('\n') {
                                        let complete_line = content_buffer[..=line_end].to_string();
                                        content_buffer = content_buffer[line_end + 1..].to_string();
                                        let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
                                            chunk: complete_line,
                                        });
                                    }
                                    if let Some(part) = take_long_line_part(&mut content_buffer) {
                                        let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData { chunk: part });
                                    }
                                }
                            }

                            // Extract regular content
                            if let Some(content) = parsed["choices"][0]["delta"]["content"].as_str() {
                                let content: &str = if trim_lead {
                                    let t = content.trim_start();
                                    if !t.is_empty() {
                                        trim_lead = false;
                                    }
                                    t
                                } else {
                                    content
                                };
                                wrote |= !content.is_empty();
                                // Close thinking tag when transitioning from reasoning to content
                                if in_reasoning {
                                    in_reasoning = false;
                                    if !content_buffer.is_empty() {
                                        let remaining = format!("{}\n", content_buffer);
                                        content_buffer.clear();
                                        let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
                                            chunk: remaining,
                                        });
                                    }
                                    let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
                                        chunk: "</think>\n".to_string(),
                                    });
                                }
                                content_buffer.push_str(content);

                                // Check for complete lines (ending with \n)
                                while let Some(line_end) = content_buffer.find('\n') {
                                    // Extract complete line INCLUDING the newline
                                    let complete_line = content_buffer[..=line_end].to_string();
                                    content_buffer = content_buffer[line_end + 1..].to_string();

                                    // Emit complete line to frontend
                                    let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
                                        chunk: {
                                            if contains_channel_marker(&complete_line) {
                                                log::warn!(
                                                    "[LLM] channel marker leaked into a chat reply (model {}, {} messages) - stops were {:?}",
                                                    model_name, all_messages.len(), chat_stop_strings(&model_name)
                                                );
                                            }
                                            translate_gemma_thought_markers(&complete_line)
                                        },
                                    });
                                }
                                // A long line with no end yet: send what has arrived.
                                if let Some(part) = take_long_line_part(&mut content_buffer) {
                                    let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData { chunk: part });
                                }
                            }

                            // Live search progress from the proxy's search adapter
                            // ("Searching the web (3)..." / the executed query)  - 
                            // forwarded on its own channel so the frontend can show
                            // it without touching the model-loading state.
                            if let Some(status) = parsed.get("search_status").and_then(|v| v.as_str()) {
                                let _ = app.emit(&format!("chat-stream-search-{}", request_id), StreamChunkData {
                                    chunk: status.to_string(),
                                });
                            }

                            // Capture usage data if present (typically in the final chunk)
                            if let Some(usage) = parsed.get("usage") {
                                if let (Some(prompt), Some(completion), Some(total)) = (
                                    usage["prompt_tokens"].as_u64(),
                                    usage["completion_tokens"].as_u64(),
                                    usage["total_tokens"].as_u64(),
                                ) {
                                    usage_data = Some(StreamUsageData {
                                        prompt_tokens: prompt as u32,
                                        completion_tokens: completion as u32,
                                        total_tokens: total as u32,
                                        provider_fingerprint: provider_fingerprint.clone(),
                                        prompt_per_second: None,
                                        engine: None,
                                        tokens_per_second: server_tps,
                                    });
                                }
                            }

                            // Capture web sources from search-grounded models
                            // (Perplexity/Sonar send `search_results` with
                            // title + url). Latest non-empty set wins.
                            if let Some(results) = parsed.get("search_results").and_then(|v| v.as_array()) {
                                let found: Vec<SourceItem> = results
                                    .iter()
                                    .filter_map(|r| {
                                        let url = r["url"].as_str()?.to_string();
                                        let title = r["title"].as_str().unwrap_or(&url).to_string();
                                        Some(SourceItem { url, title })
                                    })
                                    .collect();
                                if !found.is_empty() {
                                    sources = found;
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => {
                // The engine dying mid-answer used to reach the person as
                // "Stream error: error decoding response body". Say what
                // happened, and that it is ours to fix.
                let engine_died = SEAT_FLAGS[seat].load_failed.load(std::sync::atomic::Ordering::SeqCst)
                    || !chat_server_health_ok(seat).await;
                let lost = if engine_died && is_local { crate::card_lost::after_failure().await } else { None };
                if let (Some(crate::card_lost::Lost::Once), false, false, Some(wanted)) = (lost, wrote, tried_again, model.clone().filter(|m| m.ends_with(".gguf"))) {
                    tried_again = true;
                    _turn = None;
                    (seat, _turn) = fresh_engine(&app, &state, &wanted).await?;
                    stream = ask_engine(seat).await.and_then(|r| r.error_for_status()).map_err(|e| format!("Failed to connect to llama-server: {e}"))?.bytes_stream();
                    sse_buffer.clear();
                    continue 'reading;
                }
                let error_msg = if let Some(lost) = lost {
                    lost.words().to_string()
                } else if engine_died {
                    log::error!("[LLM] the engine stopped while answering: {e}");
                    "The AI engine stopped while it was answering. That is a problem on our side, not something you did. A diagnostics report (Settings, Help and diagnostics) shows us why.".to_string()
                } else {
                    format!("Stream error: {}", e)
                };
                println!("[LLM] {}", error_msg);
                let _ = app.emit(&format!("chat-stream-error-{}", request_id), StreamErrorData {
                    error: error_msg.clone(),
                });
                return Err(error_msg);
            }
        }
    }

    // Emit any remaining buffered content at the end
    if !content_buffer.is_empty() {
        let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
            chunk: translate_gemma_thought_markers(&content_buffer),
        });
    }

    // Emit usage data if captured (fallback for streams that end without [DONE])
    if let Some(ref mut usage) = usage_data {
        finish_usage(usage, server_tps, prompt_tps, first_bytes_at, last_bytes_at);
        crate::read_speed::note(&app, &model_name, prompt_tps, prompt_read);
        if model_name != "remote" {
            if let Some(tps) = usage.tokens_per_second {
                let key = if mlx_serving { format!("mlx:{}", model_name) } else { model_name.clone() };
                crate::model_stats::record_speed(&app, &key, usage.completion_tokens, tps);
            }
        }
    }
    if let Some(ref usage) = usage_data {
        let _ = app.emit(&format!("chat-stream-usage-{}", request_id), usage.clone());
    }

    // Emit web sources if captured (fallback path)
    if !sources.is_empty() {
        let _ = app.emit(&format!("chat-stream-sources-{}", request_id), sources.clone());
    }

    // Some providers (notably Perplexity/Sonar) close the stream without a
    // `data: [DONE]` sentinel, so the handler above never fires. Always emit
    // the completion event here so the UI leaves the "thinking" state.
    let _ = app.emit(&format!("chat-stream-{}", request_id), StreamChunkData {
        chunk: "[DONE]".to_string(),
    });

    Ok(())
}

/// Tell the online-model service to end a reply the person stopped. Dropping
/// the connection is not enough: the service's host does not report it, so
/// the provider would write (and meter) the whole reply. Best effort, off the
/// stream's path. `token` = the one the reply started with; a fresh fetch is
/// only the fallback, since after an identity switch it is refused.
pub(crate) fn stop_online_reply(app: tauri::AppHandle, client: reqwest::Client, request_id: String, token: Option<String>) {
    tauri::async_runtime::spawn(async move {
        let token = match token {
            Some(t) => t,
            None => match crate::flowsta::get_access_token(&app).await {
                Ok(t) => t,
                Err(_) => {
                    log::warn!("[LLM] online reply {} - no token to end it at the service with", request_id);
                    return;
                }
            },
        };
        let sent = client
            .post(format!("{}/v1/chat/cancel", crate::flowsta::proxy_url()))
            .bearer_auth(token)
            .json(&serde_json::json!({ "id": request_id }))
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await;
        match sent {
            Ok(r) => log::info!("[LLM] online reply {} ended at the service: {}", request_id, r.status()),
            Err(e) => log::warn!("[LLM] online reply {} - the stop did not reach the service: {}", request_id, e),
        }
    });
}

/// Cancel the active streaming chat completion.
/// Called from the frontend Stop button.
#[tauri::command]
pub async fn cancel_chat_completion(
    state: State<'_, LLMState>,
    request_id: Option<String>,
) -> Result<(), String> {
    let stopped = state.live_streams.stop(request_id.as_deref());
    log::info!("[LLM] Stop for {}: {} live stream(s) stopped", request_id.as_deref().unwrap_or("every reply"), stopped);
    Ok(())
}

/// Ends an online reply at the service if it is dropped while still armed -
/// the shape of a caller that went away mid-reply (an agent turn cancelled,
/// an outside tool that closed its connection). Disarm when the reply ends.
pub(crate) struct OnlineReplyGuard {
    armed: Option<(tauri::AppHandle, reqwest::Client, String, Option<String>)>,
}

impl OnlineReplyGuard {
    pub(crate) fn new(app: tauri::AppHandle, client: reqwest::Client, request_id: String, token: Option<String>) -> Self {
        Self { armed: Some((app, client, request_id, token)) }
    }
    pub(crate) fn disarm(&mut self) {
        self.armed = None;
    }
}

impl Drop for OnlineReplyGuard {
    fn drop(&mut self) {
        if let Some((app, client, id, token)) = self.armed.take() {
            stop_online_reply(app, client, id, token);
        }
    }
}

/// One reply's stop handle. Dropping the guard releases the id.
pub struct StopHandle {
    flag: std::sync::atomic::AtomicBool,
    notify: tokio::sync::Notify,
}

impl StopHandle {
    pub fn is_stopped(&self) -> bool {
        self.flag.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn stop(&self) {
        self.flag.store(true, std::sync::atomic::Ordering::Relaxed);
        self.notify.notify_waiters();
    }
    /// Resolves once this reply has been stopped (at once if it already was).
    pub async fn stopped(&self) {
        loop {
            let waiting = self.notify.notified();
            if self.is_stopped() {
                return;
            }
            waiting.await;
        }
    }
}

#[derive(Default, Clone)]
pub struct LiveStreams(std::sync::Arc<std::sync::Mutex<LiveMap>>);

#[derive(Default)]
struct LiveMap {
    live: std::collections::HashMap<String, std::sync::Arc<StopHandle>>,
    /// Ids stopped before their reply registered (Stop pressed in the moment
    /// between the send and the stream starting). Such a reply starts stopped.
    early: std::collections::VecDeque<String>,
}

pub struct LiveStream {
    id: String,
    handle: std::sync::Arc<StopHandle>,
    streams: LiveStreams,
}

impl std::ops::Deref for LiveStream {
    type Target = StopHandle;
    fn deref(&self) -> &StopHandle {
        &self.handle
    }
}

impl Drop for LiveStream {
    fn drop(&mut self) {
        let mut map = self.streams.0.lock().unwrap_or_else(|e| e.into_inner());
        // Only our own entry: an id reused by a later reply is not ours.
        if map.live.get(&self.id).is_some_and(|h| std::sync::Arc::ptr_eq(h, &self.handle)) {
            map.live.remove(&self.id);
        }
    }
}

impl LiveStreams {
    /// Is a stream with this id already running?
    /// Replies streaming right now.
    pub fn count(&self) -> usize {
        self.0.lock().map(|m| m.live.len()).unwrap_or(0)
    }

    pub fn is_live(&self, id: &str) -> bool {
        let map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        map.live.contains_key(id)
    }

    pub fn register(&self, id: &str) -> LiveStream {
        let handle = std::sync::Arc::new(StopHandle {
            flag: std::sync::atomic::AtomicBool::new(false),
            notify: tokio::sync::Notify::new(),
        });
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = map.early.iter().position(|e| e == id) {
            map.early.remove(at);
            handle.stop();
        }
        map.live.insert(id.to_string(), handle.clone());
        LiveStream { id: id.to_string(), handle, streams: self.clone() }
    }

    /// Stop one reply by id, or every reply streaming NOW when no id is
    /// given. Returns how many were stopped. A reply that starts afterwards
    /// is never affected - unless it is the very id that was named.
    pub fn stop(&self, id: Option<&str>) -> usize {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match id {
            Some(id) => match map.live.get(id) {
                Some(h) => {
                    h.stop();
                    1
                }
                None => {
                    if map.early.len() >= 16 {
                        map.early.pop_front();
                    }
                    map.early.push_back(id.to_string());
                    0
                }
            },
            None => {
                map.live.values().for_each(|h| h.stop());
                map.live.len()
            }
        }
    }
}

#[cfg(test)]
mod live_stream_tests {
    use super::LiveStreams;

    #[tokio::test]
    async fn a_stop_reaches_its_own_reply_and_no_other() {
        let streams = LiveStreams::default();
        let old = streams.register("old");
        let other = streams.register("other");
        assert_eq!(streams.stop(Some("old")), 1);
        assert!(old.is_stopped());
        assert!(!other.is_stopped());
        // The reply that follows a stop starts clean and leaves the old one stopped.
        let next = streams.register("next");
        assert!(!next.is_stopped());
        assert!(old.is_stopped());
        // Already stopped: the wait resolves at once.
        tokio::time::timeout(std::time::Duration::from_millis(200), old.stopped()).await.expect("stopped() resolves");
    }

    #[tokio::test]
    async fn a_waiting_reply_hears_the_stop_and_a_finished_one_is_released() {
        let streams = LiveStreams::default();
        let reply = streams.register("r1");
        let s2 = streams.clone();
        let stopper = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            s2.stop(None)
        });
        tokio::time::timeout(std::time::Duration::from_secs(2), reply.stopped()).await.expect("the wait ends on stop");
        assert_eq!(stopper.await.unwrap(), 1);
        drop(reply);
        assert_eq!(streams.stop(None), 0);
    }

    #[test]
    fn a_stop_that_arrives_before_the_reply_starts_is_kept_for_it() {
        let streams = LiveStreams::default();
        assert_eq!(streams.stop(Some("soon")), 0);
        assert!(streams.register("soon").is_stopped());
        assert!(!streams.register("soon").is_stopped(), "kept once, not forever");
        assert!(!streams.register("another").is_stopped());
    }

    #[test]
    fn a_reused_id_is_not_released_by_the_older_reply() {
        let streams = LiveStreams::default();
        let first = streams.register("same");
        let second = streams.register("same");
        drop(first);
        assert_eq!(streams.stop(Some("same")), 1);
        assert!(second.is_stopped());
    }
}

#[cfg(test)]
mod load_failure_classification_tests {
    use super::{looks_like_oom, looks_like_open_failure};

    #[test]
    fn open_failure_lines_are_not_oom() {
        // Real lines from a Windows load failure under a non-ASCII profile.
        let lines = [
            "0.00.134.744 E gguf_init_from_file: failed to open GGUF file 'C:\\Users\\G?lsah\\...' (No such file or directory)",
            "E llama_model_load: error loading model: llama_model_loader: failed to load model from C:\\...",
        ];
        assert!(looks_like_open_failure(lines[0]));
        assert!(!looks_like_oom(lines[0]));
        assert!(!looks_like_oom(lines[1]));
    }

    #[test]
    fn oom_is_matched_as_a_word_not_a_fragment() {
        assert!(looks_like_oom("CUDA error: OOM while allocating"));
        assert!(looks_like_oom("process was oom-killed"));
        assert!(!looks_like_oom("not enough room in the context window"));
        assert!(!looks_like_oom("tensor 'blk.0.ffn_up_exps.weight' zoomed past the bloom filter"));
    }

    #[test]
    fn oom_lines_are_not_open_failures() {
        let l = "ggml_vulkan: ErrorOutOfDeviceMemory while trying to allocate";
        assert!(looks_like_oom(l));
    }

    #[test]
    fn vm_stat_available_counts_free_inactive_speculative_purgeable() {
        let text = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free:                              111844.\nPages active:                            200000.\nPages inactive:                          150000.\nPages speculative:                        20000.\nPages throttled:                              0.\nPages wired down:                        100000.\nPages purgeable:                          30000.\n";
        let (avail, wired) = super::parse_vm_stat(text).unwrap();
        assert_eq!(avail, (111_844 + 150_000 + 20_000 + 30_000) * 16384);
        assert_eq!(wired, 100_000 * 16384);
        assert!(super::parse_vm_stat("nothing here").is_none());
    }

    #[test]
    fn consecutive_user_turns_merge_text_and_parts() {
        let a = serde_json::json!("first question");
        let b = serde_json::json!("second question");
        assert_eq!(super::merge_user_content(a, b), serde_json::json!("first question\n\nsecond question"));
        let a = serde_json::json!("look at this");
        let b = serde_json::json!([{ "type": "image_url", "image_url": { "url": "data:x" } }]);
        let m = super::merge_user_content(a, b);
        assert_eq!(m.as_array().unwrap().len(), 2);
        assert_eq!(m[0]["type"], "text");
        assert_eq!(m[1]["type"], "image_url");
    }

    #[test]
    fn rejected_models_are_tracked_apart_from_too_big() {
        let name = "test-rejected-model.gguf".to_string();
        assert!(!super::is_model_rejected(name.clone()));
        super::rejected_set().lock().unwrap().insert(name.clone());
        assert!(super::is_model_rejected(name.clone()));
        assert!(!super::is_model_too_big(name.clone()));
        super::rejected_set().lock().unwrap().remove(&name);
    }

    #[test]
    fn model_rejection_is_classified_not_crashed() {
        // The exact field line (Nemotron 3.5, 08-24): engine rejects the file.
        let l = "0.00.377.544 E llama_model_load: error loading model: check_tensor_dims: tensor 'blk.5.ssm_in.weight' not found";
        assert!(super::looks_like_model_rejected(l));
        assert!(!looks_like_oom(l));
        assert!(super::looks_like_device_unsupported(l).is_none());
        // A device verdict is NOT a file rejection.
        assert!(!super::looks_like_model_rejected("error loading model: Unsupported device"));
        // Healthy load lines don't match.
        assert!(!super::looks_like_model_rejected("srv load_model: loading model 'a.gguf'"));
        assert!(!looks_like_open_failure(l));
    }
}

#[cfg(test)]
mod gemma_thought_tests {
    use super::{looks_like_device_unsupported, translate_gemma_thought_markers};

    #[test]
    fn opening_marker_becomes_think_tag() {
        assert_eq!(translate_gemma_thought_markers("<unused94>thought\n"), "<think>\n");
    }

    #[test]
    fn bare_opening_marker_still_translates() {
        // Some completions omit the literal "thought" word after the marker.
        assert_eq!(translate_gemma_thought_markers("<unused94>"), "<think>\n");
    }

    #[test]
    fn closing_marker_mid_line_splits_reasoning_from_answer() {
        // The real shape: reasoning's last sentence fused to the answer.
        let line = "advice aligns with best practices.<unused95>Okay, experiencing pain\n";
        assert_eq!(
            translate_gemma_thought_markers(line),
            "advice aligns with best practices.\n</think>\nOkay, experiencing pain\n"
        );
    }

    #[test]
    fn ordinary_lines_pass_through_untouched() {
        let line = "1.  **Identify the core symptom:** sharp pain.\n";
        assert_eq!(translate_gemma_thought_markers(line), line);
    }

    #[test]
    fn device_unsupported_classifier_matches_the_field_lines() {
        // The EXACT lines from the two field diagnostics that drove this.
        // GTX 960M (Maxwell) on our CUDA build:
        assert_eq!(
            looks_like_device_unsupported(
                "0.03.435.338 E CUDA error: no kernel image is available for execution on the device"
            ),
            Some("cuda-arch")
        );
        // MX230 behind Windows' Dozen layer (no native Vulkan driver):
        assert_eq!(
            looks_like_device_unsupported(
                "ggml_vulkan: device Vulkan0 does not support 16-bit storage."
            ),
            Some("vulkan-driver")
        );
        assert_eq!(
            looks_like_device_unsupported(
                "0.02.502.592 E llama_model_load: error loading model: Unsupported device"
            ),
            Some("vulkan-driver")
        );
        // OOM and ordinary output must NOT read as a device verdict.
        assert_eq!(
            looks_like_device_unsupported("ggml_vulkan: ErrorOutOfDeviceMemory"),
            None
        );
        assert_eq!(
            looks_like_device_unsupported("srv load_model: loading model 'gemma.gguf'"),
            None
        );
    }
}

/// Headless matrix - the engine-path checks that do not need the GUI, run on
/// the dev box BEFORE a beta is cut (`cargo test --lib -- --ignored live_matrix
/// --nocapture`). Drives the SHIPPED bundled binary (`src-tauri/bin/`) the
/// way the app does: same flags, same fit math, same MoE decision, a real
/// chat completion, the server's own timings. Needs a MoE model in the
/// models dir that does not fit the card (LFM2.5-8B-A1B on the dev box).
/// One live-matrix leg at a time: each spawns a llama-server that owns the
/// card; in parallel they starve each other and both fail to load.
#[cfg(test)]
pub(crate) static LIVE_MATRIX_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod stop_chain_tests {
    use super::*;

    /// Which processes count as our own engine on a port: an engine by
    /// name, started with `--port <port>`, and our child or our own binary.
    /// Everything else on the port is left alone (a person's own server on
    /// 8080 was killed by the old start, and a Caddy it could not kill got
    /// every prompt).
    #[test]
    fn only_our_own_engine_on_the_port_counts_as_ours() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let chat = args(&["-m", "model.gguf", "--host", "127.0.0.1", "--port", "8080"]);
        assert!(is_our_engine_on("llama-server", &chat, 8080, true, false), "this app's chat engine");
        assert!(is_our_engine_on("llama-server", &chat, 8080, false, true), "our binary from an earlier session");
        assert!(!is_our_engine_on("llama-server", &chat, 8080, false, false), "a person's own llama-server");
        assert!(!is_our_engine_on("llama-server", &args(&["--port", "8091"]), 8080, true, true), "our embedding server is not the chat engine");
        assert!(!is_our_engine_on("caddy", &chat, 8080, true, true), "not an engine");
        assert!(!is_our_engine_on("python3", &chat, 8080, true, false), "not an engine, even as our child");
        assert!(is_our_engine_on("swiftlm", &args(&["--port=8080"]), 8080, true, false), "the MLX engine, --port=");
        assert!(!is_our_engine_on("llama-server", &args(&["--port", "18080"]), 8080, true, true), "a port that only ends the same way");
        assert!(is_our_engine_on(BUNDLED_ENGINE, &chat, 8080, true, false), "the bundled engine by its own name");
        assert!(is_our_engine_on("yourowai-llama-", &chat, 8080, false, true) == cfg!(target_os = "linux"), "Linux names a process by its first 15 characters");
    }

    /// The bundled engine as Linux names a running process (its file
    /// name's first 15 characters, `yourowai-llama-`), our child on the
    /// port: ours, read the way the start reads it.
    #[test]
    #[cfg(target_os = "linux")]
    fn our_engine_is_found_by_its_linux_short_name() {
        use std::os::unix::fs::PermissionsExt;
        use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System, UpdateKind};
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join(BUNDLED_ENGINE);
        std::fs::write(&bin, "#!/bin/sh\nsleep 30\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A file just written can be "busy" for a moment while another test forks.
        let mut child = (0..20)
            .find_map(|_| std::process::Command::new(&bin).args(["--port", "18197"]).spawn().map_err(|_| std::thread::sleep(std::time::Duration::from_millis(50))).ok())
            .expect("the stand-in engine starts");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let sys = System::new_with_specifics(RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing().with_exe(UpdateKind::Always).with_cmd(UpdateKind::Always)));
        let p = sys.process(Pid::from_u32(child.id())).expect("the engine is listed");
        let name = p.name().to_string_lossy().into_owned();
        let me = Pid::from_u32(std::process::id());
        let (ours, other_port) = (is_our_engine_process(p, me, &[], 18197), is_our_engine_process(p, me, &[], 18196));
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(name, "yourowai-llama-", "Linux's short name");
        assert!(ours, "our child engine on its port");
        assert!(!other_port, "not on another port");
    }

    /// Live (headless matrix): a listener that is not ours is named and
    /// never ended, and the app's own client connection to the port is not
    /// taken for a holder (0.8.0-beta.2 killed itself on an 8 GB Mac when a
    /// sweep listed every pid on the port).
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn live_matrix_a_foreign_listener_is_named_and_left_running() {
        let port = 18199u16;
        let script = format!(
            "import socket,time\ns=socket.socket()\ns.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1)\ns.bind(('127.0.0.1',{port}))\ns.listen(4)\nc,_=s.accept()\ntime.sleep(60)"
        );
        let mut listener = std::process::Command::new("python3").args(["-c", &script]).spawn().expect("python3 to run a listener");
        let mut client = None;
        for _ in 0..50 {
            if let Ok(c) = std::net::TcpStream::connect(("127.0.0.1", port)) {
                client = Some(c);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _client = client.expect("connected to the listener");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let pids = listening_pids(port);
        assert!(pids.contains(&listener.id().to_string()), "the listener is named: {:?}", pids);
        assert!(!pids.contains(&std::process::id().to_string()), "our client end is not a holder: {:?}", pids);
        assert!(port_holder(port).is_some_and(|h| h.contains("python")), "the log names the program");
        assert!(!crate::ports::bindable(port));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let still_running = listener.try_wait().expect("listener state").is_none();
        let _ = listener.kill();
        assert!(still_running, "a listener that is not ours is never ended");
    }

    /// The port sweep must name the LISTENER only: the app's own client
    /// connection to the port (foreign address = the port) is not a
    /// holder of it, and killing that pid kills the app (Mac beta.2).
    #[test]
    fn netstat_port_sweep_names_listeners_not_our_client_end() {
        let text = "\
Active Connections\r\n\
\r\n\
  Proto  Local Address          Foreign Address        State           PID\r\n\
  TCP    127.0.0.1:8091         0.0.0.0:0              LISTENING       4120\r\n\
  TCP    127.0.0.1:8091         127.0.0.1:52411        ESTABLISHED     4120\r\n\
  TCP    127.0.0.1:52411        127.0.0.1:8091         ESTABLISHED     3300\r\n\
  TCP    127.0.0.1:52412        127.0.0.1:8091         CLOSE_WAIT      3300\r\n\
  TCP    127.0.0.1:18091        0.0.0.0:0              LISTENING       9999\r\n\
  UDP    127.0.0.1:8091         *:*                                    7777\r\n";
        assert_eq!(netstat_listening_pids(text, "8091"), vec!["4120".to_string()]);
        assert!(netstat_listening_pids(text, "8092").is_empty());
    }

    /// The full runtime chain the leak escaped through: models-dir memo ->
    /// header read -> template marker -> stop list. Skips when the model
    /// file is not on this machine.
    #[test]
    fn tool_marker_reaches_the_stop_list() {
        let home = std::env::var("HOME").unwrap_or_default();
        let dir = std::path::Path::new(&home).join(".local/share/com.solar.yourowai/models");
        let model = "LFM2.5-8B-A1B-Q4_K_M.gguf";
        if !dir.join(model).exists() {
            eprintln!("SKIP: {model} not present");
            return;
        }
        remember_models_dir(&dir);
        let stops = chat_stop_strings(model);
        let listed: Vec<&str> = stops.as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert!(
            listed.contains(&"<|tool_call_start|>"),
            "the template-declared tool marker must reach the stop list: {listed:?}"
        );
    }

    #[test]
    fn turn_closer_reaches_the_stop_list() {
        let home = std::env::var("HOME").unwrap_or_default();
        let dir = std::path::Path::new(&home).join(".local/share/com.solar.yourowai/models");
        let model = "gemma-4-E2B-it-Q4_K_M.gguf";
        if !dir.join(model).exists() {
            eprintln!("SKIP: {model} not present");
            return;
        }
        remember_models_dir(&dir);
        let stops = chat_stop_strings(model);
        let listed: Vec<&str> = stops.as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert!(listed.contains(&"<turn|>"), "Gemma 4's template closer must reach the stop list: {listed:?}");
    }

    #[test]
    fn nvidia_smi_memory_parses_and_sums() {
        let d = parse_nvidia_smi_memory("5738, 8188\n").unwrap();
        assert_eq!((d.used_mib, d.total_mib, d.free_mib()), (5738, 8188, 2450));
        let two = parse_nvidia_smi_memory("1024, 8192\n2048, 12288\n").unwrap();
        assert_eq!((two.used_mib, two.total_mib), (3072, 20480));
        assert!(parse_nvidia_smi_memory("").is_none());
        assert!(parse_nvidia_smi_memory("No devices were found\n").is_none());
        assert!(parse_nvidia_smi_memory("[N/A], [N/A]\n").is_none());
    }

    /// The driver answers on a box that has nvidia-smi (the dev box: a GTX
    /// 1050 Ti); elsewhere the query is None and the probe stays the source.
    #[tokio::test]
    async fn driver_vram_answers_when_nvidia_smi_exists() {
        let has = std::process::Command::new("nvidia-smi").arg("-L").output().map(|o| o.status.success()).unwrap_or(false);
        let d = driver_vram().await;
        if has {
            let d = d.expect("nvidia-smi present but no figure parsed");
            assert!(d.total_mib > 0 && d.used_mib <= d.total_mib, "{d:?}");
        } else {
            assert!(d.is_none());
        }
    }

    #[test]
    fn load_calibration_matches_shape_and_reads_old_records() {
        let c = LoadCalibration { ctx: 16384, kv_q8: true, moe_cpu_layers: None, predicted_gb: 5.1, actual_gb: 4.7, at: 0 };
        assert!(c.matches(16384, true));
        assert!(!c.matches(131072, true), "another context is another footprint");
        assert!(!c.matches(16384, false), "another cache mode too");
        // A record without the newer fields (or ctx 0) applies to any shape.
        let old: LoadCalibration = serde_json::from_str(r#"{"predicted_gb":5.7,"actual_gb":3.1,"at":1}"#).unwrap();
        assert!(old.matches(4096, false) && old.moe_cpu_layers.is_none());
    }

    #[test]
    fn the_apple_silicon_floor_reads_macos_versions() {
        let floor = APPLE_SILICON_MIN_MACOS;
        for old in ["11.7.10", "12.7.6", "13.0", "13.2.1", "13"] {
            assert!(macos_below(Some(old), floor), "{old} is below 13.3");
        }
        for ok in ["13.3", "13.3.1", "13.6.4", "14.0", "15.3.1", "26.0"] {
            assert!(!macos_below(Some(ok), floor), "{ok} is supported");
        }
        // Unreadable never warns.
        assert!(!macos_below(None, floor));
        assert!(!macos_below(Some("Unknown"), floor));
    }

    #[test]
    fn loader_refusals_are_recognized_and_ordinary_lines_are_not() {
        // macOS dyld, as printed when a binary needs a newer macOS.
        assert!(looks_like_loader_refusal(
            "dyld[612]: Symbol not found: __ZNSt3__113__hash_memoryEPKvm\n  Referenced from: llama-server (built for macOS 15.0 which is newer than running OS)"
        ));
        assert!(looks_like_loader_refusal("dyld: Library not loaded: /opt/homebrew/opt/openssl@3/lib/libssl.3.dylib"));
        // The Linux loader.
        assert!(looks_like_loader_refusal(
            "llama-server: /lib/x86_64-linux-gnu/libc.so.6: version `GLIBC_2.38' not found (required by llama-server)"
        ));
        // Ordinary engine output must never trip it.
        assert!(!looks_like_loader_refusal("llama_model_load: error loading model: missing tensor 'blk.0.attn_q.weight'"));
        assert!(!looks_like_loader_refusal("ggml_vulkan: Found 1 Vulkan devices:"));
        assert!(!looks_like_loader_refusal("srv  load_model: failed to open gguf file: No such file or directory"));
    }

    #[test]
    fn turn_markers_strip_from_stored_text() {
        assert_eq!(strip_turn_markers("established doctrines.<turn|>"), "established doctrines.");
        assert_eq!(strip_turn_markers("<|turn>model\nhello<end_of_turn>"), "model\nhello");
        assert_eq!(strip_turn_markers("plain words"), "plain words");
    }
}

#[cfg(test)]
mod live_download_cpu {
    //! MEASURE the download loop's CPU cost before changing it (the plan: "downloads
    //! take a full core" - the Holochain team's 0.8.0 report). Streams one real
    //! file two ways and reports this process's CPU seconds per wall second:
    //! (a) the shipped shape - a blocking write_all per network chunk plus a
    //! progress-map lock per chunk; (b) an 8 MB BufWriter with progress per
    //! buffer. `cargo test --lib -- --ignored live_download_cpu --nocapture`.
    //! Downloads ~170 MB twice from a pinned Hugging Face URL; deletes the files.
    const URL: &str = "https://huggingface.co/ggml-org/Julia-1-GGUF/resolve/16fee1794920/Julia-1-Q8_0.gguf";

    fn cpu_seconds() -> f64 {
        // utime + stime of this process, in clock ticks -> seconds.
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
        let after = stat.rsplit(')').next().unwrap_or("");
        let f: Vec<&str> = after.split_whitespace().collect();
        let ticks: f64 = f.get(11).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) + f.get(12).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        ticks / 100.0
    }

    async fn run(label: &str, buffered: bool) {
        use futures::StreamExt;
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("yoai-dl-cpu-{label}.bin"));
        let client = reqwest::Client::builder().build().unwrap();
        let resp = client.get(URL).send().await.expect("request");
        let total = resp.content_length().unwrap_or(0);
        let mut stream = resp.bytes_stream();
        let raw = std::fs::File::create(&path).unwrap();
        let mut plain = Some(raw);
        let mut buf: Option<std::io::BufWriter<std::fs::File>> = None;
        if buffered {
            buf = Some(std::io::BufWriter::with_capacity(8 * 1024 * 1024, plain.take().unwrap()));
        }
        let progress = std::sync::Mutex::new(std::collections::HashMap::<String, (u64, u64)>::new());
        let (cpu0, t0) = (cpu_seconds(), std::time::Instant::now());
        let (mut downloaded, mut chunks, mut since_progress) = (0u64, 0u64, 0u64);
        while let Some(item) = stream.next().await {
            let chunk = item.expect("chunk");
            chunks += 1;
            downloaded += chunk.len() as u64;
            if let Some(w) = buf.as_mut() {
                w.write_all(&chunk).unwrap();
                since_progress += chunk.len() as u64;
                if since_progress >= 8 * 1024 * 1024 {
                    progress.lock().unwrap().insert(label.to_string(), (downloaded, total));
                    since_progress = 0;
                }
            } else {
                plain.as_mut().unwrap().write_all(&chunk).unwrap();
                progress.lock().unwrap().insert(label.to_string(), (downloaded, total));
            }
        }
        if let Some(mut w) = buf.take() { w.flush().unwrap(); } else { plain.as_mut().unwrap().flush().unwrap(); }
        let (cpu, wall) = (cpu_seconds() - cpu0, t0.elapsed().as_secs_f64());
        eprintln!(
            "[download-cpu] {label}: {:.1} MB in {wall:.1} s ({:.1} MB/s), {chunks} chunks (avg {:.1} KB), CPU {cpu:.2} s = {:.0}% of one core",
            downloaded as f64 / 1e6,
            downloaded as f64 / 1e6 / wall,
            downloaded as f64 / chunks.max(1) as f64 / 1024.0,
            cpu / wall * 100.0
        );
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    #[ignore]
    async fn live_download_cpu_shipped_vs_buffered() {
        run("shipped-per-chunk", false).await;
        run("buffered-8mb", true).await;
    }
}

#[cfg(test)]
mod live_matrix {
    #[test]
    fn gpu_summary_names_each_distinct_card() {
        let g = 1024u64.pow(3);
        assert_eq!(super::gpu_summary_name(&[("RTX 4070".into(), 12 * g)]), "RTX 4070");
        assert_eq!(super::gpu_summary_name(&[("RTX 5060 Ti".into(), 16 * g), ("RTX 5060 Ti".into(), 16 * g)]), "2× RTX 5060 Ti");
        // the Blackwell box: one of each, biggest first, never "2× <first card>"
        assert_eq!(
            super::gpu_summary_name(&[("RTX 5060 Ti".into(), 16 * g), ("RTX PRO 6000".into(), 96 * g), ("RTX 4090".into(), 24 * g)]),
            "RTX PRO 6000 (96 GB) + RTX 4090 (24 GB) + RTX 5060 Ti (16 GB)"
        );
    }

    /// The engine's --reasoning flag follows each model's own template:
    /// `auto` where the template has no thinking switch (the model thinks
    /// regardless; `auto` makes the engine extract it), `off` where it
    /// declares one. Reads the files in the dev box's models folder.
    #[test]
    #[ignore]
    fn live_matrix_reasoning_flag_follows_the_template() {
        let dir = models_dir();
        super::remember_models_dir(&dir);
        let mut seen = 0;
        for entry in std::fs::read_dir(&dir).expect("models dir") {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            if !name.ends_with(".gguf") || name.contains("mmproj") {
                continue;
            }
            let meta = crate::gguf::read_meta(&dir.join(&name)).expect("gguf meta");
            let flag = super::reasoning_flag_for(Some(&name));
            let declares = meta.template_enable_thinking || meta.template_reasoning_strength || super::is_harmony_model(&name);
            println!("{name}: switch={declares} -> --reasoning {flag}");
            assert_eq!(flag, if declares { "off" } else { "auto" }, "{name}");
            seen += 1;
        }
        assert!(seen > 0, "no models in {}", dir.display());
    }

    /// Field, 0.9.0 on Intel HD 4600: the driver lacks 16-bit storage, the
    /// retry on the processor passed `-ngl 0` alone, the engine opened the
    /// same device and failed again. Run on this box: with `-ngl 0` alone
    /// the engine logs "using device Vulkan1" and sits on the card; with
    /// `--device none` it does not.
    #[test]
    fn a_processor_fallback_keeps_the_engine_off_every_graphics_device() {
        let a = super::processor_only_args();
        assert!(a.windows(2).any(|w| w[0] == "--device" && w[1] == "none"));
        // still read as a processor start by the crash ladder and the helpers
        assert!(a.windows(2).any(|w| w[0] == "-ngl" && w[1] == "0"));
        assert!(super::args_force_cpu(&a));
    }

    #[test]
    fn a_helper_on_the_processor_is_read_into_memory_not_mapped() {
        let a = super::helper_processor_args();
        assert!(a.windows(2).any(|w| w[0] == "--device" && w[1] == "none"));
        assert!(a.windows(2).any(|w| w[0] == "-ngl" && w[1] == "0"));
        // mapped + repacked held 4.03 GB; read into memory 2.73 GB, same speed
        assert!(a.windows(2).any(|w| w[0] == "--load-mode" && w[1] == "none"));
        // still recognized as a processor start by the code that asks
        assert!(super::args_force_cpu(&a));
    }

    #[test]
    fn a_processor_footprint_never_overwrites_the_card_one() {
        assert_eq!(super::processor_record_key("model.gguf"), "model.gguf@cpu");
        assert_ne!(super::processor_record_key("model.gguf"), "model.gguf");
    }

    use super::*;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    const PORT: u16 = 18099;
    const CTX: u64 = 8192;

    struct KillOnDrop(Child);
    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn shipped_binary() -> std::path::PathBuf {
        let triple = if cfg!(target_os = "windows") {
            "x86_64-pc-windows-msvc.exe"
        } else if cfg!(target_os = "macos") {
            if cfg!(target_arch = "aarch64") { "aarch64-apple-darwin" } else { "x86_64-apple-darwin" }
        } else {
            "x86_64-unknown-linux-gnu"
        };
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("bin")
            .join(format!("llama-server-{triple}"))
    }

    fn models_dir() -> std::path::PathBuf {
        if let Ok(d) = std::env::var("YOAI_MODELS_DIR") {
            return d.into();
        }
        let home = std::env::var("HOME").unwrap_or_default();
        std::path::Path::new(&home).join(".local/share/com.solar.yourowai/models")
    }

    /// Pooled free VRAM of the discrete devices the shipped binary sees.
    fn free_vram_gb(bin: &std::path::Path) -> Option<f64> {
        let out = Command::new(bin).arg("--list-devices").output().ok()?;
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        let discrete: Vec<GpuDevice> =
            parse_gpu_devices(&text).into_iter().filter(|d| !d.integrated).collect();
        if discrete.is_empty() {
            return None;
        }
        Some(discrete.iter().map(|d| d.free_mib).sum::<u64>() as f64 / 1024.0)
    }

    /// A mixture-of-experts model bigger than the card loads with its
    /// experts split to the CPU by the app's own rule, serves a real chat
    /// completion, and reports its own generation speed.
    #[tokio::test]
    #[ignore]
    async fn moe_offload_end_to_end() {
        let _one_at_a_time = LIVE_MATRIX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let bin = shipped_binary();
        assert!(bin.exists(), "shipped engine binary missing at {}", bin.display());
        let dir = models_dir();
        let model = std::env::var("YOAI_MATRIX_MODEL").unwrap_or_else(|_| "LFM2.5-8B-A1B-Q4_K_M.gguf".into());
        let path = dir.join(&model);
        if !path.exists() {
            eprintln!("[matrix] SKIP: {} not present", path.display());
            return;
        }
        let meta = crate::gguf::read_meta(&path).expect("model header reads");
        assert!(meta.is_moe(), "{model} is not a MoE model");
        let size = std::fs::metadata(&path).unwrap().len();
        let (weights_gb, kv_gb, need_gb) = crate::fit::model_need(&meta, size, CTX);
        let free = free_vram_gb(&bin);
        eprintln!(
            "[matrix] {model}: {} layers, {} experts ({} used), weights {weights_gb:.2} GB, KV@{CTX} {kv_gb:.2} GB, need {need_gb:.2} GB, free VRAM {:?}",
            meta.n_layers, meta.n_experts, meta.n_experts_used, free
        );

        let mut args: Vec<String> = vec![
            "--port".into(), PORT.to_string(), "--host".into(), "127.0.0.1".into(),
            "--no-webui".into(), "--reasoning".into(), "off".into(),
            "--ctx-size".into(), CTX.to_string(), "--fit".into(), "off".into(),
            "--model".into(), model.clone(),
        ];
        // The app's decision, verbatim (llm.rs start path): MoE + does not fit
        // -> --n-cpu-moe N from the file's tensor table, --cpu-moe as the floor.
        let mut decision = "fits the card - no offload".to_string();
        if let Some(free) = free {
            if crate::fit::moe_offload_wanted(need_gb, free) {
                let n_layers = meta.expert_bytes_per_layer.len();
                match crate::fit::moe_cpu_layers(&meta, kv_gb, free) {
                    Some(n) if n < n_layers => {
                        decision = format!(
                            "--n-cpu-moe {n} of {n_layers} ({:.2} GB on the card)",
                            crate::fit::moe_need_gb(&meta, n, kv_gb)
                        );
                        args.push("--n-cpu-moe".into());
                        args.push(n.to_string());
                    }
                    _ => {
                        decision = "--cpu-moe (all experts on CPU)".into();
                        args.push("--cpu-moe".into());
                    }
                }
            }
        } else {
            eprintln!("[matrix] no discrete GPU seen - CPU run (no offload decision to test)");
        }
        eprintln!("[matrix] decision: {decision}");
        // Optional speculative-decoding arm (YOAI_MATRIX_SPEC_TYPE=ngram-cache|
        // ngram-mod|ngram-simple|ngram-map-k4v|draft-mtp...; draft file via
        // YOAI_MATRIX_DRAFT=<file in the models dir>).
        if let Ok(t) = std::env::var("YOAI_MATRIX_SPEC_TYPE") {
            if !t.is_empty() && t != "none" {
                args.push("--spec-type".into());
                args.push(t.clone());
                if let Ok(d) = std::env::var("YOAI_MATRIX_DRAFT") {
                    args.push("--spec-draft-model".into());
                    args.push(d);
                }
                eprintln!("[matrix] speculative: {t}");
            }
        }

        let child = Command::new(&bin)
            .args(&args)
            .current_dir(&dir)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn llama-server");
        let mut guard = KillOnDrop(child);
        // Drain stderr in a thread so a chatty load never blocks on a full pipe.
        let stderr = guard.0.stderr.take().unwrap();
        let log_lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = log_lines.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(stderr).lines().map_while(Result::ok) {
                sink.lock().unwrap().push(line);
            }
        });

        let client = local_http();
        let t0 = Instant::now();
        let deadline = t0 + Duration::from_secs(240);
        loop {
            if let Ok(Some(status)) = guard.0.try_wait() {
                let tail = log_lines.lock().unwrap().iter().rev().take(15).cloned().collect::<Vec<_>>();
                panic!("llama-server exited during load ({status}); tail:\n{}", tail.join("\n"));
            }
            if let Ok(r) = client.get(format!("http://127.0.0.1:{PORT}/health")).send().await {
                if r.status().is_success() {
                    break;
                }
            }
            assert!(Instant::now() < deadline, "server not healthy after 240 s");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        eprintln!("[matrix] loaded in {:.1} s", t0.elapsed().as_secs_f64());

        let prompt = std::env::var("YOAI_MATRIX_PROMPT").unwrap_or_else(|_| "In about 120 words, explain why the sky is blue.".into());
        let max_tokens: u64 = std::env::var("YOAI_MATRIX_MAX_TOKENS").ok().and_then(|v| v.parse().ok()).unwrap_or(800);
        let mut body = serde_json::json!({
            "model": model,
            "messages": [{"role": "user", "content": prompt}],
            "max_tokens": max_tokens,
            "temperature": 0,
            "stream": false,
            "stop": chat_stop_strings(&model),
        });
        // Chat-turn shape by default - exactly what the app sends (budget 0, or
        // gpt-oss's effort low); YOAI_MATRIX_REASONING_BUDGET=-1 = Report shape
        // (thinking open), =N overrides the budget.
        let mut controls = chat_turn_reasoning_controls(&model);
        if let Some(b) = std::env::var("YOAI_MATRIX_REASONING_BUDGET").ok().and_then(|b| b.parse::<i64>().ok()) {
            // Thinking left open, or a budget of its own: the opener is allowed again.
            controls.budget = if b < 0 { None } else { Some(b) };
            controls.keep_out = None;
        }
        controls.apply(&mut body);
        eprintln!("[matrix] reasoning controls: {controls:?}");
        let resp: serde_json::Value = client
            .post(format!("http://127.0.0.1:{PORT}/v1/chat/completions"))
            .json(&body)
            .timeout(Duration::from_secs(300))
            .send()
            .await
            .expect("chat request")
            .json()
            .await
            .expect("chat json");
        let content = resp["choices"][0]["message"]["content"].as_str().unwrap_or("");
        let reasoning = resp["choices"][0]["message"]["reasoning_content"].as_str().unwrap_or("");
        let tps = resp["timings"]["predicted_per_second"].as_f64().unwrap_or(0.0);
        let n_gen = resp["timings"]["predicted_n"].as_u64().unwrap_or(0);
        let pp = resp["timings"]["prompt_per_second"].as_f64().unwrap_or(0.0);
        let draft_n = resp["timings"]["draft_n"].as_u64().unwrap_or(0);
        let draft_acc = resp["timings"]["draft_n_accepted"].as_u64().unwrap_or(0);
        eprintln!(
            "[matrix] reply {} chars (reasoning {} chars), {n_gen} tokens, gen {tps:.1} tok/s, prompt {pp:.1} tok/s, draft {draft_acc}/{draft_n} accepted",
            content.len(), reasoning.len()
        );
        eprintln!(
            "[matrix] first line: {}",
            content.lines().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(120).collect::<String>()
        );
        assert!(!content.trim().is_empty(), "reply had no visible content");
        assert!(tps > 0.0, "server reported no generation timing");
        assert!(n_gen >= 20, "reply too short to measure ({n_gen} tokens)");
    }
}

#[cfg(test)]
mod background_choice_tests {
    use super::{background_model_choice, BackgroundChoice};

    #[test]
    fn background_rides_the_loaded_model() {
        assert_eq!(background_model_choice("a.gguf", Some("b.gguf"), true), BackgroundChoice::Serve("b.gguf".into()));
        assert_eq!(background_model_choice("a.gguf", Some("a.gguf"), true), BackgroundChoice::Serve("a.gguf".into()));
    }

    #[test]
    fn background_steps_aside_when_nothing_is_up() {
        assert_eq!(background_model_choice("a.gguf", None, true), BackgroundChoice::StepAside);
        assert_eq!(background_model_choice("a.gguf", Some("b.gguf"), false), BackgroundChoice::StepAside);
        assert_eq!(background_model_choice("a.gguf", Some(""), true), BackgroundChoice::StepAside);
    }
}

#[cfg(test)]
mod load_turn_tests {
    #[test]
    fn a_direct_answer_is_asked_for_the_way_the_template_takes_it() {
        use super::{direct_answer_for, DirectAnswer};
        // Most templates: the engine's budget closes the thinking.
        let plain = direct_answer_for(None, None);
        assert_eq!(plain, DirectAnswer { budget: Some(0), effort: None, keep_out: None });
        let mut body = serde_json::json!({});
        plain.apply(&mut body);
        assert_eq!(body, serde_json::json!({ "reasoning_budget_tokens": 0 }));
        // A template steered only by effort, opener known: effort, budget
        // and the opener kept out, together.
        let mut body = serde_json::json!({});
        direct_answer_for(Some("none"), Some(200008)).apply(&mut body);
        assert_eq!(body, serde_json::json!({ "reasoning_budget_tokens": 0, "reasoning_effort": "none", "logit_bias": [[200008, false]] }));
        // The same model offered tools: the effort alone, so a short
        // thought decides whether a tool is needed.
        let mut body = serde_json::json!({ "tools": [{ "type": "function" }] });
        direct_answer_for(Some("none"), Some(200008)).apply(&mut body);
        assert_eq!(body, serde_json::json!({ "tools": [{ "type": "function" }], "reasoning_effort": "none" }));
        // Tools change nothing for a template the budget reaches.
        let mut body = serde_json::json!({ "tools": [{ "type": "function" }] });
        plain.apply(&mut body);
        assert_eq!(body["reasoning_budget_tokens"], 0);
        // Opener not known: the effort alone, and no budget (budget 0
        // without the opener kept out can loop).
        assert_eq!(direct_answer_for(Some("low"), None), DirectAnswer { budget: None, effort: Some("low"), keep_out: None });
        // An opener means nothing for a template the budget already reaches.
        assert_eq!(direct_answer_for(None, Some(5)), plain);
    }

    #[test]
    fn a_reply_is_opened_as_text_for_a_template_that_leaves_the_turn_to_the_model() {
        use super::direct_answer_for;
        let effort_only = direct_answer_for(Some("none"), Some(200008));
        let no_tools = serde_json::json!({ "messages": [] });
        let tools = serde_json::json!({ "tools": [{ "type": "function" }] });
        // No tools offered: the reply is opened for it.
        assert!(effort_only.opens_reply_as_text(&no_tools));
        assert!(effort_only.opens_reply_as_text(&serde_json::json!({ "tools": [] })));
        // Tools offered: the model opens its own turn, so it can call one.
        assert!(!effort_only.opens_reply_as_text(&tools));
        // Opener not known, or a template the budget reaches: nothing is opened.
        assert!(!direct_answer_for(Some("low"), None).opens_reply_as_text(&no_tools));
        assert!(!direct_answer_for(None, None).opens_reply_as_text(&no_tools));
    }

    #[test]
    fn expert_passes_flag_goes_only_on_a_split_load_and_once() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
        let mut dense = s(&["--model", "a.gguf", "--ctx-size", "8192"]);
        assert!(!super::keep_expert_passes_on_processor(&mut dense));
        assert!(!dense.iter().any(|a| a == "--no-op-offload"));
        let mut split = s(&["--model", "a.gguf", "--n-cpu-moe", "21"]);
        assert!(super::keep_expert_passes_on_processor(&mut split));
        assert!(!super::keep_expert_passes_on_processor(&mut split));
        assert_eq!(split.iter().filter(|a| *a == "--no-op-offload").count(), 1);
        let mut all = s(&["--model", "a.gguf", "--cpu-moe"]);
        assert!(super::keep_expert_passes_on_processor(&mut all));
        // a file that cannot be read leaves the arguments alone
        let mut unknown = s(&["--model", "no-such-file.gguf", "--cpu-moe"]);
        super::expert_split_guard(std::path::Path::new("/nonexistent"), &mut unknown);
        assert!(!unknown.iter().any(|a| a == "--no-op-offload"));
    }

    use super::*;

    #[test]
    fn a_load_beside_another_takes_no_more_room_than_it_is_given() {
        // No limit: what the sizing gave.
        assert_eq!(room_beside(32768, 0, 0), 32768);
        // A limit under the sizing holds.
        assert_eq!(room_beside(32768, 0, 8192), 8192);
        // A limit over the sizing changes nothing.
        assert_eq!(room_beside(8192, 0, 16384), 8192);
        // What a turn asked the load to reach comes before the limit.
        assert_eq!(room_beside(32768, 16384, 8192), 16384);
        // Each seat keeps what its next load is asked for.
        SEAT_FLAGS[SECOND].max_ctx_next_load.store(8192, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(SEAT_FLAGS[FIRST].max_ctx_next_load.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(SEAT_FLAGS[SECOND].max_ctx_next_load.swap(0, std::sync::atomic::Ordering::SeqCst), 8192);
    }

    #[test]
    fn what_the_second_seat_holds_counts_only_while_its_engine_is_ours() {
        // (Only this test touches the second seat's engine record.)
        SEAT_FLAGS[SECOND].held_vram_mib.store(3686, std::sync::atomic::Ordering::SeqCst);
        SEAT_FLAGS[SECOND].held_ram_mib.store(512, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(second_seat_holds_gb(), (0.0, 0.0), "no engine of ours there: nothing held");
        chat_server_started(SECOND, 4242);
        let (card, ram) = second_seat_holds_gb();
        assert!((card - 3.6).abs() < 0.01 && (ram - 0.5).abs() < 0.01, "{card} {ram}");
        // The latest load was the second seat's: the idle rule's figure is its.
        SEAT_FLAGS[FIRST].free_after_load_mib.store(2100, std::sync::atomic::Ordering::SeqCst);
        chat_server_ended(SECOND, 4242);
        seat_holds_nothing(SECOND);
        assert_eq!(second_seat_holds_gb(), (0.0, 0.0));
        assert_eq!(SEAT_FLAGS[FIRST].free_after_load_mib.load(std::sync::atomic::Ordering::SeqCst), 0, "the figure from before no longer describes the card");
    }

    #[test]
    fn a_model_that_failed_beside_another_is_remembered_for_this_run() {
        assert!(!failed_beside("made-up-a.gguf"));
        note_failed_beside("made-up-a.gguf");
        note_failed_beside("made-up-a.gguf");
        assert!(failed_beside("made-up-a.gguf"));
        assert!(!failed_beside("made-up-b.gguf"));
        assert_eq!(FAILED_BESIDE.lock().unwrap().iter().filter(|m| m.as_str() == "made-up-a.gguf").count(), 1);
    }

    #[test]
    fn only_an_ordinary_turn_may_be_loaded_beside_the_model_in_hand() {
        for reason in ["chat", "chat-switch", "page-ensure", "inference-api"] {
            assert!(may_load_beside(reason, false), "{reason}");
            assert!(!may_load_beside(reason, true), "{reason} with a picture reader is the first seat's");
        }
        for reason in ["agent-session", "vision-sidecar", "context-grow", "engine-switch", "fine-tune", "ensure-vision", "matrix-headroom", "anything else"] {
            assert!(!may_load_beside(reason, false), "{reason}");
        }
    }

    #[test]
    fn a_turn_longer_than_the_second_seats_room_takes_the_first_seat() {
        // Three characters to a token, and the reply it allows.
        assert_eq!(turn_tokens_estimate(9_000, 1_024), 4_024);
        assert_eq!(turn_tokens_estimate(0, 400), 400);
        // The chat allows a reply as long as its whole room: the room kept
        // for a reply is what counts, or an ordinary turn would not fit.
        assert_eq!(turn_tokens_estimate(3_000, 8_192), 1_000 + 2_048);
        assert!(turn_tokens_estimate(3_000, 8_192) < 8_192);
        SEAT_FLAGS[SECOND].ctx_size.store(8192, std::sync::atomic::Ordering::Relaxed);
        assert!(!outgrows_second_seat(SECOND, 8_192));
        assert!(outgrows_second_seat(SECOND, 8_193));
        // The first seat's model is never moved for this.
        assert!(!outgrows_second_seat(FIRST, 1_000_000));
        SEAT_FLAGS[SECOND].ctx_size.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    #[tokio::test]
    async fn a_model_is_found_in_the_seat_that_holds_it() {
        let state = LLMState::new();
        assert_eq!(seat_with(&state, "a.gguf").await, None);
        *state.seat(FIRST).current_model.lock().await = Some("a.gguf".into());
        *state.seat(SECOND).current_model.lock().await = Some("b.gguf".into());
        assert_eq!(seat_with(&state, "a.gguf").await, Some(FIRST));
        assert_eq!(seat_with(&state, "b.gguf").await, Some(SECOND));
        assert_eq!(seat_with(&state, "c.gguf").await, None);
        assert!(loaded_is(&state, "a.gguf").await);
        // Each seat's engine has a port of its own.
        assert_ne!(seat_port(FIRST), seat_port(SECOND));
        assert_eq!(seat_port(FIRST), chat_port());
    }

    #[tokio::test]
    async fn a_load_takes_its_turn_after_the_reply_in_progress_and_holds_it() {
        // Nothing in progress: the load has its turn at once.
        let turn = load_takes_its_turn("a-model.gguf").await;
        assert!(turn.is_some());
        // While the load holds its turn, no reply can start.
        assert!(CHAT_ONE_AT_A_TIME.try_acquire().is_err());
        drop(turn);

        // A reply in progress: the load waits for it to end.
        let reply = CHAT_ONE_AT_A_TIME.acquire().await.unwrap();
        let started = std::time::Instant::now();
        let ending = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            drop(reply);
        });
        let turn = load_takes_its_turn("another-model.gguf").await;
        assert!(turn.is_some());
        assert!(started.elapsed() >= std::time::Duration::from_millis(250), "the load went ahead under the reply");
        ending.await.unwrap();
    }
}
