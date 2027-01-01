//! One-click diagnostic report: everything a support conversation needs,
//! gathered and redacted on this side of the IPC boundary and written to a
//! file the user controls. Nothing is uploaded anywhere.
//!
//! Every collector is wrapped so a failure prints INSIDE the report
//! ("collector failed: ...") instead of silently omitting a section - a
//! support file must explain its own gaps.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

use crate::commands_holochain::HolochainState;

const LOG_TAIL_LINES: usize = 500;
const CRASH_LOOKBACK_DAYS: u64 = 7;
/// Strings that identify our processes in OS crash records.
const PROCESS_MARKERS: &[&str] = &[
    "Your Own AI",
    "Your.Own.AI",
    "your-own-ai",
    "yourowai",
    "llama-server",
];

#[tauri::command]
pub async fn export_diagnostics(app: AppHandle, path: String) -> Result<String, String> {
    // An empty path means "save it somewhere sensible yourself" - used by the
    // startup-failure escape hatch, which has no file dialog available. Prefer
    // the Desktop (most findable), fall back to home, then the app data dir.
    let path = if path.trim().is_empty() {
        let name = format!(
            "your-own-ai-diagnostics-{}.txt",
            utc_now_string().replace([':', ' '], "-")
        );
        let dir = app
            .path()
            .desktop_dir()
            .or_else(|_| app.path().home_dir())
            .or_else(|_| app.path().app_data_dir())
            .map_err(|e| format!("Could not find a place to save the report: {e}"))?;
        dir.join(name).to_string_lossy().to_string()
    } else {
        path
    };

    let report = build_report(&app).await;
    std::fs::write(&path, report).map_err(|e| format!("Could not write the report: {e}"))?;
    Ok(path)
}

/// Same report, straight to the clipboard - for the support flows where
/// "attach the file from your Desktop" is itself a hurdle (asked for after
/// the first Windows beta reports). Returns the report length so the UI can
/// confirm something real was copied.
#[tauri::command]
pub async fn copy_diagnostics(app: AppHandle) -> Result<usize, String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let report = build_report(&app).await;
    let len = report.len();
    app.clipboard()
        .write_text(report)
        .map_err(|e| format!("Could not copy to the clipboard: {e}"))?;
    Ok(len)
}

async fn build_report(app: &AppHandle) -> String {
    let mut r = String::new();

    let _ = writeln!(r, "Your Own AI diagnostic report");
    let _ = writeln!(r, "Generated: {} (UTC)", utc_now_string());
    let _ = writeln!(
        r,
        "App version: {} ({} {})",
        app.package_info().version,
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let _ = writeln!(
        r,
        "Webview: {}",
        tauri::webview_version().unwrap_or_else(|e| format!("unknown ({e})"))
    );

    section(&mut r, "System", &system_section());
    section(&mut r, "GPU safety", &gpu_section(&app));
    section(&mut r, "Downloaded models", &models_section(&app).await);
    section(&mut r, "Conductor", &conductor_section(&app));
    section(&mut r, "Recent routing decisions", &routing_section(&app));
    section(
        &mut r,
        "System crash records (last 7 days)",
        &crash_records(),
    );
    section(&mut r, BAD_RUN_TITLE.trim_start_matches("== "), &bad_run_section(&app));
    section(&mut r, "App log files", &log_list_section(&app));
    section(
        &mut r,
        &format!("{} (last {LOG_TAIL_LINES} lines)", LOG_TAIL_TITLE.trim_start_matches("== ")),
        &log_tail_section(&app),
    );

    let scrub = scrub_for(app);
    let mut in_log = false;
    redact(&r)
        .lines()
        .map(|line| {
            if line.starts_with("== ") {
                in_log = line.starts_with(LOG_TAIL_TITLE) || line.starts_with(BAD_RUN_TITLE);
            }
            if in_log { scrub.log_line(line) } else { scrub.line(line) }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const LOG_TAIL_TITLE: &str = "== App log tail";
const BAD_RUN_TITLE: &str = "== The last run that did not close cleanly";

/// The filter the truth matrix uses, with the app's own folders named by
/// what they are: which folder a line is about is what support asks first.
fn scrub_for(app: &AppHandle) -> crate::report_scrub::Scrub {
    use crate::report_scrub::{Scrub, Tail};
    let models = crate::llm::get_models_dir(app).ok();
    // A download that was stopped goes by the name of the file it will be.
    let names: Vec<String> = models
        .as_ref()
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_str().map(|n| n.trim_end_matches(".part").to_string())).collect())
        .unwrap_or_default();
    let paths = app.path();
    let mut folders = Vec::new();
    let mut add = |dir: Option<PathBuf>, label: &'static str, tail: Tail| {
        if let Some(d) = dir {
            folders.push((d, label, tail));
        }
    };
    add(std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())), "install folder", Tail::Whole);
    add(paths.resource_dir().ok(), "install folder", Tail::Whole);
    add(models, "models folder", Tail::First);
    add(paths.app_log_dir().ok(), "log folder", Tail::First);
    add(paths.app_data_dir().ok(), "app data", Tail::First);
    add(paths.app_local_data_dir().ok(), "app data", Tail::First);
    add(paths.app_cache_dir().ok(), "app cache", Tail::First);
    Scrub::for_this_computer(&names).with_folders(folders)
}

