//! Where other programs keep their sessions, read for the standing import:
//! which sessions a program's store holds, and what one of them says past
//! a place in it.
//!
//! Two kinds of store. Claude Code and Codex write each session to a file
//! of lines and add to it: a place in such a session is a count of bytes.
//! Cursor and OpenCode keep every session in one database: a place in such
//! a session is a count of its messages. Either way a session only grows,
//! and a read from a place gives what came after it.
//!
//! Every store is opened to read and nothing else. A database is read where
//! it is, never copied (one can be many gigabytes), and its list of sessions
//! is read again only when the database's file has changed.

use crate::conversation_import as import;
use crate::tool_sessions::{Said, Stretch};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

pub(crate) const CLAUDE_CODE: &str = "claude-code";
pub(crate) const CODEX: &str = "codex";
pub(crate) const CURSOR: &str = "cursor";
pub(crate) const OPENCODE: &str = "opencode";
/// Every program sessions are brought in from, in the order they are listed.
pub(crate) const TOOLS: [&str; 4] = [CLAUDE_CODE, CODEX, CURSOR, OPENCODE];

/// One session found in a program's store.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Found {
    pub id: String,
    /// Its file, or the database it is in.
    pub path: PathBuf,
    /// What its project folder is known by in a choice ("" when the store
    /// names none).
    pub key: String,
    /// The folder it was started in, when the store says without a read of
    /// the session.
    pub folder: Option<String>,
    /// How much it holds now, in the measure its places are counted in.
    pub size: u64,
    /// When it last changed.
    pub modified_ms: i64,
}

/// Where a program keeps its sessions, when that is on this computer.
/// `config` is the folder programs keep their settings in.
pub(crate) fn root(tool: &str, home: &Path, config: Option<&Path>) -> Option<PathBuf> {
    match tool {
        CLAUDE_CODE => Some(home.join(".claude").join("projects")).filter(|p| p.is_dir()),
        CODEX => Some(home.join(".codex").join("sessions")).filter(|p| p.is_dir()),
        CURSOR => Some(config?.join("Cursor").join("User").join("globalStorage").join("state.vscdb")).filter(|p| p.is_file()),
        // The same place on every system: the program uses this layout
        // on Windows and macOS too.
        OPENCODE => Some(home.join(".local").join("share").join("opencode").join("opencode.db")).filter(|p| p.is_file()),
        _ => None,
    }
}

/// The sessions a program's store holds now.
pub(crate) fn sessions(tool: &str, root: &Path) -> Vec<Found> {
    match tool {
        CLAUDE_CODE => claude_code_sessions(root),
        CODEX => codex_sessions(root),
        CURSOR => listed(root, cursor_sessions),
        OPENCODE => listed(root, opencode_sessions),
        _ => Vec::new(),
    }
}

/// What a session holds past a place in it.
pub(crate) fn read(tool: &str, path: &Path, session: &str, from: u64) -> Result<Stretch, String> {
    match tool {
        CLAUDE_CODE => crate::tool_sessions::read_claude_code(path, from),
        CODEX => crate::tool_sessions::read_lines(path, from, import::codex_line),
        CURSOR => read_cursor(path, session, from),
        OPENCODE => read_opencode(path, session, from),
        other => Err(format!("{other} is not a program sessions are brought in from")),
    }
}

/// The folder a session was started in, read from the session itself: for
/// the programs whose list of sessions does not say.
pub(crate) fn starting_folder(tool: &str, path: &Path) -> Option<String> {
    (tool == CLAUDE_CODE).then(|| crate::tool_sessions::starting_folder(path)).flatten()
}

fn modified_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

// ── Claude Code ────────────────────────────────────────────────────────

