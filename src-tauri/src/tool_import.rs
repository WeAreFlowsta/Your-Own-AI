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
use crate::tool_stores::{self as stores, Found};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// The work's name in the machine's list of held work.
const JOB: &str = "bringing in conversations from other programs";
/// How often realtime sync looks.
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// A session is taken once its program has not written to it for this long.
const QUIET_MS: i64 = 120_000;

static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// The program a pass is at work on now.
static RUNNING: Mutex<Option<String>> = Mutex::new(None);

fn set_running(tool: Option<&str>) {
    if let Ok(mut g) = RUNNING.lock() {
        *g = tool.map(String::from);
    }
}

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
    /// Bring the program's notes for each project into that project's
    /// memory too (`tool_memory`). Off until the person switches it on.
    #[serde(default)]
    pub memory: bool,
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
    /// The notes the program keeps for its projects (`tool_memory`): none
    /// for a program that keeps no notes per project.
    pub notes: usize,
}

/// Where a program keeps its sessions, when it is on this computer.
fn root_of(app: &AppHandle, tool: &str) -> Option<PathBuf> {
    let home = app.path().home_dir().ok()?;
    let config = app.path().config_dir().ok();
    stores::root(tool, &home, config.as_deref())
}

/// The sessions a choice covers: every session whose folder is not left out.
fn covered(tool: &str, root: &Path, choice: &ToolChoice) -> Vec<Found> {
    stores::sessions(tool, root).into_iter().filter(|f| !choice.folders_off.contains(&f.key)).collect()
}

fn status_of(app: &AppHandle, profile_root: &Path, choice: ToolChoice) -> ToolStatus {
    let tool = choice.tool.clone();
    let all = root_of(app, &tool).map(|root| stores::sessions(&tool, &root)).unwrap_or_default();
    let records = sessions::load(profile_root);
    let mut folders: Vec<ToolFolder> = Vec::new();
    let (mut taken, mut messages, mut behind) = (0usize, 0u32, 0usize);
    for found in &all {
        let record = records.find(&tool, &found.id);
        let on = !choice.folders_off.contains(&found.key);
        match folders.iter_mut().find(|f| f.key == found.key) {
            Some(f) => f.sessions += 1,
            None => {
                let folder = record.and_then(|r| r.folder.clone()).or_else(|| found.folder.clone()).or_else(|| stores::starting_folder(&tool, &found.path));
                let name = folder.as_deref().map(sessions::folder_name).unwrap_or_else(|| if found.key.is_empty() { "Other sessions".to_string() } else { found.key.clone() });
                folders.push(ToolFolder { key: found.key.clone(), folder, name, sessions: 1, on });
            }
        }
        if let Some(r) = record.filter(|r| !r.conversation.is_empty()) {
            taken += 1;
            messages += r.written;
        }
        if on && found.size > record.map_or(0, |r| r.read_to) {
            behind += 1;
        }
    }
    folders.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    let running = RUNNING.lock().map(|g| g.as_deref() == Some(tool.as_str())).unwrap_or(false);
    let notes = root_of(app, &tool).map_or(0, |root| crate::tool_memory::count_notes(&tool, &root, &choice.folders_off));
    ToolStatus { tool, found: !all.is_empty(), sessions: all.len(), folders, choice, taken, messages, behind, running, notes }
}

/// Every program Your Own AI can bring sessions in from, with where each
/// stands. A program never chosen answers with mode `off`.
#[tauri::command]
pub fn tool_import_status(app: AppHandle) -> Result<Vec<ToolStatus>, String> {
    let profile_root = crate::profile::root(&app)?;
    let choices = load_choices(&profile_root);
    Ok(stores::TOOLS
        .iter()
        .map(|tool| {
            let choice = choices.tools.iter().find(|c| c.tool == *tool).cloned().unwrap_or_else(|| ToolChoice { tool: tool.to_string(), mode: "off".into(), ..Default::default() });
            status_of(&app, &profile_root, choice)
        })
        .collect())
}