fn section(out: &mut String, title: &str, body: &str) {
    let _ = writeln!(out, "\n== {title} ==");
    let _ = writeln!(out, "{}", body.trim_end());
}

fn system_section() -> String {
    match crate::llm::get_system_info() {
        Ok(si) => {
            let gpu = match &si.gpu_name {
                Some(name) if si.gpu_integrated => {
                    format!("{name} (integrated, shares system memory)")
                }
                Some(name) => match si.total_vram_gb {
                    Some(v) if name.contains(" + ") => format!("{name} - models are sized against the biggest, {v:.1}GB"),
                    Some(v) => format!("{name} ({v:.1}GB VRAM)"),
                    None => name.clone(),
                },
                None => "none detected".to_string(),
            };
            format!(
                "OS: {} {}\nCPU: {} ({} cores)\nMemory: {:.1}GB total, {:.1}GB available now (what models are graded against)\nGraphics: {}",
                si.os_name,
                si.os_version,
                si.cpu_brand,
                si.cpu_count,
                si.total_memory_gb,
                si.available_memory_gb,
                gpu
            )
        }
        Err(e) => format!("collector failed: {e}"),
    }
}

fn gpu_section(app: &AppHandle) -> String {
    let st = crate::gpu_safety::gpu_safe_mode_status(app.clone());
    format!(
        "Safe mode (forced CPU): {}\nCUDA laddered out: {}\nDevice unsupported: {}",
        if st.active { "ACTIVE" } else { "no" },
        if st.cuda_disabled { "yes" } else { "no" },
        // The deterministic verdict ("vulkan-driver" = a driver update may
        // fix it; "cuda-arch" = card below the CUDA build's floor).
        st.device_unsupported.as_deref().unwrap_or("no"),
    )
}

async fn models_section(app: &AppHandle) -> String {
    // Deliberately RAW - every file in the models dir, not the model
    // picker's filtered view. Vision projectors, embedding models, and
    // interrupted downloads all explain symptoms the filtered list hides
    // (an embedding model alone can put the GPU to work while the picker
    // says "none"). Each .gguf gets a header parse: a file that completed
    // its download but was later mangled (antivirus quarantine, disk
    // trouble) reads UNREADABLE here instead of looking healthy.
    let dir = match crate::llm::get_models_dir(app) {
        Ok(d) => d,
        Err(e) => return format!("collector failed: {e}"),
    };
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) => return format!("collector failed: {e}"),
    };
    let mut lines: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let size_gb = std::fs::metadata(&path)
            .map(|m| m.len() as f64 / 1024_f64.powi(3))
            .unwrap_or(0.0);
        let lower = name.to_lowercase();
        if lower.ends_with(".gguf.part") || lower.ends_with(".part") {
            lines.push(format!(
                "{name} ({size_gb:.1}GB, interrupted download - resumes on the next attempt)"
            ));
            continue;
        }
        if !lower.ends_with(".gguf") {
            lines.push(format!("{name} ({size_gb:.1}GB, unexpected file)"));
            continue;
        }
        let kind = if lower.contains("mmproj") {
            ", vision projector"
        } else {
            ""
        };
        match crate::gguf::read_meta(&path) {
            Ok(meta) if meta.is_embedding() => {
                lines.push(format!("{name} ({size_gb:.1}GB, embedding model, header OK)"));
            }
            Ok(_) => lines.push(format!("{name} ({size_gb:.1}GB{kind}, header OK)")),
            Err(e) => lines.push(format!(
                "{name} ({size_gb:.1}GB{kind}, HEADER UNREADABLE: {e})"
            )),
        }
    }
    if lines.is_empty() {
        return "none".to_string();
    }
    lines.sort();
    lines.join("\n")
}

fn conductor_section(app: &AppHandle) -> String {
    let ready = app
        .try_state::<Arc<HolochainState>>()
        .map(|s| s.manager.get().is_some());
    match ready {
        Some(true) => "ready (conductor running, app websocket connected)".to_string(),
        Some(false) => "NOT ready (conductor not fully started)".to_string(),
        None => "state unavailable".to_string(),
    }
}

fn routing_section(app: &AppHandle) -> String {
    let decisions = crate::router::recent_routing_decisions();
    let mut lines: Vec<String> = crate::router::missed_searches(app).into_iter().collect();
    if decisions.is_empty() {
        lines.push("none this session".to_string());
    }
    lines.extend(decisions.iter().map(|d| format!("[{}] {} - {}", d.at_ms, d.model, d.reason)));
    lines.join("\n")
}

