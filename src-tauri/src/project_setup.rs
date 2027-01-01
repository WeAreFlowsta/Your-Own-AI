//! What a person chose for one project (its Project settings), in two
//! parts that are kept apart on purpose:
//!
//! - What follows the person to their other devices: one sealed record per
//!   choice in their own private network, kept the way a memory row is, in
//!   a scope of its own (`projects`). Nothing that gives an AI its memory
//!   reads that scope. One record per choice, so two devices that change
//!   two different things at once both keep their change.
//! - What belongs to this computer alone: how much the AI may do without
//!   asking. A wider permission never arrives from another device. Kept in
//!   one file sealed under the same key, by folder.

use crate::memory_rows::MemoryRow;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// Where every project's choices are kept, all projects together: one read
/// brings them all, and a device lists projects it has no folder for.
pub(crate) const SCOPE: &str = "projects";

/// The choices that follow the person.
const CHOICES: &[&str] = &["name", "check", "ask", "copy", crate::project_seen::CHOICE];
const LEVELS: &[&str] = &["ask", "auto", "all"];

/// Every project's choices: project id, then choice, then its value.
type Choices = BTreeMap<String, BTreeMap<String, Value>>;

fn row_id(project: &str, choice: &str) -> String {
    format!("{project}#{choice}")
}

/// The choices in a scope's rows, the newest of each.
pub(crate) fn choices_of(rows: &[MemoryRow]) -> Choices {
    let mut out = Choices::new();
    for row in crate::memory_rows::reduce(rows.to_vec()) {
        let Some((project, choice)) = row.id.rsplit_once('#') else { continue };
        if project.is_empty() || !CHOICES.contains(&choice) {
            continue;
        }
        if let Some(value) = row.structured.filter(|v| !v.is_null()) {
            out.entry(project.to_string()).or_default().insert(choice.to_string(), value);
        }
    }
    out
}

/// The record of one choice. No value means "back to how it was before
/// anything was chosen".
pub(crate) fn row_of(project: &str, choice: &str, value: Option<Value>, now: i64) -> MemoryRow {
    MemoryRow {
        id: row_id(project, choice),
        scope: SCOPE.to_string(),
        kind: "note".to_string(),
        text: String::new(),
        deleted: value.is_none(),
        structured: value,
        as_of: now,
        valid_to: None,
        saved_by: "person".to_string(),
        provenance: "authored".to_string(),
        pinned: false,
        topics: Vec::new(),
        replaces: Vec::new(),
        updated_at: now,
        action_hash: None,
    }
}

// ───────────── this computer's own part ─────────────

/// What this computer alone keeps for one folder.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub(crate) struct Here {
    /// `ask` | `auto` | `all`; none: the level for new projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// What the person last saw of the project's instructions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<crate::project_seen::Seen>,
    /// What the project brings along that the person was asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brings: Option<crate::project_brings::Answered>,
    /// May the check found in the folder run? None: not asked yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<bool>,
    /// Kept as read: a newer version's choices survive this one.
    #[serde(flatten)]
    pub more: BTreeMap<String, Value>,
}

impl Here {
    fn empty(&self) -> bool {
        *self == Here::default()
    }
}

type HereAll = BTreeMap<String, Here>;

const HERE_FILE: &str = "projects-here.enc";

#[derive(Serialize, Deserialize)]
struct Sealed {
    version: u32,
    nonce: String,
    cipher: String,
}

/// A folder as it is kept: the same one with and without a closing slash.
fn folder_key(folder: &str) -> String {
    let t = folder.trim_end_matches(['/', '\\']);
    if t.is_empty() || t.ends_with(':') { folder.to_string() } else { t.to_string() }
}

/// What the file holds. A missing file is nothing chosen; one that cannot
/// be opened is an error, so a save never replaces what it could not read.
fn read_here(path: &Path, key: &[u8; 32]) -> Result<HereAll, String> {
    let raw = match std::fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HereAll::new()),
        Err(e) => return Err(format!("this computer's project choices could not be read: {e}")),
    };
    let bad = || "this computer's project choices could not be opened".to_string();
    let file: Sealed = serde_json::from_slice(&raw).map_err(|_| bad())?;
    let (nonce, cipher) = (hex::decode(&file.nonce).map_err(|_| bad())?, hex::decode(&file.cipher).map_err(|_| bad())?);
    let plain = crate::transcript_crypto::decrypt(key, &nonce, &cipher).map_err(|_| bad())?;
    serde_json::from_slice(&plain).map_err(|_| bad())
}