fn claude_code_sessions(root: &Path) -> Vec<Found> {
    crate::tool_sessions::claude_code_sessions(root)
        .into_iter()
        .filter_map(|(id, path)| {
            let meta = std::fs::metadata(&path).ok()?;
            // The program's own folder for the project the file is in.
            let key = path.parent().filter(|p| *p != root).and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            Some(Found { id, key, folder: None, size: meta.len(), modified_ms: modified_ms(&meta), path })
        })
        .collect()
}

// ── Codex ──────────────────────────────────────────────────────────────

/// The folder each rollout file was started in: a file's first lines never
/// change, so each is read for it once.
static CODEX_FOLDERS: Mutex<Option<HashMap<PathBuf, String>>> = Mutex::new(None);

fn codex_folder(path: &Path) -> Option<String> {
    if let Some(known) = CODEX_FOLDERS.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(path).cloned())) {
        return Some(known);
    }
    use std::io::BufRead;
    let file = std::fs::File::open(path).ok()?;
    let folder = std::io::BufReader::new(file).lines().take(50).map_while(Result::ok).find_map(|line| import::codex_line(&line).1)?;
    if let Ok(mut g) = CODEX_FOLDERS.lock() {
        g.get_or_insert_with(HashMap::new).insert(path.to_path_buf(), folder.clone());
    }
    Some(folder)
}

/// Every rollout file under the sessions folder (kept by year, month, day).
fn codex_sessions(root: &Path) -> Vec<Found> {
    fn scan(dir: &Path, depth: usize, out: &mut Vec<Found>) {
        if depth > 4 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                scan(&path, depth + 1, out);
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("rollout-") || !name.ends_with(".jsonl") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let folder = codex_folder(&path);
            out.push(Found {
                id: name.trim_end_matches(".jsonl").to_string(),
                key: folder.clone().unwrap_or_default(),
                folder,
                size: meta.len(),
                modified_ms: modified_ms(&meta),
                path,
            });
        }
    }
    let mut out = Vec::new();
    scan(root, 0, &mut out);
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

// ── Databases ──────────────────────────────────────────────────────────

/// What says a database has changed: its file and the file its newest
/// writes wait in, each by size and time.
type Stamp = [(u64, Option<SystemTime>); 2];

fn stamp(db: &Path) -> Stamp {
    let of = |p: PathBuf| std::fs::metadata(p).map(|m| (m.len(), m.modified().ok())).unwrap_or((0, None));
    let mut wal = db.as_os_str().to_owned();
    wal.push("-wal");
    [of(db.to_path_buf()), of(PathBuf::from(wal))]
}

static LISTED: Mutex<Option<HashMap<PathBuf, (Stamp, Vec<Found>)>>> = Mutex::new(None);

/// A database's sessions, read again only when the database has changed.
/// A read that fails (the program holds the database for a moment) gives
/// the list from before.
fn listed(db: &Path, list: fn(&Path) -> Result<Vec<Found>, String>) -> Vec<Found> {
    let now = stamp(db);
    let held = LISTED.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(db).cloned()));
    if let Some((then, found)) = &held {
        if *then == now {
            return found.clone();
        }
    }
    match list(db) {
        Ok(found) => {
            if let Ok(mut g) = LISTED.lock() {
                g.get_or_insert_with(HashMap::new).insert(db.to_path_buf(), (now, found.clone()));
            }
            found
        }
        Err(e) => {
            log::warn!("[tool import] a program's sessions could not be listed: {e}");
            held.map(|(_, found)| found).unwrap_or_default()
        }
    }
}

/// A stored value as text, whichever way the database holds it.
fn text_of(value: rusqlite::types::Value) -> Option<String> {
    match value {
        rusqlite::types::Value::Text(s) => Some(s),
        rusqlite::types::Value::Blob(b) => Some(String::from_utf8_lossy(&b).to_string()),
        _ => None,
    }
}

/// A number written whole or with a fraction.
fn whole(v: &serde_json::Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))
}

