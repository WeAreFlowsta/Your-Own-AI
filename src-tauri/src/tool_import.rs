//! Which programs' sessions are brought in, and the standing work that
//! brings them.
//!
//! For each program found on this computer the person chooses: nothing,
//! "Import once", or "Realtime sync". Both run the same pass over the
//! program's sessions (`tool_sessions`): once takes everything there is and
//! stops; realtime runs the pass again every minute and takes what a
//! session added once the program has paused writing to it. Either way the
//! conversations go into the one AI the person picked, and a pass that was
//! cut short (the app closed) goes on from each session's record at the
//! next start.
//!
//! Off until the person switches it on: this reads another program's
//! conversations.

use crate::tool_sessions as sessions;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub(crate) const CLAUDE_CODE: &str = "claude-code";
/// The work's name in the machine's list of held work.
const JOB: &str = "bringing in conversations from other programs";
/// How often realtime sync looks.
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// A session is taken once its program has not written to it for this long.
const QUIET_MS: i64 = 120_000;

static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
static RUNNING: AtomicBool = AtomicBool::new(false);

/// What the person chose for one program.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolChoice {
    pub tool: String,
    /// `off` | `once` | `realtime`.
    #[serde(default)]
    pub mode: String,
    /// The AI whose conversations the sessions go into.
    #[serde(default)]
    pub ai_id: String,
    #[serde(default)]
    pub ai_name: String,
    /// Keep only what the person said.
    #[serde(default)]
    pub only_person: bool,
    /// The program's project folders left out, by their folder's name in
    /// the program's store.
    #[serde(default)]
    pub folders_off: Vec<String>,
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
struct Choices {
    #[serde(default)]
    tools: Vec<ToolChoice>,
}

fn choices_path(profile_root: &Path) -> PathBuf {
    profile_root.join("imports").join("tools.json")
}

fn load_choices(profile_root: &Path) -> Choices {
    std::fs::read_to_string(choices_path(profile_root)).ok().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

fn save_choices(profile_root: &Path, choices: &Choices) -> Result<(), String> {
    let path = choices_path(profile_root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let beside = path.with_extension("json.new");
    std::fs::write(&beside, serde_json::to_vec_pretty(choices).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&beside, &path).map_err(|e| e.to_string())
}

/// One of a program's project folders, for the list the person picks from.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolFolder {
    /// The folder's name in the program's store: what a choice names.
    pub key: String,
    /// The folder on this computer its sessions were started in.
    pub folder: Option<String>,
    /// What to show: the starting folder's last part.
    pub name: String,
    pub sessions: usize,
    pub on: bool,
}

/// Where one program stands.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub tool: String,
    /// Its sessions are on this computer.
    pub found: bool,
    pub sessions: usize,
    pub folders: Vec<ToolFolder>,
    pub choice: ToolChoice,
    /// Sessions brought in so far, and their messages.
    pub taken: usize,
    pub messages: u32,
    /// Sessions that have something still to bring in.
    pub behind: usize,
    /// A pass is at work now.
    pub running: bool,
}

/// Where Claude Code keeps its sessions.
fn claude_code_root(app: &AppHandle) -> Option<PathBuf> {
    let root = app.path().home_dir().ok()?.join(".claude").join("projects");
    root.is_dir().then_some(root)
}