fn log_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_log_dir().map_err(|e| e.to_string())
}

/// All log files with sizes and modified times, newest first.
fn log_list_section(app: &AppHandle) -> String {
    let dir = match log_dir(app) {
        Ok(d) => d,
        Err(e) => return format!("collector failed: {e}"),
    };
    match sorted_log_files(&dir) {
        Ok(files) if files.is_empty() => "no log files found".to_string(),
        Ok(files) => files
            .iter()
            .map(|(p, len, age_secs)| {
                format!(
                    "{} ({:.1}KB, modified {}m ago)",
                    p.file_name().unwrap_or_default().to_string_lossy(),
                    *len as f64 / 1024.0,
                    age_secs / 60
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Err(e) => format!("collector failed: {e}"),
    }
}

/// Tail of the newest log file. Rotation keeps every file (KeepAll), so the
/// newest by mtime is the live one.
fn log_tail_section(app: &AppHandle) -> String {
    let dir = match log_dir(app) {
        Ok(d) => d,
        Err(e) => return format!("collector failed: {e}"),
    };
    let files = match sorted_log_files(&dir) {
        Ok(f) => f,
        Err(e) => return format!("collector failed: {e}"),
    };
    let Some((newest, _, _)) = files.first() else {
        return "no log files found".to_string();
    };
    match std::fs::read_to_string(newest) {
        Ok(content) => {
            let (lines, left_out) = without_older_runs(&content);
            let start = lines.len().saturating_sub(LOG_TAIL_LINES);
            let said = if left_out > 0 && start == 0 { format!("({left_out} lines of an older version left out: they can hold names)\n") } else { String::new() };
            format!("{said}{}", lines[start..].join("\n"))
        }
        Err(e) => format!("collector failed: {e}"),
    }
}

/// Logged once at each start by a version that says when it closes.
pub(crate) const RUN_SAYS_WHEN_IT_CLOSES: &str = "[run] this version logs a last line when a run closes cleanly";
/// The last line of a run that closed cleanly (`stop_everything`).
pub(crate) const RUN_CLOSED: &str = "[exit] closed cleanly";
/// Logged once at each start by a version whose log holds no names (of AIs,
/// projects, documents, conversations). A run without it is not sent.
pub(crate) const RUN_KEEPS_NAMES_OUT: &str = "[run] this version keeps names out of its log";

/// A run begins at a "Your Own AI <version> starting (" line.
fn is_run_start(line: &str) -> bool {
    line.contains("Your Own AI ") && line.contains(" starting (")
}

/// Pure: the lines of the live log written by a version that keeps names out
/// of it, and how many others there are. What stands before the first start
/// is this run's when nothing starts later, else of a run not known.
fn without_older_runs(log: &str) -> (Vec<&str>, usize) {
    let lines: Vec<&str> = log.lines().collect();
    let starts: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| is_run_start(l)).map(|(i, _)| i).collect();
    if starts.is_empty() {
        return (lines, 0);
    }
    let kept: Vec<&str> = starts
        .iter()
        .enumerate()
        .map(|(n, &from)| &lines[from..starts.get(n + 1).copied().unwrap_or(lines.len())])
        .filter(|run| run.iter().any(|l| l.contains(RUN_KEEPS_NAMES_OUT)))
        .flatten()
        .copied()
        .collect();
    let left_out = lines.len() - kept.len();
    (kept, left_out)
}

/// How much of a run that ended badly the report carries.
const BAD_RUN_TAIL_LINES: usize = 150;

/// Pure: the end of the most recent run in `log` that did not close cleanly,
/// with the line it started on. A run begins at a "Your Own AI <version>
/// starting (" line. The newest run is left out when `newest_is_running`
/// (it is the one writing the report). A run of a version from before runs
/// said when they close is not judged: it never says, clean or not.
///
/// `next` is the log file written after this one: a file that reaches its
/// size limit is set aside in the middle of a run, and the run goes on there.
/// What stands before the first start in `next` belongs to this file's newest
/// run (a long run was reported as one that ended badly, 2026-12-30).
pub(crate) fn last_bad_run(log: &str, newest_is_running: bool, next: Option<&str>) -> Option<String> {
    let is_start = is_run_start;
    let went_on: Vec<&str> = next.map(|n| n.lines().take_while(|l| !is_start(l)).collect()).unwrap_or_default();
    // It went on and `next` has no later start: that run is the one writing
    // the report, or it goes on in a file after `next`.
    let goes_on_past_next = !went_on.is_empty() && next.is_some_and(|n| !n.lines().any(is_start));
    let newest_is_running = newest_is_running || goes_on_past_next;
    let lines: Vec<&str> = log.lines().chain(went_on).collect();
    let starts: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| is_start(l)).map(|(i, _)| i).collect();
    let mut runs: Vec<&[&str]> = starts.iter().enumerate().map(|(n, &from)| &lines[from..starts.get(n + 1).copied().unwrap_or(lines.len())]).collect();
    if newest_is_running {
        runs.pop();
    }
    let bad = runs.into_iter().rev().find(|run| run.iter().any(|l| l.contains(RUN_SAYS_WHEN_IT_CLOSES)) && !run.iter().any(|l| l.contains(RUN_CLOSED)))?;
    if !bad.iter().any(|l| l.contains(RUN_KEEPS_NAMES_OUT)) {
        return Some(format!("started: {}\n(its {} lines are left out: that version's log can hold names)", bad[0], bad.len()));
    }
    let tail = &bad[bad.len().saturating_sub(BAD_RUN_TAIL_LINES)..];
    Some(format!("started: {}\n(its last {} of {} lines)\n{}", bad[0], tail.len(), bad.len(), tail.join("\n")))
}

/// The end of the last run that did not close cleanly, from the newest log
/// files (a crash's last lines are in the run before this one, which the
/// tail of the live log no longer shows once this run has written enough).
fn bad_run_section(app: &AppHandle) -> String {
    let dir = match log_dir(app) {
        Ok(d) => d,
        Err(e) => return format!("collector failed: {e}"),
    };
    let files = match sorted_log_files(&dir) {
        Ok(f) => f,
        Err(e) => return format!("collector failed: {e}"),
    };
    // The live file first (its newest run is this one), then the two before it.
    let mut next: Option<String> = None;
    for (n, (path, _, _)) in files.iter().take(3).enumerate() {
        let Ok(content) = std::fs::read_to_string(path) else {
            next = None;
            continue;
        };
        if let Some(found) = last_bad_run(&content, n == 0, next.as_deref()) {
            return format!("in {}\n{}", path.file_name().unwrap_or_default().to_string_lossy(), found);
        }
        next = Some(content);
    }
    "every recent run closed cleanly (or is from a version that does not say)".to_string()
}

/// (path, size, seconds-since-modified) for *.log files, newest first.
fn sorted_log_files(dir: &PathBuf) -> Result<Vec<(PathBuf, u64, u64)>, String> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "log") {
            continue;
        }
        let meta = entry.metadata().map_err(|e| e.to_string())?;
        let age = meta
            .modified()
            .ok()
            .and_then(|m| m.elapsed().ok())
            .map(|d| d.as_secs())
            .unwrap_or(u64::MAX);
        files.push((path, meta.len(), age));
    }
    files.sort_by_key(|(_, _, age)| *age);
    Ok(files)
}