// ── Cursor ─────────────────────────────────────────────────────────────
//
// One database for everything. Table `cursorDiskKV` holds, per
// conversation, `composerData:<id>` (its name, when it was made and last
// changed, and the ordered list of its messages' ids with who said each)
// and, per message, `bubbleId:<conversation>:<message>` (its text). An
// assistant message with no text is a tool step. A place in a conversation
// is a count of entries in its ordered list.

#[derive(Deserialize)]
struct CursorComposer {
    #[serde(rename = "composerId")]
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "createdAt", default)]
    created_at: serde_json::Value,
    #[serde(rename = "lastUpdatedAt", default)]
    updated_at: serde_json::Value,
    #[serde(rename = "fullConversationHeadersOnly", default)]
    headers: Vec<CursorHeader>,
    #[serde(rename = "isBestOfNSubcomposer", default)]
    side_attempt: bool,
    #[serde(rename = "workspaceIdentifier", default)]
    workspace: serde_json::Value,
}

#[derive(Deserialize)]
struct CursorHeader {
    #[serde(rename = "bubbleId")]
    bubble: String,
    /// 1 the person, 2 the assistant; a number or text.
    #[serde(rename = "type", default)]
    kind: serde_json::Value,
}

#[derive(Deserialize)]
struct CursorBubble {
    text: Option<String>,
    #[serde(rename = "createdAt")]
    created_at: Option<String>,
}

impl CursorComposer {
    fn folder(&self) -> Option<String> {
        self.workspace["uri"]["fsPath"].as_str().filter(|p| !p.trim().is_empty()).map(String::from)
    }
}