/// The program's folder a session's file is in ("" for one at the top).
fn folder_key(root: &Path, file: &Path) -> String {
    file.parent().filter(|p| *p != root).and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// The sessions a choice covers: every session whose folder is not left out.
fn covered(root: &Path, choice: &ToolChoice) -> Vec<(String, PathBuf)> {
    sessions::claude_code_sessions(root).into_iter().filter(|(_, file)| !choice.folders_off.contains(&folder_key(root, file))).collect()
}

fn status_of(app: &AppHandle, profile_root: &Path, choice: ToolChoice) -> ToolStatus {
    let Some(root) = claude_code_root(app) else {
        return ToolStatus { tool: choice.tool.clone(), found: false, sessions: 0, folders: Vec::new(), choice, taken: 0, messages: 0, behind: 0, running: false };
    };
    let all = sessions::claude_code_sessions(&root);
    let records = sessions::load(profile_root);
    let mut folders: Vec<ToolFolder> = Vec::new();
    let (mut taken, mut messages, mut behind) = (0usize, 0u32, 0usize);
    for (id, file) in &all {
        let key = folder_key(&root, file);
        let record = records.find(CLAUDE_CODE, id);
        let on = !choice.folders_off.contains(&key);
        match folders.iter_mut().find(|f| f.key == key) {
            Some(f) => f.sessions += 1,
            None => {
                let folder = record.and_then(|r| r.folder.clone()).or_else(|| sessions::starting_folder(file));
                let name = folder.as_deref().map(sessions::folder_name).unwrap_or_else(|| if key.is_empty() { "Other sessions".to_string() } else { key.clone() });
                folders.push(ToolFolder { key, folder, name, sessions: 1, on });
            }
        }
        if let Some(r) = record.filter(|r| !r.conversation.is_empty()) {
            taken += 1;
            messages += r.written;
        }
        let size = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
        if on && size > record.map_or(0, |r| r.read_to) {
            behind += 1;
        }
    }
    folders.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    ToolStatus { tool: choice.tool.clone(), found: !all.is_empty(), sessions: all.len(), folders, choice, taken, messages, behind, running: RUNNING.load(Ordering::SeqCst) }
}

/// Every program Your Own AI can bring sessions in from, with where each
/// stands. A program never chosen answers with mode `off`.
#[tauri::command]
pub fn tool_import_status(app: AppHandle) -> Result<Vec<ToolStatus>, String> {
    let profile_root = crate::profile::root(&app)?;
    let choices = load_choices(&profile_root);
    let choice = choices.tools.into_iter().find(|c| c.tool == CLAUDE_CODE).unwrap_or_else(|| ToolChoice { tool: CLAUDE_CODE.into(), mode: "off".into(), ..Default::default() });
    Ok(vec![status_of(&app, &profile_root, choice)])
}

/// Keep the person's choice for one program and act on it now.
#[tauri::command]
pub fn tool_import_set(app: AppHandle, choice: ToolChoice) -> Result<Vec<ToolStatus>, String> {
    if choice.tool != CLAUDE_CODE {
        return Err("That program is not one Your Own AI brings sessions in from yet.".into());
    }
    if !matches!(choice.mode.as_str(), "off" | "once" | "realtime") {
        return Err("The choice is off, once or realtime.".into());
    }
    if choice.mode != "off" && choice.ai_id.trim().is_empty() {
        return Err("Pick the AI these conversations go to.".into());
    }
    let profile_root = crate::profile::root(&app)?;
    let mut choices = load_choices(&profile_root);
    choices.tools.retain(|c| c.tool != choice.tool);
    choices.tools.push(choice);
    save_choices(&profile_root, &choices)?;
    WAKE.notify_one();
    tool_import_status(app)
}

/// One pass over a program's sessions. `wait_for_quiet`: leave a session
/// its program is still writing to for a later pass (realtime); without
/// it everything there is gets taken (once). Answers whether every covered
/// session is level.
async fn pass(app: &AppHandle, choice: &ToolChoice, wait_for_quiet: bool) -> bool {
    let Some(root) = claude_code_root(app) else { return true };
    let Ok(profile_root) = crate::profile::root(app) else { return false };
    let all = covered(&root, choice);
    let total = all.len();
    let mut level = true;
    for (done, (id, file)) in all.into_iter().enumerate() {
        let Ok(meta) = std::fs::metadata(&file) else { continue };
        let size = meta.len();
        let modified_ms = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0);
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let records = sessions::load(&profile_root);
        let record = records.find(CLAUDE_CODE, &id);
        let read_to = record.map_or(0, |r| r.read_to);
        let unfinished = record.is_some_and(|r| r.in_hand.is_some());
        let quiet = if wait_for_quiet { QUIET_MS } else { 0 };
        if !unfinished && !sessions::due(size, read_to, modified_ms, now_ms, quiet) {
            if size > read_to {
                level = false;
            }
            continue;
        }
        // Small writes to the person's own records: held only when the
        // computer is short of memory.
        if !crate::machine::may_run(crate::machine::Work::Light, JOB) {
            return false;
        }
        match sessions::take_claude_code(app, &id, &file, &choice.ai_id, &choice.ai_name, choice.only_person).await {
            Ok(taken) => {
                if taken.added > 0 {
                    log::info!("[tool import] {CLAUDE_CODE}: {} message(s) added to a session's conversation ({} in it now)", taken.added, taken.written);
                }
                let _ = app.emit("tool-import-progress", serde_json::json!({ "tool": CLAUDE_CODE, "done": done + 1, "total": total }));
            }
            Err(e) => {
                level = false;
                log::warn!("[tool import] {CLAUDE_CODE}: a session was not taken: {e}");
                // The records are not open yet, or closed: nothing else
                // will be taken on this pass either.
                if e.contains("not ready") {
                    return false;
                }
            }
        }
    }
    level
}