/// One change at a time: read, change, write, whole or not at all.
fn change_here(path: &Path, key: &[u8; 32], change: impl FnOnce(&mut HereAll)) -> Result<(), String> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let before = read_here(path, key)?;
    let mut all = before.clone();
    change(&mut all);
    all.retain(|_, h| !h.empty());
    if all == before {
        return Ok(());
    }
    let plain = serde_json::to_vec(&all).map_err(|e| e.to_string())?;
    let (nonce, cipher) = crate::transcript_crypto::encrypt(key, &plain)?;
    let file = Sealed { version: 1, nonce: hex::encode(nonce), cipher: hex::encode(cipher) };
    let bytes = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
    flowsta_hc_lines::files::write_atomic_private(path, &bytes).map_err(|e| format!("this computer's project choices could not be saved: {e}"))
}

/// The choices an earlier version kept in the page's storage, for the
/// folders that have none here yet.
fn carry(all: &mut HereAll, levels: BTreeMap<String, String>) {
    for (folder, level) in levels {
        if !LEVELS.contains(&level.as_str()) {
            continue;
        }
        let here = all.entry(folder_key(&folder)).or_default();
        if here.level.is_none() {
            here.level = Some(level);
        }
    }
}

/// The file, and the key straight from the recovery file: a project opens
/// with its level while the records are still starting.
fn here_at(app: &tauri::AppHandle) -> Result<(std::path::PathBuf, [u8; 32]), String> {
    Ok((crate::profile::root(app)?.join(HERE_FILE), crate::conversation_cache::data_key(app)?))
}

/// What was last seen of a folder's instructions on this computer.
pub(crate) fn seen(app: &tauri::AppHandle, folder: &str) -> Result<crate::project_seen::Seen, String> {
    let (path, key) = here_at(app)?;
    Ok(read_here(&path, &key)?.remove(&folder_key(folder)).and_then(|h| h.instructions).unwrap_or_default())
}

pub(crate) fn answered(app: &tauri::AppHandle, folder: &str) -> Result<Option<crate::project_brings::Answered>, String> {
    let (path, key) = here_at(app)?;
    Ok(read_here(&path, &key)?.remove(&folder_key(folder)).and_then(|h| h.brings))
}

pub(crate) fn set_answered(app: &tauri::AppHandle, folder: &str, answer: crate::project_brings::Answered) -> Result<(), String> {
    let (path, key) = here_at(app)?;
    change_here(&path, &key, |all| all.entry(folder_key(folder)).or_default().brings = Some(answer))
}

fn check_said(app: &tauri::AppHandle, folder: &str) -> Result<Option<bool>, String> {
    let (path, key) = here_at(app)?;
    Ok(read_here(&path, &key)?.remove(&folder_key(folder)).and_then(|h| h.check))
}

fn set_check_said(app: &tauri::AppHandle, folder: &str, yes: bool) -> Result<(), String> {
    let (path, key) = here_at(app)?;
    change_here(&path, &key, |all| all.entry(folder_key(folder)).or_default().check = Some(yes))
}