fn cursor_sessions(db: &Path) -> Result<Vec<Found>, String> {
    let conn = import::open_sqlite_readonly(db, "Cursor")?;
    // Conversations a helper ran by itself, where the database lists them.
    let mut helpers: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(mut stmt) = conn.prepare("SELECT composerId FROM composerHeaders WHERE isSubagent = 1") {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            helpers.extend(rows.flatten());
        }
    }
    let mut stmt = conn
        .prepare("SELECT value FROM cursorDiskKV WHERE key >= 'composerData:' AND key < 'composerData;' AND value IS NOT NULL")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| r.get::<_, rusqlite::types::Value>(0)).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for value in rows.flatten() {
        let Some(composer) = text_of(value).and_then(|raw| serde_json::from_str::<CursorComposer>(&raw).ok()) else { continue };
        let Some(id) = composer.id.clone() else { continue };
        if composer.side_attempt || composer.headers.is_empty() || helpers.contains(&id) {
            continue;
        }
        let folder = composer.folder();
        out.push(Found {
            id,
            path: db.to_path_buf(),
            key: folder.clone().unwrap_or_default(),
            folder,
            size: composer.headers.len() as u64,
            modified_ms: whole(&composer.updated_at).or_else(|| whole(&composer.created_at)).unwrap_or(0),
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

fn read_cursor(db: &Path, session: &str, from: u64) -> Result<Stretch, String> {
    let conn = import::open_sqlite_readonly(db, "Cursor")?;
    let mut one = conn.prepare("SELECT value FROM cursorDiskKV WHERE key = ?").map_err(|e| e.to_string())?;
    let mut value_at = |key: String| one.query_row([key], |r| r.get::<_, rusqlite::types::Value>(0)).ok().and_then(text_of);
    let mut out = Stretch { read_to: from, ..Default::default() };
    let Some(composer) = value_at(format!("composerData:{session}")).and_then(|raw| serde_json::from_str::<CursorComposer>(&raw).ok()) else {
        return Ok(out);
    };
    out.folder = composer.folder();
    out.began = whole(&composer.created_at).map(|ms| ms * 1000);
    out.title_generated = composer.name.clone().map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    for (i, header) in composer.headers.iter().enumerate().skip(from as usize) {
        let ends_at = i as u64 + 1;
        out.read_to = ends_at;
        let kind = header.kind.as_i64().or_else(|| header.kind.as_str().and_then(|s| s.parse().ok()));
        let role = match kind {
            Some(1) => "user",
            Some(2) => "assistant",
            _ => continue,
        };
        let Some(bubble) = value_at(format!("bubbleId:{session}:{}", header.bubble)).and_then(|raw| serde_json::from_str::<CursorBubble>(&raw).ok()) else { continue };
        let text = bubble.text.unwrap_or_default();
        let text = text.trim();
        if text.is_empty() || import::is_harness_text(text) {
            continue;
        }
        out.messages.push(Said { role: role.to_string(), text: text.to_string(), at: bubble.created_at.as_deref().and_then(import::iso_to_micros), ends_at });
    }
    Ok(out)
}

// ── OpenCode ───────────────────────────────────────────────────────────
//
// One database: `session` (id, parent_id for a helper's session, title,
// time_created in milliseconds, in newer versions the folder and the time
// of the last change), `message` (id, session_id, time_created, data with
// the role) and `part` (id, message_id, data; the parts of type "text"
// carry the words). A place in a session is a count of its messages in the
// order they were made.

#[derive(Deserialize)]
struct OpenCodeMessage {
    role: Option<String>,
}

#[derive(Deserialize)]
struct OpenCodePart {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
    #[serde(default)]
    synthetic: bool,
    #[serde(default)]
    ignored: bool,
}

/// The session table's columns that not every version has.
fn opencode_columns(conn: &rusqlite::Connection) -> (bool, bool) {
    let mut names: Vec<String> = Vec::new();
    if let Ok(mut stmt) = conn.prepare("SELECT name FROM pragma_table_info('session')") {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            names.extend(rows.flatten());
        }
    }
    (names.iter().any(|n| n == "directory"), names.iter().any(|n| n == "time_updated"))
}

fn opencode_sessions(db: &Path) -> Result<Vec<Found>, String> {
    let conn = import::open_sqlite_readonly(db, "OpenCode")?;
    let (has_folder, has_updated) = opencode_columns(&conn);
    let sql = format!(
        "SELECT s.id, s.time_created, {}, {}, \
         (SELECT COUNT(*) FROM message m WHERE m.session_id = s.id), \
         (SELECT MAX(m.time_created) FROM message m WHERE m.session_id = s.id) \
         FROM session s WHERE s.parent_id IS NULL ORDER BY s.id",
        if has_folder { "s.directory" } else { "NULL" },
        if has_updated { "s.time_updated" } else { "NULL" },
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<i64>>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (id, created, folder, updated, messages, last_message) in rows.flatten() {
        if messages == 0 {
            continue;
        }
        let folder = folder.filter(|f| !f.trim().is_empty());
        out.push(Found {
            id,
            path: db.to_path_buf(),
            key: folder.clone().unwrap_or_default(),
            folder,
            size: messages as u64,
            modified_ms: updated.max(last_message).or(created).unwrap_or(0),
        });
    }
    Ok(out)
}

fn read_opencode(db: &Path, session: &str, from: u64) -> Result<Stretch, String> {
    let conn = import::open_sqlite_readonly(db, "OpenCode")?;
    let (has_folder, _) = opencode_columns(&conn);
    let mut out = Stretch { read_to: from, ..Default::default() };
    let about = conn.query_row(
        &format!("SELECT title, time_created, {} FROM session WHERE id = ?", if has_folder { "directory" } else { "NULL" }),
        [session],
        |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, Option<String>>(2)?)),
    );
    let Ok((title, created, folder)) = about else { return Ok(out) };
    out.title_generated = title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    out.began = created.map(|ms| ms * 1000);
    out.folder = folder.filter(|f| !f.trim().is_empty());

    let mut messages = conn.prepare("SELECT id, time_created, data FROM message WHERE session_id = ? ORDER BY time_created, id").map_err(|e| e.to_string())?;
    let mut parts = conn.prepare("SELECT data FROM part WHERE message_id = ? ORDER BY id").map_err(|e| e.to_string())?;
    let rows = messages
        .query_map([session], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, String>(2)?)))
        .map_err(|e| e.to_string())?
        .collect::<Vec<_>>();
    for (i, row) in rows.into_iter().enumerate().skip(from as usize) {
        let ends_at = i as u64 + 1;
        out.read_to = ends_at;
        let Ok((id, time_ms, data)) = row else { continue };
        let Some(role) = serde_json::from_str::<OpenCodeMessage>(&data).ok().and_then(|m| m.role).and_then(|r| import::normalize_role(&r)) else { continue };
        let Ok(found) = parts.query_map([&id], |r| r.get::<_, String>(0)) else { continue };
        let text = found
            .flatten()
            .filter_map(|raw| serde_json::from_str::<OpenCodePart>(&raw).ok())
            .filter(|p| p.kind.as_deref() == Some("text") && !p.synthetic && !p.ignored)
            .filter_map(|p| p.text)
            .filter(|t| !t.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        out.messages.push(Said { role: role.to_string(), text: text.to_string(), at: time_ms.map(|ms| ms * 1000), ends_at });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yoai-tool-stores-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn said(stretch: &Stretch) -> Vec<(&str, &str)> {
        stretch.messages.iter().map(|m| (m.role.as_str(), m.text.as_str())).collect()
    }

    fn codex_message(role: &str, kind: &str, text: &str, second: u32) -> String {
        serde_json::json!({
            "timestamp": format!("2026-03-03T09:00:{second:02}.000Z"), "type": "response_item",
            "payload": { "type": "message", "role": role, "content": [{ "type": kind, "text": text }] },
        })
        .to_string()
    }

    #[test]
    fn a_codex_session_is_found_with_its_folder_and_read_from_where_the_last_read_stopped() {
        let root = scratch("codex");
        let day = root.join("2026").join("03").join("03");
        std::fs::create_dir_all(&day).unwrap();
        let path = day.join("rollout-2026-03-03T09-00-00-abc.jsonl");
        let meta = serde_json::json!({ "timestamp": "2026-03-03T09:00:00.000Z", "type": "session_meta", "payload": { "id": "abc", "cwd": "/work/bakery-site" } }).to_string();
        let harness = codex_message("user", "input_text", "<environment_context>the harness</environment_context>", 1);
        let tool_call = serde_json::json!({ "timestamp": "2026-03-03T09:00:02.000Z", "type": "response_item", "payload": { "type": "function_call", "name": "shell" } }).to_string();
        std::fs::write(&path, format!("{meta}\n{harness}\n{}\n{tool_call}\n{}\n", codex_message("user", "input_text", "What does the oven cost?", 3), codex_message("assistant", "output_text", "The deck oven is 4,200.", 4))).unwrap();
        std::fs::write(day.join("notes.jsonl"), "{}\n").unwrap();

        let found = sessions(CODEX, &root);
        assert_eq!(found.len(), 1, "only rollout files are sessions");
        assert_eq!(found[0].id, "rollout-2026-03-03T09-00-00-abc");
        assert_eq!((found[0].key.as_str(), found[0].folder.as_deref()), ("/work/bakery-site", Some("/work/bakery-site")));
        assert_eq!(found[0].size, std::fs::metadata(&path).unwrap().len());

        let first = read(CODEX, &path, &found[0].id, 0).unwrap();
        assert_eq!(said(&first), vec![("user", "What does the oven cost?"), ("assistant", "The deck oven is 4,200.")]);
        assert_eq!(first.folder.as_deref(), Some("/work/bakery-site"));
        assert_eq!(first.began, import::iso_to_micros("2026-03-03T09:00:00.000Z"));
        assert_eq!(first.read_to, found[0].size);

        let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(f, "{}", codex_message("user", "input_text", "And the mixer?", 5)).unwrap();
        // A line the program is still writing waits for the next look.
        write!(f, "{}", &codex_message("assistant", "output_text", "The mixer is", 6)[..40]).unwrap();
        let more = read(CODEX, &path, &found[0].id, first.read_to).unwrap();
        assert_eq!(said(&more), vec![("user", "And the mixer?")]);
        assert!(more.read_to > first.read_to && more.read_to < std::fs::metadata(&path).unwrap().len());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn cursor_db(dir: &Path) -> (PathBuf, rusqlite::Connection) {
        let db = dir.join("state.vscdb");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch("CREATE TABLE cursorDiskKV (key TEXT PRIMARY KEY, value BLOB); CREATE TABLE composerHeaders (composerId TEXT, isSubagent INTEGER);").unwrap();
        (db, conn)
    }

    fn put(conn: &rusqlite::Connection, key: &str, value: serde_json::Value) {
        conn.execute("INSERT OR REPLACE INTO cursorDiskKV (key, value) VALUES (?, ?)", [key, &value.to_string()]).unwrap();
    }

    #[test]
    fn a_cursor_conversation_is_found_and_read_by_count_of_messages() {
        let dir = scratch("cursor");
        let (db, conn) = cursor_db(&dir);
        put(&conn, "composerData:c1", serde_json::json!({
            "composerId": "c1", "name": "Oven prices", "createdAt": 1_772_528_400_000i64, "lastUpdatedAt": 1_772_528_460_000i64,
            "workspaceIdentifier": { "id": "w", "uri": { "fsPath": "/work/bakery-site" } },
            "fullConversationHeadersOnly": [{ "bubbleId": "b1", "type": 1 }, { "bubbleId": "b2", "type": 2 }, { "bubbleId": "b3", "type": "2" }],
        }));
        put(&conn, "bubbleId:c1:b1", serde_json::json!({ "text": "What does the oven cost?", "createdAt": "2026-03-03T09:00:01.000Z" }));
        put(&conn, "bubbleId:c1:b2", serde_json::json!({ "text": "" }));
        put(&conn, "bubbleId:c1:b3", serde_json::json!({ "text": "The deck oven is 4,200." }));
        // Left out: nothing said, a side attempt, a helper's own conversation.
        put(&conn, "composerData:empty", serde_json::json!({ "composerId": "empty", "fullConversationHeadersOnly": [] }));
        put(&conn, "composerData:side", serde_json::json!({ "composerId": "side", "isBestOfNSubcomposer": true, "fullConversationHeadersOnly": [{ "bubbleId": "x", "type": 1 }] }));
        put(&conn, "composerData:helper", serde_json::json!({ "composerId": "helper", "fullConversationHeadersOnly": [{ "bubbleId": "x", "type": 1 }] }));
        conn.execute("INSERT INTO composerHeaders VALUES ('helper', 1)", []).unwrap();

        let found = sessions(CURSOR, &db);
        assert_eq!(found.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), vec!["c1"]);
        assert_eq!((found[0].size, found[0].modified_ms, found[0].key.as_str()), (3, 1_772_528_460_000, "/work/bakery-site"));

        let first = read(CURSOR, &db, "c1", 0).unwrap();
        assert_eq!(said(&first), vec![("user", "What does the oven cost?"), ("assistant", "The deck oven is 4,200.")]);
        assert_eq!(first.messages.iter().map(|m| m.ends_at).collect::<Vec<_>>(), vec![1, 3]);
        assert_eq!((first.read_to, first.began, first.title_generated.as_deref(), first.folder.as_deref()), (3, Some(1_772_528_400_000_000), Some("Oven prices"), Some("/work/bakery-site")));

        // Nothing new: nothing read, the place stays.
        let again = read(CURSOR, &db, "c1", 3).unwrap();
        assert!(again.messages.is_empty());
        assert_eq!(again.read_to, 3);

        // The conversation goes on: only what was added comes back, and the
        // changed database is listed again.
        put(&conn, "composerData:c1", serde_json::json!({
            "composerId": "c1", "name": "Oven prices", "createdAt": 1_772_528_400_000i64, "lastUpdatedAt": 1_772_528_520_000i64,
            "fullConversationHeadersOnly": [{ "bubbleId": "b1", "type": 1 }, { "bubbleId": "b2", "type": 2 }, { "bubbleId": "b3", "type": 2 }, { "bubbleId": "b4", "type": 1 }],
        }));
        put(&conn, "bubbleId:c1:b4", serde_json::json!({ "text": "And the mixer?" }));
        let more = read(CURSOR, &db, "c1", 3).unwrap();
        assert_eq!(said(&more), vec![("user", "And the mixer?")]);
        assert_eq!(more.read_to, 4);
        assert_eq!(cursor_sessions(&db).unwrap()[0].size, 4);

        // A conversation that is gone, or shorter than the place: nothing,
        // and the place is kept.
        assert_eq!(read(CURSOR, &db, "c1", 9).unwrap().read_to, 9);
        assert_eq!(read(CURSOR, &db, "gone", 2).unwrap(), Stretch { read_to: 2, ..Default::default() });
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn opencode_db(dir: &Path, newer: bool) -> (PathBuf, rusqlite::Connection) {
        let db = dir.join("opencode.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        let more = if newer { ", directory TEXT, time_updated INTEGER" } else { "" };
        conn.execute_batch(&format!(
            "CREATE TABLE session (id TEXT PRIMARY KEY, parent_id TEXT, title TEXT, time_created INTEGER{more});
             CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);
             CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, data TEXT);"
        ))
        .unwrap();
        (db, conn)
    }

    fn opencode_message(conn: &rusqlite::Connection, id: &str, session: &str, at: i64, role: &str, parts: &[serde_json::Value]) {
        conn.execute("INSERT INTO message VALUES (?, ?, ?, ?)", rusqlite::params![id, session, at, serde_json::json!({ "role": role }).to_string()]).unwrap();
        for (i, part) in parts.iter().enumerate() {
            conn.execute("INSERT INTO part VALUES (?, ?, ?)", rusqlite::params![format!("{id}-p{i}"), id, part.to_string()]).unwrap();
        }
    }

    #[test]
    fn an_opencode_session_is_found_and_read_by_count_of_messages() {
        let dir = scratch("opencode");
        let (db, conn) = opencode_db(&dir, true);
        conn.execute("INSERT INTO session VALUES ('s1', NULL, 'Oven prices', 1000, '/work/bakery-site', 5000)", []).unwrap();
        conn.execute("INSERT INTO session VALUES ('helper', 's1', 'A helper', 1000, '/work/bakery-site', 5000)", []).unwrap();
        conn.execute("INSERT INTO session VALUES ('quiet', NULL, 'Nothing said', 1000, '/work/other', 1000)", []).unwrap();
        let text = |t: &str| serde_json::json!({ "type": "text", "text": t });
        opencode_message(&conn, "m1", "s1", 2000, "user", &[text("What does the oven cost?"), serde_json::json!({ "type": "text", "text": "added by the program", "synthetic": true })]);
        opencode_message(&conn, "m2", "s1", 3000, "assistant", &[serde_json::json!({ "type": "tool", "tool": "read" })]);
        opencode_message(&conn, "m3", "s1", 4000, "assistant", &[serde_json::json!({ "type": "reasoning", "text": "thinking" }), text("The deck oven is 4,200.")]);
        opencode_message(&conn, "h1", "helper", 2000, "user", &[text("a helper's task")]);

        let found = sessions(OPENCODE, &db);
        assert_eq!(found.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), vec!["s1"]);
        assert_eq!((found[0].size, found[0].modified_ms, found[0].folder.as_deref()), (3, 5000, Some("/work/bakery-site")));

        let first = read(OPENCODE, &db, "s1", 0).unwrap();
        assert_eq!(said(&first), vec![("user", "What does the oven cost?"), ("assistant", "The deck oven is 4,200.")]);
        assert_eq!(first.messages.iter().map(|m| (m.ends_at, m.at)).collect::<Vec<_>>(), vec![(1, Some(2_000_000)), (3, Some(4_000_000))]);
        assert_eq!((first.read_to, first.began, first.title_generated.as_deref(), first.folder.as_deref()), (3, Some(1_000_000), Some("Oven prices"), Some("/work/bakery-site")));

        opencode_message(&conn, "m4", "s1", 6000, "user", &[text("And the mixer?")]);
        let more = read(OPENCODE, &db, "s1", 3).unwrap();
        assert_eq!(said(&more), vec![("user", "And the mixer?")]);
        assert_eq!(more.read_to, 4);
        assert_eq!(read(OPENCODE, &db, "gone", 2).unwrap(), Stretch { read_to: 2, ..Default::default() });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_older_opencode_database_without_the_newer_columns_is_read() {
        let dir = scratch("opencode-older");
        let (db, conn) = opencode_db(&dir, false);
        conn.execute("INSERT INTO session VALUES ('s1', NULL, '', 1000)", []).unwrap();
        opencode_message(&conn, "m1", "s1", 2000, "user", &[serde_json::json!({ "type": "text", "text": "What does the oven cost?" })]);
        let found = opencode_sessions(&db).unwrap();
        assert_eq!((found[0].size, found[0].modified_ms, found[0].key.as_str(), found[0].folder.clone()), (1, 2000, "", None));
        let read = read(OPENCODE, &db, "s1", 0).unwrap();
        assert_eq!(said(&read), vec![("user", "What does the oven cost?")]);
        assert_eq!((read.title_generated.clone(), read.folder.clone()), (None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_database_is_listed_again_only_when_it_has_changed() {
        let dir = scratch("listed");
        let db = dir.join("store.db");
        std::fs::write(&db, "one").unwrap();
        static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        fn list(db: &Path) -> Result<Vec<Found>, String> {
            let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(vec![Found { id: format!("listing-{n}"), path: db.to_path_buf(), ..Default::default() }])
        }
        assert_eq!(listed(&db, list)[0].id, "listing-0");
        assert_eq!(listed(&db, list)[0].id, "listing-0", "unchanged: not read again");
        std::fs::write(&db, "one and more").unwrap();
        assert_eq!(listed(&db, list)[0].id, "listing-1");
        // A read that fails keeps the list from before.
        std::fs::write(&db, "changed again, and held").unwrap();
        fn held(_: &Path) -> Result<Vec<Found>, String> {
            Err("the database is locked".into())
        }
        assert_eq!(listed(&db, held)[0].id, "listing-1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_program_is_looked_for_where_it_keeps_its_sessions() {
        let home = scratch("roots-home");
        let config = scratch("roots-config");
        for tool in TOOLS {
            assert_eq!(root(tool, &home, Some(&config)), None, "{tool}: nothing there yet");
        }
        std::fs::create_dir_all(home.join(".claude/projects")).unwrap();
        std::fs::create_dir_all(home.join(".codex/sessions")).unwrap();
        std::fs::create_dir_all(config.join("Cursor/User/globalStorage")).unwrap();
        std::fs::write(config.join("Cursor/User/globalStorage/state.vscdb"), "").unwrap();
        std::fs::create_dir_all(home.join(".local/share/opencode")).unwrap();
        std::fs::write(home.join(".local/share/opencode/opencode.db"), "").unwrap();
        for tool in TOOLS {
            assert!(root(tool, &home, Some(&config)).is_some(), "{tool}");
        }
        assert_eq!(root(CURSOR, &home, None), None);
        assert_eq!(root("something-else", &home, Some(&config)), None);
        let _ = std::fs::remove_dir_all(&home);
        let _ = std::fs::remove_dir_all(&config);
    }
}