/// The standing work: acts on a changed choice at once, and for realtime
/// sync looks again every minute.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The records come up first.
        tokio::time::sleep(Duration::from_secs(50)).await;
        loop {
            if let Ok(profile_root) = crate::profile::root(&app) {
                let choices = load_choices(&profile_root);
                for choice in choices.tools.iter().filter(|c| c.tool == CLAUDE_CODE && c.mode != "off") {
                    RUNNING.store(true, Ordering::SeqCst);
                    let once = choice.mode == "once";
                    let level = pass(&app, choice, !once).await;
                    RUNNING.store(false, Ordering::SeqCst);
                    crate::machine::done(JOB);
                    if once && level {
                        // Everything there was is in: the choice goes back
                        // to off, with the AI and the folders remembered.
                        let mut now = load_choices(&profile_root);
                        if let Some(c) = now.tools.iter_mut().find(|c| c.tool == choice.tool && c.mode == "once") {
                            c.mode = "off".into();
                        }
                        let _ = save_choices(&profile_root, &now);
                    }
                    let _ = app.emit("tool-import-progress", serde_json::json!({ "tool": CLAUDE_CODE, "finished": level }));
                }
            }
            let _ = tokio::time::timeout(LOOK_EVERY, WAKE.notified()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_kept_and_read_back_and_a_missing_file_is_no_choice() {
        let dir = std::env::temp_dir().join(format!("yoai-tool-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_choices(&dir), Choices::default());
        let choice = ToolChoice { tool: CLAUDE_CODE.into(), mode: "realtime".into(), ai_id: "an-ai".into(), ai_name: "Reeves".into(), only_person: true, folders_off: vec!["-work-client".into()] };
        save_choices(&dir, &Choices { tools: vec![choice.clone()] }).unwrap();
        assert_eq!(load_choices(&dir).tools, vec![choice]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_left_out_takes_its_sessions_out_and_no_others() {
        let root = std::env::temp_dir().join(format!("yoai-tool-import-covered-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("-work-bakery")).unwrap();
        std::fs::create_dir_all(root.join("-work-client")).unwrap();
        std::fs::write(root.join("-work-bakery/a.jsonl"), "").unwrap();
        std::fs::write(root.join("-work-client/b.jsonl"), "").unwrap();
        std::fs::write(root.join("c.jsonl"), "").unwrap();
        let ids = |choice: &ToolChoice| covered(&root, choice).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(&ToolChoice::default()), vec!["a", "b", "c"]);
        assert_eq!(ids(&ToolChoice { folders_off: vec!["-work-client".into()], ..Default::default() }), vec!["a", "c"]);
        assert_eq!(folder_key(&root, &root.join("c.jsonl")), "");
        assert_eq!(folder_key(&root, &root.join("-work-bakery/a.jsonl")), "-work-bakery");
        let _ = std::fs::remove_dir_all(&root);
    }
}
