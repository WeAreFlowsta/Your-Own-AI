//! Project memory brought in from another program.
//!
//! Claude Code keeps, for each project, a folder of notes it wrote for
//! itself (`~/.claude/projects/<project>/memory/*.md`): one note per file,
//! with a name and a one-line description at the top. When the person
//! switches "project memory" on for the program (off until they do), each
//! note becomes one item in that project's memory here, for every AI that
//! works in the project: the whole note when it is short enough for an
//! item, its own one-line description when it is not.
//!
//! One way, and the other program's folder is only ever read:
//! - a note edited there replaces its item's words here;
//! - a note deleted there closes its item here;
//! - an item the person corrected, forgot or undid here is left as they
//!   left it, whatever the note does afterward.
//!
//! The record (`imports/memory.json` in the profile) holds which note
//! became which item and a fingerprint of the words, never the words.
//!
//! The index file (`MEMORY.md`) is a list of the notes and is not brought
//! in. Codex keeps its memories per person, not per project, and OpenCode
//! keeps none of its own, so neither has a project memory to bring.

use crate::memory_items::{self as items, Audience, Change, Item, ItemState, ItemType, Keep, Undo, What};
use crate::tool_import::ToolChoice;
use crate::tool_stores::{self as stores, CLAUDE_CODE};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// The work's name in the machine's list of held work.
const JOB: &str = "bringing in project memory from other programs";
/// The most an item holds (the same as words kept by hand).
const ITEM_CHARS: usize = 1000;
/// A note larger than this is read for its top lines only.
const NOTE_READ_MOST: u64 = 2 * 1024 * 1024;
/// The list of notes, which is not a note.
const INDEX_FILE: &str = "MEMORY.md";

/// Who kept an item that came from a program's notes, and why.
pub(crate) fn by_of(tool: &str) -> String {
    format!("import:{tool}")
}

/// Does this program keep notes per project that can be brought in?
pub(crate) fn has_project_memory(tool: &str) -> bool {
    tool == CLAUDE_CODE
}

/// One note, read.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Note {
    pub name: String,
    pub description: String,
    pub body: String,
}

/// A note's top block (`---` to `---`) gives its name and description;
/// the rest is its body. A file with no top block is all body.
pub(crate) fn parse_note(raw: &str) -> Note {
    let raw = raw.trim_start_matches('\u{feff}');
    let mut note = Note::default();
    let rest = match raw.strip_prefix("---") {
        Some(after) => match after.find("\n---") {
            Some(end) => {
                for line in after[..end].lines() {
                    let Some((key, value)) = line.split_once(':') else { continue };
                    // Only the top level: `metadata:` holds its own keys, indented.
                    if key.starts_with(' ') || key.starts_with('\t') {
                        continue;
                    }
                    let value = value.trim().trim_matches(|c| c == '"' || c == '\'').trim();
                    match key.trim() {
                        "name" => note.name = value.to_string(),
                        "description" => note.description = value.to_string(),
                        _ => {}
                    }
                }
                &after[end + 4..]
            }
            None => raw,
        },
        None => raw,
    };
    note.body = rest.trim().to_string();
    note
}

/// The words a note becomes as an item: the whole note when it fits, its
/// description when it does not, and the note's opening when it has no
/// description. `[[other-note]]` reads as `other-note`. Empty: nothing to
/// keep.
pub(crate) fn item_text(note: &Note) -> String {
    let plain = |s: &str| s.replace("[[", "").replace("]]", "");
    let body = plain(&note.body);
    let body = body.trim();
    if !body.is_empty() && body.chars().count() <= ITEM_CHARS {
        return body.to_string();
    }
    let description = plain(&note.description);
    let description = description.trim();
    if !description.is_empty() {
        return description.chars().take(ITEM_CHARS).collect::<String>().trim().to_string();
    }
    body.chars().take(ITEM_CHARS).collect::<String>().trim().to_string()
}

/// A fingerprint of words: what the record keeps in place of them.
pub(crate) fn mark(text: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(&Sha256::digest(text.trim().as_bytes())[..12])
}