/// Keep the person's choice for one program and act on it now.
#[tauri::command]
pub fn tool_import_set(app: AppHandle, choice: ToolChoice) -> Result<Vec<ToolStatus>, String> {
    if !stores::TOOLS.contains(&choice.tool.as_str()) {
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

/// The project folders the other programs have worked in, for the list of
/// projects: only from a program the person brings sessions in from (or
/// has), only folders that are on this computer now, each once, by name.
/// Nothing is written into a folder to list it.
#[tauri::command]
pub fn tool_projects(app: AppHandle) -> Vec<String> {
    let Ok(profile_root) = crate::profile::root(&app) else { return Vec::new() };
    let statuses: Vec<ToolStatus> = load_choices(&profile_root).tools.into_iter().filter(|c| stores::TOOLS.contains(&c.tool.as_str())).map(|c| status_of(&app, &profile_root, c)).collect();
    listed_projects(&statuses, &|folder| Path::new(folder).is_dir())
}

/// The folders to list from where the programs stand. `here` says whether
/// a folder is on this computer.
fn listed_projects(statuses: &[ToolStatus], here: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for status in statuses.iter().filter(|s| s.choice.mode != "off" || s.taken > 0) {
        for folder in status.folders.iter().filter(|f| f.on).filter_map(|f| f.folder.as_deref()) {
            if !out.iter().any(|o| o == folder) && here(folder) {
                out.push(folder.to_string());
            }
        }
    }
    out.sort_by_key(|f| sessions::folder_name(f).to_lowercase());
    out
}

/// One pass over a program's sessions. `wait_for_quiet`: leave a session
/// its program is still writing to for a later pass (realtime); without
/// it everything there is gets taken (once). Answers whether every covered
/// session is level.
async fn pass(app: &AppHandle, choice: &ToolChoice, wait_for_quiet: bool) -> bool {
    let tool = choice.tool.as_str();
    let Some(root) = root_of(app, tool) else { return true };
    let Ok(profile_root) = crate::profile::root(app) else { return false };
    let all = covered(tool, &root, choice);
    let total = all.len();
    let mut level = true;
    for (done, found) in all.into_iter().enumerate() {
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let records = sessions::load(&profile_root);
        let record = records.find(tool, &found.id);
        let read_to = record.map_or(0, |r| r.read_to);
        let unfinished = record.is_some_and(|r| r.in_hand.is_some());
        let quiet = if wait_for_quiet { QUIET_MS } else { 0 };
        if !unfinished && !sessions::due(found.size, read_to, found.modified_ms, now_ms, quiet) {
            if found.size > read_to {
                level = false;
            }
            continue;
        }
        // Small writes to the person's own records: held only when the
        // computer is short of memory.
        if !crate::machine::may_run(crate::machine::Work::Light, JOB) {
            return false;
        }
        match sessions::take(app, tool, &found.id, &found.path, &choice.ai_id, &choice.ai_name, choice.only_person).await {
            Ok(taken) => {
                if taken.added > 0 {
                    log::info!("[tool import] {tool}: {} message(s) added to a session's conversation ({} in it now)", taken.added, taken.written);
                }
                let _ = app.emit("tool-import-progress", serde_json::json!({ "tool": tool, "done": done + 1, "total": total }));
            }
            Err(e) => {
                level = false;
                log::warn!("[tool import] {tool}: a session was not taken: {e}");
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
                for choice in choices.tools.iter().filter(|c| stores::TOOLS.contains(&c.tool.as_str()) && c.mode != "off") {
                    set_running(Some(&choice.tool));
                    let once = choice.mode == "once";
                    let level = pass(&app, choice, !once).await;
                    // The program's notes for each project, when asked for.
                    if choice.memory {
                        if let Some(root) = root_of(&app, &choice.tool) {
                            crate::tool_memory::pass(&app, choice, &root).await;
                        }
                    }
                    set_running(None);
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
                    let _ = app.emit("tool-import-progress", serde_json::json!({ "tool": choice.tool, "finished": level }));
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
        let choice = ToolChoice { tool: stores::CLAUDE_CODE.into(), mode: "realtime".into(), ai_id: "an-ai".into(), ai_name: "Reeves".into(), only_person: true, folders_off: vec!["-work-client".into()], memory: true };
        save_choices(&dir, &Choices { tools: vec![choice.clone()] }).unwrap();
        assert_eq!(load_choices(&dir).tools, vec![choice]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_project_list_takes_folders_here_from_programs_in_use_each_once() {
        let folder = |key: &str, folder: Option<&str>, on: bool| ToolFolder { key: key.into(), folder: folder.map(String::from), name: key.into(), sessions: 1, on };
        let status = |tool: &str, mode: &str, taken: usize, folders: Vec<ToolFolder>| ToolStatus {
            tool: tool.into(),
            found: true,
            sessions: folders.len(),
            folders,
            choice: ToolChoice { tool: tool.into(), mode: mode.into(), ..Default::default() },
            taken,
            messages: 0,
            behind: 0,
            running: false,
            notes: 0,
        };
        let statuses = vec![
            status(stores::CLAUDE_CODE, "realtime", 0, vec![folder("a", Some("/work/Zebra"), true), folder("b", Some("/work/bakery"), true), folder("c", Some("/work/left-out"), false), folder("d", None, true), folder("e", Some("/work/gone"), true)]),
            // Brought in once before: still listed.
            status(stores::CODEX, "off", 3, vec![folder("", Some("/work/bakery"), true), folder("", Some("/work/codex-only"), true)]),
            // Never brought in: its folders are not read into the list.
            status(stores::CURSOR, "off", 0, vec![folder("", Some("/work/never"), true)]),
        ];
        let here = |f: &str| f != "/work/gone";
        assert_eq!(listed_projects(&statuses, &here), vec!["/work/bakery", "/work/codex-only", "/work/Zebra"]);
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
        let ids = |choice: &ToolChoice| covered(stores::CLAUDE_CODE, &root, choice).into_iter().map(|f| f.id).collect::<Vec<_>>();
        assert_eq!(ids(&ToolChoice::default()), vec!["a", "b", "c"]);
        assert_eq!(ids(&ToolChoice { folders_off: vec!["-work-client".into()], ..Default::default() }), vec!["a", "c"]);
        let keys: Vec<String> = covered(stores::CLAUDE_CODE, &root, &ToolChoice::default()).into_iter().map(|f| f.key).collect();
        assert_eq!(keys, vec!["-work-bakery", "-work-client", ""]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