/// The check found in the folder that the person is still to be asked about.
pub(crate) async fn check_to_ask(app: &tauri::AppHandle, folder: &str) -> Result<Option<String>, String> {
    let (app, folder) = (app.clone(), folder.to_string());
    tokio::task::spawn_blocking(move || {
        let at = Path::new(&folder);
        let Some(found) = crate::checks::found_in(at) else { return Ok(None) };
        let id = crate::project_identity::identity_without_writing(at);
        Ok(crate::checks::to_ask(chosen(&app, &id, "check"), check_said(&app, &folder)?, Some(found)))
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(crate) fn change_seen(app: &tauri::AppHandle, folder: &str, change: impl FnOnce(&mut crate::project_seen::Seen)) -> Result<(), String> {
    let (path, key) = here_at(app)?;
    change_here(&path, &key, |all| {
        let here = all.entry(folder_key(folder)).or_default();
        let mut seen = here.instructions.take().unwrap_or_default();
        change(&mut seen);
        here.instructions = (seen != crate::project_seen::Seen::default()).then_some(seen);
    })
}

// ───────────── commands ─────────────

#[derive(Serialize)]
pub struct ProjectSetup {
    /// The project's id, the same on every device.
    id: String,
    name: String,
    /// The folder is in a git project.
    git: bool,
    /// What follows the person, by choice.
    choices: BTreeMap<String, Value>,
    /// This computer's level for it, when it has its own.
    level: Option<String>,
    /// The check the app finds in the folder by itself.
    check_found: Option<String>,
    /// The person agreed, on this computer, that it runs.
    check_agreed: bool,
    /// Why no copy of it can be made to work on, when that is so.
    copy_why_not: Option<&'static str>,
}

/// Everything chosen for the project in `folder`. `fresh` also asks the
/// records for what another device saved; without it the answer is what
/// this device last read, at once.
#[tauri::command]
pub async fn project_setup(app: tauri::AppHandle, folder: String, fresh: bool) -> Result<ProjectSetup, String> {
    let at = folder.clone();
    let (id, copy_why_not) = tokio::task::spawn_blocking(move || {
        let at = Path::new(&at);
        (crate::project_identity::project_identity(at), crate::project_copy::why_not(at))
    })
    .await
    .map_err(|e| e.to_string())?;
    let (path, key) = here_at(&app)?;
    let here = read_here(&path, &key)?.remove(&folder_key(&folder)).unwrap_or_default();
    let rows = if fresh { crate::memory_rows::read_scope(&app, SCOPE).await? } else { crate::memory_rows::read_cache(&app, &key, SCOPE) };
    Ok(ProjectSetup {
        name: Path::new(&folder).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| folder.clone()),
        // Before its first commit too, when git has no id for it yet.
        git: crate::project_instructions::in_git(Path::new(&folder)),
        choices: choices_of(&rows).remove(&id).unwrap_or_default(),
        level: here.level,
        check_agreed: here.check == Some(true),
        check_found: crate::checks::found_in(Path::new(&folder)),
        copy_why_not,
        id,
    })
}

/// Save one choice for a project; no value takes it back. False: it is
/// saved, but the open session could not be told. `folder`: where the
/// person chose it on this computer.
#[tauri::command]
pub async fn set_project_choice(app: tauri::AppHandle, project: String, choice: String, value: Option<Value>, folder: Option<String>) -> Result<bool, String> {
    if project.is_empty() || !CHOICES.contains(&choice.as_str()) {
        return Err(format!("there is no project setting called {choice}"));
    }
    let takes_found = choice == "check" && value.as_ref().is_some_and(crate::checks::takes_found);
    crate::memory_rows::save_and_cache(&app, row_of(&project, &choice, value, crate::memory_rows::now_ms())).await?;
    if choice == "check" {
        // They turned on the one that is filled in: that is their yes.
        if let Some(folder) = folder.filter(|f| takes_found && crate::checks::found_in(Path::new(f)).is_some()) {
            set_check_said(&app, &folder, true)?;
        }
        check_to_open_session(&app, &project).await;
    }
    if choice == "ask" {
        use tauri::Manager;
        let state = app.state::<crate::agent_bridge::AgentBridgeState>();
        let open = state.open_folder().await;
        if let Some(folder) = open.filter(|f| crate::project_identity::identity_without_writing(Path::new(f)) == project) {
            if let Err(e) = hand_over_asks(&app, &state.helper_binary().await, &folder, state.copy_folder().await.as_deref()).await {
                log::warn!("[projects] the open session was not told what to always ask about: {e}");
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// The open session goes by it from its next turn, when it is this project's.
async fn check_to_open_session(app: &tauri::AppHandle, project: &str) {
    use tauri::Manager;
    let state = app.state::<crate::agent_bridge::AgentBridgeState>();
    let Some(folder) = state.open_folder().await.filter(|f| crate::project_identity::identity_without_writing(Path::new(f)) == project) else { return };
    // In a copy of the project the check runs in the copy.
    let work = state.copy_folder().await.unwrap_or_else(|| folder.clone());
    hand_over_check(app, &folder, &work).await;
}

/// The person's answer about the check found in the folder.
#[tauri::command]
pub async fn answer_found_check(app: tauri::AppHandle, folder: String, on: bool) -> Result<(), String> {
    set_check_said(&app, &folder, on)?;
    log::info!("[checks] the check found in this project {}", if on { "may run" } else { "stays off" });
    check_to_open_session(&app, &crate::project_identity::identity_without_writing(Path::new(&folder))).await;
    Ok(())
}

/// One choice as this device last read it.
pub(crate) fn chosen(app: &tauri::AppHandle, project: &str, choice: &str) -> Option<Value> {
    // Before the key can be read nothing was chosen that could be known.
    let key = crate::conversation_cache::data_key(app).ok()?;
    choices_of(&crate::memory_rows::read_cache(app, &key, SCOPE)).remove(project)?.remove(choice)
}

/// What the person always wants to be asked about in this project. What
/// cannot be read is an error and never "nothing chosen".
async fn asks_of(app: &tauri::AppHandle, id: &str) -> Result<Option<Value>, String> {
    let key = crate::conversation_cache::data_key(app)?;
    let rows = match crate::memory_rows::try_cache(app, &key, SCOPE) {
        Ok(Some(rows)) => rows,
        // Not read on this device yet, or not readable: the records
        // themselves are asked, which a project does not wait for long.
        none => match (tokio::time::timeout(std::time::Duration::from_secs(5), crate::memory_rows::read_scope(app, SCOPE)).await, none) {
            (Ok(Ok(rows)), _) => rows,
            // A new device, or a new person: `keep_asks_current` looks again.
            (_, Ok(_)) => Vec::new(),
            (_, Err(e)) => return Err(e),
        },
    };
    Ok(choices_of(&rows).remove(id).and_then(|mut c| c.remove("ask")))
}

/// Tell the helper what to always ask about in this folder, and in the
/// copy of it the session works in.
pub(crate) async fn hand_over_asks(app: &tauri::AppHandle, binary: &str, folder: &str, copy: Option<&str>) -> Result<Option<crate::project_brings::Brings>, String> {
    let id = crate::project_identity::identity_without_writing(Path::new(folder));
    crate::project_asks::hand_over(app, binary, folder, copy, asks_of(app, &id).await?).await
}

/// Another device may have changed the list since this one last read it: a
/// project that opened goes by the newest as soon as the records answer.
pub(crate) fn keep_asks_current(app: &tauri::AppHandle, folder: &str) {
    use tauri::Manager;
    let (app, folder) = (app.clone(), folder.to_string());
    tauri::async_runtime::spawn(async move {
        let id = crate::project_identity::identity_without_writing(Path::new(&folder));
        let of = |rows: &[MemoryRow]| choices_of(rows).remove(&id).and_then(|mut c| c.remove("ask"));
        let had = crate::conversation_cache::data_key(&app).ok().and_then(|key| of(&crate::memory_rows::read_cache(&app, &key, SCOPE)));
        for wait in [0, 10, 30, 60] {
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            let Ok(rows) = crate::memory_rows::read_scope(&app, SCOPE).await else { continue };
            let state = app.state::<crate::agent_bridge::AgentBridgeState>();
            if of(&rows) == had || state.open_folder().await.as_deref() != Some(folder.as_str()) {
                return;
            }
            match hand_over_asks(&app, &state.helper_binary().await, &folder, state.copy_folder().await.as_deref()).await {
                Ok(_) => log::info!("[projects] what to always ask about was changed on another device; the open session has it"),
                Err(e) => log::warn!("[projects] the open session was not told what another device changed: {e}"),
            }
            return;
        }
    });
}

/// Tell the helper's check what this project's is. `work`: where the
/// session works, the project's folder or a copy of it.
pub(crate) async fn hand_over_check(app: &tauri::AppHandle, folder: &str, work: &str) {
    let (app, folder, work) = (app.clone(), folder.to_string(), work.to_string());
    let done = tokio::task::spawn_blocking(move || {
        let id = crate::project_identity::identity_without_writing(Path::new(&folder));
        // An answer that cannot be read is none.
        let agreed = check_said(&app, &folder).unwrap_or_else(|e| {
            log::warn!("[checks] {e}");
            None
        });
        crate::checks::hand_over(&app, &work, chosen(&app, &id, "check"), agreed == Some(true))
    })
    .await;
    if let Ok(Err(e)) = done {
        log::warn!("[checks] {e}");
    }
}

/// Keep the project's name for the person's other devices, once: a device
/// that has no folder for it still shows which project it is.
pub(crate) async fn note_name(app: tauri::AppHandle, folder: String) {
    let (a, f) = (app.clone(), folder.clone());
    let new = tokio::task::spawn_blocking(move || {
        let id = crate::project_identity::identity_without_writing(Path::new(&f));
        // A folder known only by its path is this computer's alone.
        (!id.starts_with("path:") && crate::conversation_cache::data_key(&a).is_ok() && chosen(&a, &id, "name").is_none()).then_some(id)
    })
    .await;
    let (Ok(Some(id)), Some(name)) = (new, Path::new(&folder).file_name().map(|n| n.to_string_lossy().into_owned())) else { return };
    let row = row_of(&id, "name", Some(serde_json::json!(name)), crate::memory_rows::now_ms());
    if let Err(e) = crate::memory_rows::save_and_cache(&app, row).await {
        log::info!("[projects] the project's name is not kept yet: {e}");
    }
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Elsewhere {
    id: String,
    name: String,
}

/// The named projects this computer has no folder for.
fn elsewhere(choices: &Choices, here: &std::collections::HashSet<String>) -> Vec<Elsewhere> {
    let mut out: Vec<Elsewhere> = choices
        .iter()
        .filter(|(id, _)| !here.contains(*id))
        .filter_map(|(id, c)| Some(Elsewhere { id: id.clone(), name: c.get("name")?.as_str().filter(|n| !n.trim().is_empty())?.to_string() }))
        .collect();
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

/// The person's projects that are on another of their devices.
/// `known_folders`: those opened on this computer lately.
#[tauri::command]
pub async fn projects_elsewhere(app: tauri::AppHandle, known_folders: Vec<String>) -> Result<Vec<Elsewhere>, String> {
    let rows = match crate::memory_rows::read_scope(&app, SCOPE).await {
        Ok(rows) => rows,
        Err(_) => crate::memory_rows::read_cache(&app, &crate::conversation_cache::data_key(&app)?, SCOPE),
    };
    let choices = choices_of(&rows);
    if choices.is_empty() {
        return Ok(Vec::new());
    }
    tokio::task::spawn_blocking(move || {
        let mut folders = known_folders;
        folders.extend(crate::commands_holochain::project_memory_folders(&app));
        folders.sort();
        folders.dedup();
        let here = folders.iter().map(Path::new).filter(|f| f.is_dir()).map(crate::project_identity::identity_without_writing).collect();
        elsewhere(&choices, &here)
    })
    .await
    .map_err(|e| e.to_string())
}

/// How much the AI may do without asking in this folder, if that was
/// chosen for it on this computer.
#[tauri::command]
pub fn project_level(app: tauri::AppHandle, folder: String) -> Result<Option<String>, String> {
    let (path, key) = here_at(&app)?;
    Ok(read_here(&path, &key)?.remove(&folder_key(&folder)).and_then(|h| h.level))
}

#[tauri::command]
pub fn set_project_level(app: tauri::AppHandle, folder: String, level: String) -> Result<(), String> {
    if !LEVELS.contains(&level.as_str()) {
        return Err(format!("there is no permission level called {level}"));
    }
    let (path, key) = here_at(&app)?;
    change_here(&path, &key, |all| all.entry(folder_key(&folder)).or_default().level = Some(level))
}

/// Take over the levels an earlier version kept in the page's storage.
#[tauri::command]
pub fn carry_project_levels(app: tauri::AppHandle, levels: BTreeMap<String, String>) -> Result<(), String> {
    let (path, key) = here_at(&app)?;
    let n = levels.len();
    change_here(&path, &key, |all| carry(all, levels))?;
    log::info!("[projects] the permission levels of {n} folder(s) moved into the sealed file");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("yoai-setup-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const ID: &str = "git:0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn each_choice_is_its_own_record_so_two_devices_both_keep_their_change() {
        let here = row_of(ID, "check", Some(json!({"command": "npm test"})), 10);
        let there = row_of(ID, "ask", Some(json!({"push": true})), 11);
        let got = choices_of(&[here, there]);
        assert_eq!(got[ID]["check"]["command"], "npm test");
        assert_eq!(got[ID]["ask"]["push"], true);
    }

    #[test]
    fn the_newest_wins_and_taking_back_is_a_record_too() {
        let first = row_of(ID, "check", Some(json!({"command": "npm test"})), 10);
        let second = row_of(ID, "check", Some(json!({"command": "npm run check"})), 20);
        assert_eq!(choices_of(&[second.clone(), first.clone()])[ID]["check"]["command"], "npm run check");
        assert!(choices_of(&[first, second, row_of(ID, "check", None, 30)]).is_empty());
    }

    #[test]
    fn rows_that_are_not_a_known_choice_are_passed_over() {
        let mut odd = row_of(ID, "check", Some(json!(1)), 1);
        odd.id = "no mark in it".into();
        assert!(choices_of(&[odd, row_of(ID, "later", Some(json!(1)), 1), row_of("", "check", Some(json!(1)), 1)]).is_empty());
    }

    #[test]
    fn a_project_with_no_folder_here_is_named_and_one_that_is_here_is_not() {
        let other = "id:00112233445566778899aabbccddeeff";
        let all = choices_of(&[
            row_of(ID, "name", Some(json!("recipe-site")), 1),
            row_of(other, "name", Some(json!("family-history")), 1),
            row_of("id:ffeeddccbbaa99887766554433221100", "check", Some(json!({"command": "x"})), 1),
        ]);
        let got = elsewhere(&all, &[ID.to_string()].into());
        assert_eq!(got, [Elsewhere { id: other.into(), name: "family-history".into() }]);
        assert!(elsewhere(&all, &[ID.to_string(), other.to_string()].into()).is_empty());
    }

    #[test]
    fn a_choice_is_never_a_rule_or_an_item_of_memory() {
        let row = row_of(ID, "ask", Some(json!({"push": true})), 1);
        assert!(!crate::memory_prompt::is_live_rule(&row));
        assert_eq!(crate::memory_rows::counts_of(SCOPE, &[row.clone()]), (0, 0));
        assert!(crate::memory_rows::KINDS.contains(&row.kind.as_str()), "an older version can save and read it");
        assert_ne!(SCOPE, crate::memory_items::SCOPE);
    }

    #[test]
    fn the_level_is_sealed_on_this_computer_and_reads_back() {
        let d = dir();
        let (path, key) = (d.join(HERE_FILE), [7u8; 32]);
        assert!(read_here(&path, &key).unwrap().is_empty());
        change_here(&path, &key, |all| all.entry(folder_key("/home/me/site/")).or_default().level = Some("all".into())).unwrap();
        assert_eq!(read_here(&path, &key).unwrap()["/home/me/site"].level.as_deref(), Some("all"));
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("site") && !raw.contains("all\""), "nothing readable: {raw}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_never_written_over() {
        let d = dir();
        let path = d.join(HERE_FILE);
        change_here(&path, &[7u8; 32], |all| all.entry("/a".into()).or_default().level = Some("auto".into())).unwrap();
        let was = std::fs::read(&path).unwrap();
        assert!(change_here(&path, &[8u8; 32], |all| all.entry("/b".into()).or_default().level = Some("all".into())).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), was);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn carried_levels_fill_what_is_missing_and_never_replace_a_newer_choice() {
        let mut all = HereAll::new();
        all.insert("/a".into(), Here { level: Some("ask".into()), ..Default::default() });
        carry(&mut all, [("/a", "all"), ("/b/", "auto"), ("/c", "nonsense")].map(|(f, l)| (f.to_string(), l.to_string())).into());
        assert_eq!(all["/a"].level.as_deref(), Some("ask"));
        assert_eq!(all["/b"].level.as_deref(), Some("auto"));
        assert!(!all.contains_key("/c"));
    }

    #[test]
    fn what_a_newer_version_keeps_here_survives() {
        let d = dir();
        let (path, key) = (d.join(HERE_FILE), [7u8; 32]);
        change_here(&path, &key, |all| {
            all.entry("/a".into()).or_default().more.insert("model".into(), json!("x"));
        })
        .unwrap();
        change_here(&path, &key, |all| all.entry("/a".into()).or_default().level = Some("auto".into())).unwrap();
        assert_eq!(read_here(&path, &key).unwrap()["/a"].more["model"], "x");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_is_one_folder_with_or_without_its_slash() {
        assert_eq!(folder_key("/a/b/"), "/a/b");
        assert_eq!(folder_key("C:\\work\\"), "C:\\work");
        assert_eq!(folder_key("C:\\"), "C:\\");
        assert_eq!(folder_key("/"), "/");
    }
}