/// Which note became which item.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NoteRecord {
    pub tool: String,
    /// The program's own folder for the project.
    pub key: String,
    /// The note's file name.
    pub file: String,
    /// The item it became.
    pub item: String,
    /// The fingerprint of the note's words when they were last looked at.
    pub seen: String,
    /// The fingerprint of the item's words as this work last wrote them:
    /// an item that reads otherwise now was changed by the person.
    pub wrote: String,
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
struct Records {
    #[serde(default)]
    notes: Vec<NoteRecord>,
    /// The projects whose notes folder was given to an AI as documents
    /// (`<tool>/<key>/<ai>`): given once, so a folder the person takes
    /// out of their documents is not put back.
    #[serde(default)]
    folders: Vec<String>,
}

/// The name a program goes by, for a folder's shown name.
fn tool_name(tool: &str) -> &str {
    match tool {
        CLAUDE_CODE => "Claude Code",
        stores::CODEX => "Codex",
        stores::CURSOR => "Cursor",
        stores::OPENCODE => "OpenCode",
        other => other,
    }
}

/// What a project's notes folder is called among the person's documents.
pub(crate) fn folder_label(tool: &str, project_folder: &str) -> String {
    format!("{}: {} memory", crate::tool_sessions::folder_name(project_folder), tool_name(tool))
}

/// An AI's own id (what its documents are given by), from the key its
/// sessions are brought in under.
fn ai_id_of(app: &AppHandle, agent_key: &str) -> Option<String> {
    use tauri_plugin_store::StoreExt as _;
    let store = app.store(crate::profile::store_path(app, "ai-data.json")).ok()?;
    let list: Vec<serde_json::Value> = match store.get("custom-ais") {
        Some(serde_json::Value::Array(a)) => a,
        Some(serde_json::Value::String(raw)) => serde_json::from_str(&raw).unwrap_or_default(),
        _ => Vec::new(),
    };
    list.iter().find(|ai| !agent_key.is_empty() && ai["agentPubKey"].as_str() == Some(agent_key)).and_then(|ai| ai["id"].as_str()).map(String::from)
}

/// The whole notes, searchable behind their items: the project's notes
/// folder is kept in sync as documents of the AI the sessions go to, and
/// read for the first time now. An item holds a note's words only when
/// the note is short.
fn keep_as_documents(app: &AppHandle, key: &[u8; 32], tool: &str, project: &ProjectNotes, ai_id: &str, records: &mut Records) {
    let mark = format!("{tool}/{}/{ai_id}", project.key);
    if ai_id.is_empty() || records.folders.contains(&mark) {
        return;
    }
    let Some(path) = project.notes.to_str() else { return };
    match crate::corpus::sync::keep_folder_named(app, key, path, ai_id, &folder_label(tool, &project.folder)) {
        Ok(folder_id) => {
            records.folders.push(mark);
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                use tauri::Manager as _;
                let hc = app.state::<std::sync::Arc<crate::commands_holochain::HolochainState>>();
                let llm = app.state::<crate::llm::LLMState>();
                // Held by a busy computer or another read: the standing
                // folder check takes it at its next look.
                if let Err(e) = crate::corpus::sync::sync_folders(&app, &hc, &llm, Some(folder_id), true).await {
                    log::info!("[tool memory] the notes folder waits for the next folder check: {e}");
                }
            });
        }
        Err(e) => log::info!("[tool memory] {tool}: a notes folder was not kept as documents yet: {e}"),
    }
}

fn records_path(profile_root: &Path) -> PathBuf {
    profile_root.join("imports").join("memory.json")
}