// --- OS crash records -----------------------------------------------------

fn matches_marker(text: &str) -> bool {
    let lower = text.to_lowercase();
    PROCESS_MARKERS.iter().any(|m| lower.contains(&m.to_lowercase()))
}

#[cfg(target_os = "windows")]
fn crash_records() -> String {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let lookback_ms = CRASH_LOOKBACK_DAYS * 24 * 60 * 60 * 1000;
    let query = format!(
        "*[System[(EventID=1000 or EventID=1001) and TimeCreated[timediff(@SystemTime) <= {lookback_ms}]]]"
    );
    let out = std::process::Command::new("wevtutil")
        .args(["qe", "Application", &format!("/q:{query}"), "/f:text", "/c:100"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let out = match out {
        Ok(o) => o,
        Err(e) => return format!("collector failed: could not run wevtutil: {e}"),
    };
    if !out.status.success() {
        return format!(
            "collector failed: wevtutil exited with {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // Events are emitted as "Event[n]:" blocks; keep the ones about us.
    let mut kept = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        if line.starts_with("Event[") {
            if matches_marker(&current) {
                kept.push(current.clone());
            }
            current.clear();
        }
        current.push_str(line);
        current.push('\n');
    }
    if matches_marker(&current) {
        kept.push(current);
    }
    if kept.is_empty() {
        "no crash records for this app in the last 7 days".to_string()
    } else {
        kept.join("\n")
    }
}

#[cfg(target_os = "macos")]
fn crash_records() -> String {
    let Some(home) = dirs_home() else {
        return "collector failed: no home directory".to_string();
    };
    let dir = home.join("Library/Logs/DiagnosticReports");
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) => return format!("collector failed: could not read DiagnosticReports: {e}"),
    };
    let week = std::time::Duration::from_secs(CRASH_LOOKBACK_DAYS * 24 * 60 * 60);
    let mut ours: Vec<(PathBuf, u64)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        if !matches_marker(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(age) = meta.modified().and_then(|m| Ok(m.elapsed().unwrap_or_default())) else {
            continue;
        };
        if age <= week {
            ours.push((path, age.as_secs()));
        }
    }
    if ours.is_empty() {
        return "no crash reports for this app in the last 7 days".to_string();
    }
    ours.sort_by_key(|(_, age)| *age);
    let mut out = format!("{} report(s) found:\n", ours.len());
    for (path, _) in &ours {
        let _ = writeln!(out, "- {}", path.file_name().unwrap_or_default().to_string_lossy());
    }
    for (path, _) in ours.iter().take(3) {
        if let Ok(content) = std::fs::read_to_string(path) {
            let head: Vec<&str> = content.lines().take(30).collect();
            let _ = writeln!(
                out,
                "\n--- {} (first 30 lines) ---\n{}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                head.join("\n")
            );
            // The head is all metadata; WHY the process died lives in the
            // exception/termination records deep in the JSON body. Without
            // these lines a report says "it crashed" but not what for.
            if let Some(cause) = ips_cause(&content) {
                let _ = write!(out, "{cause}");
            }
        }
    }
    out
}

/// Extract the exception and termination records from a macOS .ips crash
/// report (one-line JSON summary, then a JSON body).
#[cfg(target_os = "macos")]
fn ips_cause(content: &str) -> Option<String> {
    let body_start = content.find('\n')?;
    let body: serde_json::Value = serde_json::from_str(content[body_start..].trim_start()).ok()?;
    let mut cause = String::new();
    for key in ["exception", "termination", "vmRegionInfo"] {
        if let Some(v) = body.get(key) {
            let _ = writeln!(cause, "{key}: {v}");
        }
    }
    (!cause.is_empty()).then_some(cause)
}

/// Only crash-shaped journal sources: kernel segfault/trap/oom lines,
/// systemd-coredump entries, and the coredump list - each filtered to our
/// process names. Grepping the whole journal for our names is wrong twice
/// over: desktop apps mirror stdout into the journal (re-capturing the app
/// log), and sudo records mentioning the installer carry the bare username.
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn crash_records() -> String {
    let mut found = Vec::new();
    let queries: [(&str, &[&str]); 2] = [
        (
            "kernel",
            // _TRANSPORT=kernel, NOT -k: -k means current-boot-only and
            // silently misses every crash from before the last reboot.
            &["_TRANSPORT=kernel", "--no-hostname", "--since", "7 days ago", "--no-pager", "-q", "-g", "segfault|traps|oom|out of memory"],
        ),
        (
            "systemd-coredump",
            &["--no-hostname", "--since", "7 days ago", "--no-pager", "-q", "-t", "systemd-coredump"],
        ),
    ];
    for (label, args) in &queries {
        match std::process::Command::new("journalctl").args(*args).output() {
            Ok(o) if o.status.success() => {
                for line in String::from_utf8_lossy(&o.stdout).lines() {
                    // The kernel cuts a process name to 15 characters.
                    if matches_marker(line) || line.contains("WebKitWebProces") {
                        found.push(line.to_string());
                    }
                }
            }
            Ok(o) => found.push(format!(
                "({label} query failed: {})",
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(e) => found.push(format!("({label} query failed: {e})")),
        }
    }
    if let Ok(o) = std::process::Command::new("coredumpctl")
        .args(["list", "--since", "7 days ago", "--no-pager"])
        .output()
    {
        if o.status.success() {
            for line in String::from_utf8_lossy(&o.stdout).lines() {
                if matches_marker(line) {
                    found.push(line.to_string());
                }
            }
        }
    }
    // Ubuntu keeps crashes as apport reports (no coredumpctl by default).
    // Only the report's own header fields are read, never the memory dump.
    if let Ok(dir) = std::fs::read_dir("/var/crash") {
        let week_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(CRASH_LOOKBACK_DAYS * 24 * 3600);
        let mut files: Vec<std::path::PathBuf> = dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "crash"))
            .filter(|p| p.file_name().is_some_and(|n| is_our_apport_report(&n.to_string_lossy())))
            .filter(|p| p.metadata().and_then(|m| m.modified()).map(|t| t >= week_ago).unwrap_or(false))
            .collect();
        files.sort();
        for path in files {
            use std::io::BufRead;
            let Ok(file) = std::fs::File::open(&path) else {
                found.push(format!("(crash report {} could not be read)", path.display()));
                continue;
            };
            let mut header = String::new();
            let mut reader = std::io::BufReader::new(file);
            let mut line = Vec::new();
            // The fields wanted come before the dump; stop there, and never
            // read more than the first part of the file.
            for _ in 0..20_000 {
                line.clear();
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                if line.starts_with(b"CoreDump:") {
                    break;
                }
                header.push_str(&String::from_utf8_lossy(&line));
            }
            found.push(format!("crash report {}:\n{}", path.display(), apport_summary(&header)));
        }
    }
    if found.is_empty() {
        "no crash records for this app in the last 7 days".to_string()
    } else {
        found.join("\n")
    }
}

/// An apport report (`/var/crash/<path with _ for />.<uid>.crash`) of this
/// app, its engine, or the webview's own process. The webview's process
/// serves every WebKitGTK program, so its reports are included and say
/// which program they are in their own fields.
#[cfg_attr(any(target_os = "windows", target_os = "macos"), allow(dead_code))]
fn is_our_apport_report(file_name: &str) -> bool {
    matches_marker(file_name) || file_name.contains("WebKitWebProcess")
}

/// The fields of an apport report that say what crashed and where, with
/// their continuation lines. Left out on purpose: the command line, the
/// working directory, the environment and the memory map (paths and names
/// of the person's own), and the dump itself.
#[cfg_attr(any(target_os = "windows", target_os = "macos"), allow(dead_code))]
fn apport_summary(header: &str) -> String {
    const KEEP: &[&str] = &["ProblemType", "Date", "ExecutablePath", "Package", "DistroRelease", "Signal", "SignalName", "SegvAnalysis", "SegvReason", "StacktraceTop", "Stacktrace"];
    let mut out = String::new();
    let mut keeping = false;
    let mut kept_lines = 0usize;
    for line in header.lines() {
        if line.starts_with(' ') {
            // A continuation of the field above; a full stack is capped.
            if keeping && kept_lines < 60 {
                out.push_str(line);
                out.push('\n');
                kept_lines += 1;
            }
            continue;
        }
        let key = line.split(':').next().unwrap_or("");
        keeping = KEEP.contains(&key);
        kept_lines = 0;
        if keeping {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod apport_tests {
    use super::*;

    #[test]
    fn a_report_keeps_what_crashed_and_drops_what_names_the_person() {
        let header = "ProblemType: Crash\nDate: Thu Nov 12 16:20:45 2026\nExecutablePath: /usr/bin/your-own-ai\nProcCmdline: /usr/bin/your-own-ai --profile /home/alice/x\nProcCwd: /home/alice\nProcEnviron:\n LANG=en_AU.UTF-8\n HOME=/home/alice\nProcMaps:\n 7d6ba12f1000-7d6ba4eaa000 r-xp /usr/lib/libwebkit2gtk-4.1.so.0\nSegvAnalysis:\n Segfault happened at: 0x7d6ba1bd1172\n PC (0x7d6ba1bd1172) ok\nSignal: 11\nSignalName: SIGSEGV\nStacktraceTop:\n ?? () from /usr/lib/x86_64-linux-gnu/libwebkit2gtk-4.1.so.0\n g_main_context_iteration ()\nUserGroups: adm sudo\n";
        let out = apport_summary(header);
        for wanted in ["ProblemType: Crash", "ExecutablePath: /usr/bin/your-own-ai", "Signal: 11", "SignalName: SIGSEGV", "Segfault happened at", "libwebkit2gtk-4.1.so.0", "g_main_context_iteration"] {
            assert!(out.contains(wanted), "missing {wanted}: {out}");
        }
        for dropped in ["alice", "ProcCmdline", "ProcEnviron", "LANG=", "ProcMaps", "UserGroups", "r-xp"] {
            assert!(!out.contains(dropped), "kept {dropped}: {out}");
        }
    }

    #[test]
    fn our_reports_are_the_apps_the_engines_and_the_webviews() {
        assert!(is_our_apport_report("_usr_bin_your-own-ai.1000.crash"));
        assert!(is_our_apport_report("_usr_lib_x86_64-linux-gnu_webkit2gtk-4.1_WebKitWebProcess.1000.crash"));
        assert!(is_our_apport_report("_usr_bin_yourowai-llama-server.1000.crash"));
        assert!(!is_our_apport_report("_opt_Signal_signal-desktop.1000.crash"));
        assert!(!is_our_apport_report("_usr_lib_x86_64-linux-gnu_webkit2gtk-4.1_MiniBrowser.1000.crash"));
    }
}

#[cfg(target_os = "macos")]
fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

// --- Redaction ------------------------------------------------------------

/// Strip the user's identity from the report: home directory (in every path
/// flavor that appears in logs) and lair pipe keys from pre-0.2.0 log lines.
fn redact(report: &str) -> String {
    let mut out = report.to_string();
    if let Some(home) = home_dir_string() {
        // As-is, forward-slash, and JSON/log-escaped backslash variants.
        let variants = [
            home.clone(),
            home.replace('\\', "/"),
            home.replace('\\', "\\\\"),
        ];
        for v in variants {
            if !v.is_empty() {
                out = out.replace(&v, "~");
            }
        }
    }
    redact_account(&redact_asked_titles(&redact_pipe_keys(&out)))
}

/// Windows writes who was signed in, and on which computer, into each of its
/// crash records: the account's name and number and the computer's name. A
/// Mac's crash report carries a fixed id for the computer.
fn redact_account(text: &str) -> String {
    text.lines()
        .map(|line| {
            let field = line.trim_start();
            for name in ["User Name:", "User:", "Computer:"] {
                if field.starts_with(name) {
                    return format!("{}{name} [redacted]", &line[..line.len() - field.len()]);
                }
            }
            if field.starts_with("\"crashReporterKey\"") {
                return "\"crashReporterKey\" : [redacted]".to_string();
            }
            redact_account_number(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A Windows account's number (`S-1-5-21-...`), wherever it stands.
fn redact_account_number(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find("S-1-5-21-") {
        out.push_str(&rest[..at]);
        out.push_str("[account]");
        let after = &rest[at + "S-1-5-21-".len()..];
        let end = after.find(|c: char| !(c.is_ascii_digit() || c == '-')).unwrap_or(after.len());
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// Versions before 0.9.9 logged what each permission request was for, the
/// command or the file, and their logs are still on people's machines.
fn redact_asked_titles(text: &str) -> String {
    text.lines()
        .map(|line| match (line.contains("[agent] permission asked:"), line.find(", title \"")) {
            (true, Some(from)) => match line.rfind("\", kind ") {
                Some(to) if to > from => format!("{}, title [redacted]{}", &line[..from], &line[to + 1..]),
                _ => format!("{}, title [redacted]", &line[..from]),
            },
            _ => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn home_dir_string() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        std::env::var("USERPROFILE").ok()
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("HOME").ok()
    }
}

/// Replace `?k=<base64url>` (lair connection keys in old logs) with a marker.
fn redact_pipe_keys(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find("?k=") {
        let (before, after) = rest.split_at(idx + 3);
        out.push_str(before);
        out.push_str("[redacted]");
        let end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(after.len());
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

// --- Time (no chrono dependency) ------------------------------------------

/// "YYYY-MM-DD HH:MM:SS" for now, UTC. Civil-from-days per Howard Hinnant.
pub(crate) fn utc_now_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!("{y:04}-{mth:02}-{d:02} {h:02}:{m:02}:{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_keys_are_redacted() {
        let input = "Connecting at named-pipe:\\\\.\\pipe\\0x-abc?k=fvRuE-1uVi4YSk5zz2yEu84sptrHRaXlAXkEj3rtaGY then more";
        let out = redact_pipe_keys(input);
        assert!(out.contains("?k=[redacted] then more"));
        assert!(!out.contains("fvRuE"));
    }

    #[test]
    fn what_a_permission_request_was_for_stays_out_of_the_report() {
        let old = "[t][app_lib::agent_bridge][INFO] [agent] permission asked: tool \"run_command\", title \"curl https://example.com -d \\\"my \\\", kind \\\" words\\\"\", kind \"execute\"\nnext line";
        assert_eq!(
            redact_asked_titles(old),
            "[t][app_lib::agent_bridge][INFO] [agent] permission asked: tool \"run_command\", title [redacted], kind \"execute\"\nnext line"
        );
        let new = "[agent] permission asked: tool \"run_command\", kind \"execute\"";
        assert_eq!(redact_asked_titles(new), new);
    }

    #[test]
    fn whose_computer_it_is_stays_out_of_the_report() {
        let old = "Event[1]\n  Event ID: 1001\n  User: S-1-5-21-1111111111-222222222-3333333333-1001\n  User Name: DESK-1\\sam\n  Computer: Desk-1\n  Description: \nP1: yourowai-llama-server.exe\nfor S-1-5-21-1-2-3-1001, twice";
        assert_eq!(
            redact_account(old),
            "Event[1]\n  Event ID: 1001\n  User: [redacted]\n  User Name: [redacted]\n  Computer: [redacted]\n  Description: \nP1: yourowai-llama-server.exe\nfor [account], twice"
        );
        assert_eq!(redact_account("  \"crashReporterKey\" : \"AAAA-BBBB\","), "\"crashReporterKey\" : [redacted]");
        let log = "[t][app_lib][INFO] Computer use is off";
        assert_eq!(redact_account(log), log);
    }

    #[test]
    fn pipe_key_at_end_of_text() {
        let out = redact_pipe_keys("x?k=abc123");
        assert_eq!(out, "x?k=[redacted]");
    }

    #[test]
    fn marker_matching_is_case_insensitive() {
        assert!(matches_marker("Faulting application name: YOUROWAI-holochain.exe"));
        assert!(!matches_marker("Faulting application name: notepad.exe"));
    }
}

#[cfg(test)]
mod bad_run_tests {
    use super::*;

    fn run(version: &str, says: bool, body: &[&str], closed: bool) -> String {
        let mut l = vec![format!("[t][app_lib][INFO] Your Own AI {version} starting (linux x86_64)")];
        if says {
            l.push(format!("[t][app_lib][INFO] {RUN_SAYS_WHEN_IT_CLOSES}"));
            l.push(format!("[t][app_lib][INFO] {RUN_KEEPS_NAMES_OUT}"));
        }
        l.extend(body.iter().map(|b| format!("[t][app_lib][INFO] {b}")));
        if closed {
            l.push(format!("[t][app_lib][INFO] {RUN_CLOSED}"));
        }
        l.join("\n")
    }

    #[test]
    fn lines_of_a_version_whose_log_held_names_are_not_sent() {
        let old = "[t] Your Own AI 0.9.8 starting (linux x86_64)\n[t] [run] this version logs a last line when a run closes cleanly\n[t] a title";
        let log = format!("[t] of a run before\n{old}\n{}", run("0.9.9", true, &["this run"], false));
        let (lines, left_out) = without_older_runs(&log);
        assert_eq!((lines.len(), left_out), (4, 4), "{lines:?}");
        assert!(!lines.join(" ").contains("title"));
        assert_eq!(without_older_runs("[t] a run\n[t] that went on in this file").0.len(), 2);
        let bad = last_bad_run(&log, true, None).expect("the older run never closed");
        assert!(bad.contains("0.9.8") && bad.contains("left out") && !bad.contains("title"), "{bad}");
    }

    #[test]
    fn the_run_before_this_one_that_never_closed_is_shown() {
        let log = [run("0.9.1", true, &["one"], true), run("0.9.1", true, &["two", "the last thing it did"], false), run("0.9.1", true, &["this run"], false)].join("\n");
        let found = last_bad_run(&log, true, None).expect("the middle run ended badly");
        assert!(found.contains("the last thing it did") && !found.contains("this run") && !found.contains("one\n"), "{found}");
        // Not the run writing the report, even though it has not closed.
        assert!(last_bad_run(&run("0.9.1", true, &["this run"], false), true, None).is_none());
        // The same file read as a rotated one: its newest run counts.
        assert!(last_bad_run(&run("0.9.1", true, &["crashed"], false), false, None).is_some());
    }

    #[test]
    fn clean_runs_and_runs_of_an_older_version_are_not_called_bad() {
        let clean = [run("0.9.1", true, &["a"], true), run("0.9.1", true, &["b"], true), run("0.9.1", true, &["now"], false)].join("\n");
        assert!(last_bad_run(&clean, true, None).is_none());
        // 0.9.0 never said when it closed: nothing can be told from its silence.
        let older = [run("0.9.0", false, &["quit by the person"], false), run("0.9.1", true, &["now"], false)].join("\n");
        assert!(last_bad_run(&older, true, None).is_none());
        // The most recent bad run wins over an older one.
        let two = [run("0.9.1", true, &["first crash"], false), run("0.9.1", true, &["second crash"], false), run("0.9.1", true, &["now"], false)].join("\n");
        assert!(last_bad_run(&two, true, None).unwrap().contains("second crash"));
    }

    #[test]
    fn a_run_that_goes_on_in_the_next_file_is_not_called_bad() {
        let full = run("0.9.8", true, &["the file is full here"], false);
        let end = format!("[t][app_lib][INFO] more of it\n[t][app_lib][INFO] {RUN_CLOSED}\n");
        let now = run("0.9.8", true, &["now"], false);
        // It closed cleanly in the next file.
        assert!(last_bad_run(&full, false, Some(&format!("{end}{now}"))).is_none());
        // It is still going there: the run writing the report.
        assert!(last_bad_run(&full, false, Some("[t][app_lib][INFO] more of it")).is_none());
        // It ended badly there: its last lines are the ones in the next file.
        let bad = last_bad_run(&full, false, Some(&format!("[t][app_lib][INFO] its last line\n{now}"))).unwrap();
        assert!(bad.contains("its last line") && !bad.contains("] now"), "{bad}");
        // The next file starts with a new run: this one ended where it stops.
        assert!(last_bad_run(&full, false, Some(&now)).is_some());
        // An older bad run in the full file is still found.
        let both = [run("0.9.8", true, &["crashed"], false), full].join("\n");
        assert!(last_bad_run(&both, false, Some(&format!("{end}{now}"))).unwrap().contains("crashed"));
    }

    #[test]
    fn a_long_run_is_cut_to_its_end() {
        let body: Vec<String> = (0..1000).map(|i| format!("line {i}")).collect();
        let refs: Vec<&str> = body.iter().map(String::as_str).collect();
        let found = last_bad_run(&[run("0.9.1", true, &refs, false), run("0.9.1", true, &["now"], false)].join("\n"), true, None).unwrap();
        assert!(found.contains("line 999") && !found.contains("line 100\n"), "its end, not its start");
        assert!(found.lines().count() <= BAD_RUN_TAIL_LINES + 3);
    }
}