fn load(profile_root: &Path) -> Records {
    std::fs::read_to_string(records_path(profile_root)).ok().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

fn save(profile_root: &Path, records: &Records) -> Result<(), String> {
    let path = records_path(profile_root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let beside = path.with_extension("json.new");
    std::fs::write(&beside, serde_json::to_vec_pretty(records).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&beside, &path).map_err(|e| e.to_string())
}

/// The notes in a project's memory folder, by file name, as the words each
/// becomes. The index and files that are not notes are left out.
pub(crate) fn notes_in(dir: &Path) -> Vec<(String, String, i64)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(String, String, i64)> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let file = path.file_name()?.to_string_lossy().to_string();
            if file == INDEX_FILE || file.starts_with('.') || path.extension().and_then(|x| x.to_str()) != Some("md") {
                return None;
            }
            let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file())?;
            let raw = if meta.len() > NOTE_READ_MOST {
                use std::io::Read as _;
                let mut top = vec![0u8; 64 * 1024];
                let n = std::fs::File::open(&path).ok()?.read(&mut top).ok()?;
                String::from_utf8_lossy(&top[..n]).to_string()
            } else {
                String::from_utf8_lossy(&std::fs::read(&path).ok()?).to_string()
            };
            let text = item_text(&parse_note(&raw));
            let changed = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0);
            (!text.is_empty()).then_some((file, text, changed))
        })
        .collect();
    out.sort();
    out
}

/// What one look at a project's notes asks for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Step {
    /// A note not seen before: keep its words as a new item.
    Keep { file: String, text: String, at: i64 },
    /// A note whose words changed: its item takes the new words.
    Update { file: String, item: String, text: String },
    /// A note that is gone: its item is closed.
    Close { file: String, item: String },
}

/// What to do for one project's notes, from what was recorded before.
/// `records` are that project's own. Nothing here looks at the items: the
/// person's own changes are respected when a step is carried out.
pub(crate) fn plan(records: &[NoteRecord], notes: &[(String, String, i64)]) -> Vec<Step> {
    let mut steps = Vec::new();
    for (file, text, at) in notes {
        match records.iter().find(|r| &r.file == file) {
            None => steps.push(Step::Keep { file: file.clone(), text: text.clone(), at: *at }),
            Some(r) if r.seen != mark(text) => steps.push(Step::Update { file: file.clone(), item: r.item.clone(), text: text.clone() }),
            Some(_) => {}
        }
    }
    for r in records {
        if !notes.iter().any(|(file, _, _)| file == &r.file) {
            steps.push(Step::Close { file: r.file.clone(), item: r.item.clone() });
        }
    }
    steps
}

/// May this work change an item it wrote? Only while the item stands as
/// this work left it: current, not confirmed or corrected by the person,
/// and reading as it was written.
pub(crate) fn still_ours(item: &Item, wrote: &str) -> bool {
    matches!(item.meta.state, ItemState::Current) && item.meta.confirmed.is_none() && item.meta.corrected_from.is_none() && mark(&item.row.text) == wrote
}

/// A project's memory folder in the program's store, with the folder on
/// this computer its sessions were started in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProjectNotes {
    pub key: String,
    pub notes: PathBuf,
    pub folder: String,
}

/// The projects of a program that have notes, whose folder is on this
/// computer, and that the person has not left out.
pub(crate) fn projects_with_notes(tool: &str, root: &Path, folders_off: &[String]) -> Vec<ProjectNotes> {
    if !has_project_memory(tool) {
        return Vec::new();
    }
    let mut out: Vec<ProjectNotes> = Vec::new();
    for found in stores::sessions(tool, root) {
        if found.key.is_empty() || folders_off.contains(&found.key) || out.iter().any(|p| p.key == found.key) {
            continue;
        }
        let notes = root.join(&found.key).join("memory");
        if !notes.is_dir() {
            continue;
        }
        let Some(folder) = found.folder.clone().or_else(|| stores::starting_folder(tool, &found.path)) else { continue };
        if !Path::new(&folder).is_dir() {
            continue;
        }
        out.push(ProjectNotes { key: found.key, notes, folder });
    }
    out
}

/// How many notes a program keeps for the projects that are not left out:
/// what the person is told before they switch project memory on. Files
/// are counted, not read.
pub(crate) fn count_notes(tool: &str, root: &Path, folders_off: &[String]) -> usize {
    projects_with_notes(tool, root, folders_off)
        .iter()
        .map(|p| {
            std::fs::read_dir(&p.notes).map_or(0, |entries| {
                entries
                    .flatten()
                    .filter(|e| {
                        let name = e.file_name().to_string_lossy().to_string();
                        name != INDEX_FILE && !name.starts_with('.') && name.ends_with(".md")
                    })
                    .count()
            })
        })
        .sum()
}

fn new_id() -> String {
    use rand::Rng as _;
    format!("it-{:016x}{:016x}", rand::thread_rng().gen::<u64>(), rand::thread_rng().gen::<u64>())
}

/// One look at every project's notes for a program the person switched
/// project memory on for. Answers how many items were kept, changed and
/// closed.
pub(crate) async fn pass(app: &AppHandle, choice: &ToolChoice, root: &Path) -> (usize, usize, usize) {
    let tool = choice.tool.as_str();
    let (mut kept, mut changed, mut closed) = (0usize, 0usize, 0usize);
    if !choice.memory || !has_project_memory(tool) {
        return (kept, changed, closed);
    }
    let Ok(profile_root) = crate::profile::root(app) else { return (kept, changed, closed) };
    let Ok(key) = items::data_key(app) else { return (kept, changed, closed) };
    let by = by_of(tool);
    let mut records = load(&profile_root);
    let mut new_items: Vec<String> = Vec::new();
    let mut wrote_words = false;
    for project in projects_with_notes(tool, root, &choice.folders_off) {
        if let Some(ai) = ai_id_of(app, &choice.ai_id) {
            keep_as_documents(app, &key, tool, &project, &ai, &mut records);
        }
        let notes = notes_in(&project.notes);
        let mine: Vec<NoteRecord> = records.notes.iter().filter(|r| r.tool == tool && r.key == project.key).cloned().collect();
        let steps = plan(&mine, &notes);
        if steps.is_empty() {
            continue;
        }
        let identity = crate::project_identity::identity_without_writing(Path::new(&project.folder));
        for step in steps {
            // Small writes to the person's own records: held only when the
            // computer is short of memory.
            if !crate::machine::may_run(crate::machine::Work::Light, JOB) {
                let _ = save(&profile_root, &records);
                finish(app, &key, &by, new_items);
                return (kept, changed, closed);
            }
            let have = items::items(&crate::memory_rows::read_cache(app, &key, items::SCOPE));
            let now = items::now_ms();
            match step {
                Step::Keep { file, text, at } => {
                    // What is kept is kept without its secrets.
                    let words = crate::secret_mask::hand_on(&text).text;
                    let seen = mark(&text);
                    // The same words already kept for this project (the
                    // person kept them, or another device brought them in):
                    // once is enough.
                    let same = have.iter().find(|i| i.row.text.trim() == words.trim() && i.meta.audience == Audience::Project { project: identity.clone() });
                    if let Some(had) = same {
                        records.notes.push(NoteRecord { tool: tool.into(), key: project.key.clone(), file, item: had.row.id.clone(), seen, wrote: String::new() });
                        continue;
                    }
                    let id = new_id();
                    let as_of = if at > 0 { at } else { now };
                    let place = crate::memory_block::Ptr { c: 0, s: 0, t: as_of * 1000, a: 0, b: 0 };
                    let k = Keep { id: id.clone(), text: &words, item_type: ItemType::Detail, ptr: place, as_of, by: &by, audience: Some(Audience::Project { project: identity.clone() }), kind: "import", why: &by, quote: None, subject: None, now };
                    // One entry in the list of changes for the whole look,
                    // written at its end: this one's own entry is dropped.
                    let Ok((mut row, _)) = items::keep(&[], k) else { continue };
                    if let Some(mut meta) = items::meta_of(&row) {
                        meta.source.ptr = None;
                        meta.source.doc = Some(serde_json::json!({ "tool": tool, "project": project.key, "file": file }));
                        row = items::with_meta(row, &meta);
                    }
                    let row = crate::memory_subjects::settle(app, &key, row).await;
                    match crate::memory_rows::save_and_cache(app, row).await {
                        Ok(_) => {
                            records.notes.push(NoteRecord { tool: tool.into(), key: project.key.clone(), file, item: id.clone(), seen, wrote: mark(&words) });
                            new_items.push(id);
                            kept += 1;
                            wrote_words = true;
                        }
                        Err(e) => {
                            log::warn!("[tool memory] {tool}: a note was not kept: {e}");
                            let _ = save(&profile_root, &records);
                            finish(app, &key, &by, new_items);
                            return (kept, changed, closed);
                        }
                    }
                }
                Step::Update { file, item, text } => {
                    let words = crate::secret_mask::hand_on(&text).text;
                    let Some(at) = records.notes.iter().position(|r| r.tool == tool && r.key == project.key && r.file == file) else { continue };
                    let ours = have.iter().find(|i| i.row.id == item).filter(|i| still_ours(i, &records.notes[at].wrote));
                    records.notes[at].seen = mark(&text);
                    let Some(held) = ours else { continue };
                    let mut row = held.row.clone();
                    row.text = words.trim().to_string();
                    row.updated_at = now;
                    row.action_hash = None;
                    if crate::memory_rows::save_and_cache(app, row).await.is_ok() {
                        records.notes[at].wrote = mark(&words);
                        changed += 1;
                        wrote_words = true;
                    }
                }
                Step::Close { file, item } => {
                    let Some(at) = records.notes.iter().position(|r| r.tool == tool && r.key == project.key && r.file == file) else { continue };
                    let gone = records.notes.remove(at);
                    let Some(held) = have.iter().find(|i| i.row.id == item).filter(|i| still_ours(i, &gone.wrote)) else { continue };
                    let (row, change) = items::close(held, false, &by, now);
                    if crate::memory_rows::save_and_cache(app, row).await.is_ok() {
                        let _ = items::log_change(app, &key, change);
                        closed += 1;
                    }
                }
            }
        }
        let _ = save(&profile_root, &records);
    }
    let _ = save(&profile_root, &records);
    finish(app, &key, &by, new_items);
    if wrote_words {
        // New or changed words need their vectors for search.
        crate::memory_tidying::words_changed(app);
    }
    if kept + changed + closed > 0 {
        log::info!("[tool memory] {tool}: {kept} note(s) kept as project memory, {changed} changed, {closed} closed");
    }
    crate::machine::done(JOB);
    (kept, changed, closed)
}

/// One entry in the list of changes for everything a look kept: one Undo
/// takes the whole lot back, and the list is not filled with a line a note.
fn finish(app: &AppHandle, key: &[u8; 32], by: &str, new_items: Vec<String>) {
    if new_items.is_empty() {
        return;
    }
    let now = items::now_ms();
    let change = Change { id: format!("chg-{now}-{}", new_items[0]), at: now, what: What::Kept, items: new_items, by: by.to_string(), undo: Undo::Forget, device: None };
    if let Err(e) = items::log_change(app, key, change) {
        log::warn!("[tool memory] the change was not noted: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---\nname: deploy-order\ndescription: Deploys go dev, then staging, then production on a word.\nmetadata:\n  type: feedback\n---\n\nDeploys go dev, then staging. See [[staging-gate]].\n\n**Why:** a bad deploy once.\n";

    #[test]
    fn a_note_is_read_as_its_name_its_description_and_its_body() {
        let note = parse_note(NOTE);
        assert_eq!(note.name, "deploy-order");
        assert_eq!(note.description, "Deploys go dev, then staging, then production on a word.");
        assert!(note.body.starts_with("Deploys go dev, then staging."), "{:?}", note.body);
        assert!(!note.body.contains("type: feedback"));
        // No top block: all of it is the note.
        let plain = parse_note("Tests run with npm test.\n");
        assert_eq!((plain.name.as_str(), plain.body.as_str()), ("", "Tests run with npm test."));
        // A top block that never closes is not taken for one.
        assert_eq!(parse_note("---\nname: x\nno end").body, "---\nname: x\nno end");
    }

    #[test]
    fn a_short_note_is_kept_whole_and_a_long_one_as_its_description() {
        let short = parse_note(NOTE);
        let text = item_text(&short);
        assert!(text.starts_with("Deploys go dev, then staging. See staging-gate."), "{text}");
        assert!(text.contains("**Why:** a bad deploy once."));
        let long = Note { name: "n".into(), description: "The short of it.".into(), body: "word ".repeat(400) };
        assert_eq!(item_text(&long), "The short of it.");
        // No description: the note's opening, cut to what an item holds.
        let bare = Note { body: "é".repeat(1500), ..Default::default() };
        assert_eq!(item_text(&bare).chars().count(), ITEM_CHARS);
        assert_eq!(item_text(&Note::default()), "");
    }

    fn rec(file: &str, item: &str, text: &str) -> NoteRecord {
        NoteRecord { tool: CLAUDE_CODE.into(), key: "-work-bakery".into(), file: file.into(), item: item.into(), seen: mark(text), wrote: mark(text) }
    }

    #[test]
    fn a_new_note_is_kept_a_changed_one_updated_a_missing_one_closed_and_the_rest_left() {
        let records = vec![rec("a.md", "it-a", "A as it was."), rec("b.md", "it-b", "B."), rec("gone.md", "it-g", "Gone.")];
        let notes = vec![("a.md".to_string(), "A as it is now.".to_string(), 5), ("b.md".to_string(), "B.".to_string(), 6), ("new.md".to_string(), "New.".to_string(), 7)];
        assert_eq!(
            plan(&records, &notes),
            vec![
                Step::Update { file: "a.md".into(), item: "it-a".into(), text: "A as it is now.".into() },
                Step::Keep { file: "new.md".into(), text: "New.".into(), at: 7 },
                Step::Close { file: "gone.md".into(), item: "it-g".into() },
            ]
        );
        assert!(plan(&records[1..2], &notes[1..2]).is_empty(), "nothing changed: nothing to do");
    }

    fn item(text: &str, state: ItemState, confirmed: bool) -> Item {
        let by = by_of(CLAUDE_CODE);
        let k = Keep { id: "it-1".into(), text, item_type: ItemType::Detail, ptr: crate::memory_block::Ptr { c: 0, s: 0, t: 1, a: 0, b: 0 }, as_of: 1, by: &by, audience: Some(Audience::Project { project: "git:abc".into() }), kind: "import", why: &by, quote: None, subject: None, now: 1 };
        let (row, _) = items::keep(&[], k).unwrap();
        let mut meta = items::meta_of(&row).unwrap();
        meta.state = state;
        if confirmed {
            meta.confirmed = Some(items::Confirmed { at: 2, how: "pressed".into() });
        }
        Item { row: items::with_meta(row, &meta), meta }
    }

    #[test]
    fn an_item_the_person_changed_is_no_longer_this_works_to_change() {
        let wrote = mark("Tests run with npm test.");
        assert!(still_ours(&item("Tests run with npm test.", ItemState::Current, false), &wrote));
        assert!(!still_ours(&item("Tests run with npm run test.", ItemState::Current, false), &wrote), "the words were corrected");
        assert!(!still_ours(&item("Tests run with npm test.", ItemState::Forgotten, false), &wrote), "forgotten, or undone");
        assert!(!still_ours(&item("Tests run with npm test.", ItemState::Current, true), &wrote), "the person said it is right");
        // An item that was already there when the note arrived was never written by this work.
        assert!(!still_ours(&item("Tests run with npm test.", ItemState::Current, false), ""));
    }

    #[test]
    fn a_projects_notes_are_listed_without_the_index_and_what_is_not_a_note() {
        let dir = std::env::temp_dir().join(format!("yoai-tool-memory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("MEMORY.md"), "- [a](a.md)").unwrap();
        std::fs::write(dir.join("b.md"), NOTE).unwrap();
        std::fs::write(dir.join("a.md"), "Tests run with npm test.").unwrap();
        std::fs::write(dir.join("empty.md"), "---\nname: e\n---\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "not a note").unwrap();
        let found = notes_in(&dir);
        assert_eq!(found.iter().map(|(f, _, _)| f.as_str()).collect::<Vec<_>>(), vec!["a.md", "b.md"]);
        assert_eq!(found[0].1, "Tests run with npm test.");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_notes_folder_is_named_by_its_project_and_program() {
        assert_eq!(folder_label(CLAUDE_CODE, "/home/ana/work/bakery"), "bakery: Claude Code memory");
    }

    #[test]
    fn only_a_program_with_notes_per_project_is_read_for_them() {
        assert!(has_project_memory(CLAUDE_CODE));
        for tool in [stores::CODEX, stores::CURSOR, stores::OPENCODE] {
            assert!(!has_project_memory(tool));
            assert!(projects_with_notes(tool, Path::new("/nowhere"), &[]).is_empty());
        }
    }
}
