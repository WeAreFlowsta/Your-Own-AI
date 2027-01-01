//! "Changes": what was changed in a project, file by file, and who did it,
//! read back from the signed records of its conversations.
//!
//! The records stay where they are. What the page needs of them is kept in
//! the sealed file the search keeps its words in (`transcript_search.rs`),
//! in tables of its own with a place of their own in each conversation, so
//! neither a search nor memory reads anything differently because of it. A
//! turn recorded here goes in as it is recorded; the rest (older turns,
//! another computer's) is read once, when the page is opened.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::commands_holochain::{ConversationInfo, KeptWithReply, TranscriptEntryInfo};
use crate::transcript_search::{data_key, dec, enc, keyed, open_cache, reads_by_page};

/// What is kept of a turn. Another number, and conversations are read again.
const KEPT_AS: i64 = 1;
/// The shape of a turn's record this version knows (`project_turn.rs`).
const RECORD: u64 = 1;
/// Of a question and of a step's details, this much is kept.
const ASKED_AT_MOST: usize = 4_000;
const DETAIL_AT_MOST: usize = 500;

const TABLES: &str = "CREATE TABLE IF NOT EXISTS change_convs (
           k TEXT PRIMARY KEY,
           kept_as INTEGER NOT NULL,
           after INTEGER,
           whole INTEGER NOT NULL DEFAULT 0,
           touched INTEGER NOT NULL DEFAULT 0,
           seen INTEGER NOT NULL DEFAULT 0,
           meta_enc BLOB NOT NULL
         );
         CREATE TABLE IF NOT EXISTS change_rows (
           k TEXT NOT NULL,
           id TEXT NOT NULL,
           blob_enc BLOB NOT NULL,
           PRIMARY KEY (k, id)
         );";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Conv {
    hash: String,
    agent_key: String,
    ai_id: String,
    ai_name: String,
    project: String,
}

/// A file an older turn's step named, from before turns had a record.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Edit {
    path: String,
    lines: Option<(u32, u32)>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Turn {
    reply: String,
    seq: u32,
    at: i64,
    model: String,
    model_hash: Option<String>,
    asked: String,
    /// The turn's own record, as it was written.
    record: Option<Value>,
    edits: Vec<Edit>,
    folder: Option<String>,
    /// Its steps and approvals, without thoughts or what was said.
    steps: Vec<Value>,
}

/// What came into the project from a copy of it, or was taken back out.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Brought {
    pub copy: String,
    /// Each file with its fingerprint in the project from then on.
    #[serde(default)]
    pub files: Vec<(String, Option<String>)>,
    /// What came in last was taken back out. `files`: the ones left in,
    /// because the person had changed them since.
    #[serde(default)]
    pub undone: bool,
}

/// Something kept with a reply after it was recorded.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Note {
    about: String,
    at: i64,
    review: Option<Value>,
    brought: Option<Brought>,
    /// The person pressed Undo on the reply's changes.
    #[serde(default)]
    undone: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
enum Row {
    Turn(Box<Turn>),
    Note(Note),
}

fn open(app: &AppHandle) -> Result<Connection, String> {
    let cache = open_cache(app)?;
    cache.execute_batch(TABLES).map_err(|e| format!("changes: {e}"))?;
    Ok(cache)
}

// ------------------------------------------------------- what is kept

fn cut(text: &str, at_most: usize) -> String {
    match text.char_indices().nth(at_most) {
        Some((end, _)) => format!("{}..", &text[..end]),
        None => text.to_string(),
    }
}

/// The files a turn's steps named as the ones they edit (`editedIn` in
/// `projectChanges.ts` reads the same of a turn that is running).
fn edits_in(items: &[Value]) -> Vec<Edit> {
    let mut out = Vec::new();
    for a in items.iter().filter(|i| i["type"] == "action").map(|i| &i["action"]).filter(|a| a["status"] != "failed") {
        if let Some(path) = a["diff"]["path"].as_str() {
            let n = |v: &Value| v.as_u64().map(|n| n as u32);
            out.push(Edit { path: path.into(), lines: n(&a["diff"]["added"]).zip(n(&a["diff"]["removed"])) });
        } else if a["icon"].as_str().or(a["kind"].as_str()) == Some("edit") {
            out.extend(a["locations"].as_array().into_iter().flatten().filter_map(|p| Some(Edit { path: p.as_str()?.into(), lines: None })));
        }
    }
    out
}

/// What the page needs of a reply. None: not a project's turn, or one that
/// changed nothing.
fn turn_of(e: &TranscriptEntryInfo, asked: &str) -> Option<Turn> {
    let log = e.agent_log.as_ref().filter(|l| l["surface"] != "tools")?;
    let items = log["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    let record = log.get("changes").filter(|c| !c.is_null()).cloned();
    let edits = if record.is_some() { Vec::new() } else { edits_in(items) };
    if edits.is_empty() && record.as_ref().is_none_or(|r| r["v"].as_u64() == Some(RECORD) && r["files"].as_array().is_none_or(Vec::is_empty)) {
        return None;
    }
    let steps = items
        .iter()
        .filter(|i| i["type"] == "action" || i["type"] == "permission")
        .map(|i| {
            let mut i = i.clone();
            for part in ["action", "permission"] {
                if let Some(text) = i[part]["detail"].as_str().map(|d| cut(d, DETAIL_AT_MOST)) {
                    i[part]["detail"] = text.into();
                }
            }
            i
        })
        .collect();
    Some(Turn {
        reply: e.hash.clone(),
        seq: e.sequence,
        at: e.timestamp,
        model: e.model.clone(),
        model_hash: e.model_hash.clone(),
        asked: cut(asked, ASKED_AT_MOST),
        record,
        edits,
        folder: e.folder_path.clone(),
        steps,
    })
}

fn keep(cache: &Connection, key: &[u8; 32], k: &str, row: &Row) -> Result<(), String> {
    let id = match row {
        Row::Turn(t) => t.reply.clone(),
        Row::Note(n) => format!("{}/{}/{}", n.about, n.at, if n.brought.is_some() { "brought" } else if n.undone { "undone" } else { "review" }),
    };
    let blob = enc(key, &serde_json::to_vec(row).map_err(|e| e.to_string())?)?;
    cache.execute("INSERT OR REPLACE INTO change_rows (k, id, blob_enc) VALUES (?1, ?2, ?3)", params![k, keyed(key, &id), blob]).map(|_| ()).map_err(|e| e.to_string())
}

/// Where the read of a conversation has got to.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Place {
    after: Option<i64>,
    whole: bool,
    touched: i64,
    seen: i64,
}

fn place_of(cache: &Connection, k: &str) -> Option<Place> {
    cache
        .query_row("SELECT after, whole, touched, seen FROM change_convs WHERE k = ?1 AND kept_as = ?2", params![k, KEPT_AS], |r| {
            Ok(Place { after: r.get(0)?, whole: r.get::<_, i64>(1)? != 0, touched: r.get(2)?, seen: r.get(3)? })
        })
        .optional()
        .ok()
        .flatten()
}

fn set_place(cache: &Connection, key: &[u8; 32], k: &str, conv: &Conv, p: Place) -> Result<(), String> {
    let meta = enc(key, &serde_json::to_vec(conv).map_err(|e| e.to_string())?)?;
    cache
        .execute(
            "INSERT OR REPLACE INTO change_convs (k, kept_as, after, whole, touched, seen, meta_enc) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![k, KEPT_AS, p.after, p.whole as i64, p.touched, p.seen, meta],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn drop_conv(cache: &Connection, k: &str) {
    let _ = cache.execute("DELETE FROM change_rows WHERE k = ?1", params![k]);
    let _ = cache.execute("DELETE FROM change_convs WHERE k = ?1", params![k]);
}

/// A conversation was deleted: what is kept of it goes at the same moment.
pub(crate) fn forget_conversation(app: &AppHandle, hash: &str) {
    let (Ok(key), Ok(cache)) = (data_key(app), open(app)) else { return };
    drop_conv(&cache, &keyed(&key, hash));
}

// ------------------------------------------------- as it is recorded

/// The last question of each conversation, for the reply that follows it.
static ASKED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn asked_last(conversation: &str) -> String {
    let all = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    all.iter().find(|(c, _)| c == conversation).map(|(_, text)| text.clone()).unwrap_or_default()
}

fn asked_now(conversation: &str, text: &str) {
    let mut all = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|(c, _)| c != conversation);
    all.push((conversation.into(), cut(text, ASKED_AT_MOST)));
    let over = all.len().saturating_sub(16);
    all.drain(..over);
}

/// A message was recorded in a conversation held in `folder`.
pub(crate) fn note_recorded(app: &AppHandle, agent_key: &str, conversation: &str, folder: &str, e: &TranscriptEntryInfo) {
    if e.role == "user" {
        asked_now(conversation, &e.content);
    }
    let kept = || -> Result<(), String> {
        let (key, cache) = (data_key(app)?, open(app)?);
        let k = keyed(&key, conversation);
        let turn = turn_of(e, &asked_last(conversation));
        match place_of(&cache, &k) {
            Some(p) => {
                // Read to its end, it stays so: the next read starts after
                // this message, which was written just now.
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(e.timestamp, |d| d.as_micros() as i64);
                let after = if p.whole { Some(now) } else { p.after };
                let seen = p.seen + i64::from(!e.content.trim().is_empty());
                cache.execute("UPDATE change_convs SET after = ?2, touched = max(touched, ?3), seen = ?4 WHERE k = ?1", params![k, after, if p.whole { now } else { p.touched }, seen]).map_err(|e| e.to_string())?;
            }
            // Not known yet: the turn shows at once, and the rest of the
            // conversation is read when the page is opened.
            None if turn.is_some() => {
                let project = crate::project_identity::project_identity(Path::new(folder));
                let ai_name = turn.as_ref().and_then(|t| t.record.as_ref()?["ai_name"].as_str().map(String::from)).unwrap_or_default();
                set_place(&cache, &key, &k, &Conv { hash: conversation.into(), agent_key: agent_key.into(), ai_id: agent_key.into(), ai_name, project }, Place::default())?;
            }
            None => return Ok(()),
        }
        turn.map_or(Ok(()), |t| keep(&cache, &key, &k, &Row::Turn(Box::new(t))))
    };
    if let Err(e) = kept() {
        log::warn!("[changes] a turn is not listed yet ({e}); it is read from its record");
    }
}

fn note_row(n: &KeptWithReply) -> Row {
    Row::Note(Note { about: n.about.clone(), at: n.at, review: n.review.clone(), brought: n.brought.clone(), undone: n.undone })
}

/// Something was kept with a reply: its review, or that it was brought in.
pub(crate) fn note_kept(app: &AppHandle, conversation: &str, kept: KeptWithReply) {
    let (Ok(key), Ok(cache)) = (data_key(app), open(app)) else { return };
    let k = keyed(&key, conversation);
    if place_of(&cache, &k).is_some() {
        let _ = keep(&cache, &key, &k, &note_row(&kept));
    }
}

// --------------------------------------------- the rest, from the records

static FILLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Read again from the first message in this session, because another
/// computer said there was more: once is enough.
static AGAIN: Mutex<Vec<String>> = Mutex::new(Vec::new());


/// One stretch of a conversation into what is kept.
fn keep_stretch(cache: &mut Connection, key: &[u8; 32], conv: &Conv, entries: &mut [TranscriptEntryInfo], notes: Vec<Row>, asked: &mut String, first: bool, mut place: Place) -> Result<Place, String> {
    let k = keyed(key, &conv.hash);
    entries.sort_by(|a, b| (a.sequence, a.timestamp).cmp(&(b.sequence, b.timestamp)));
    let tx = cache.transaction().map_err(|e| e.to_string())?;
    if first {
        drop_conv(&tx, &k);
        place.seen = 0;
    }
    for e in entries.iter() {
        place.seen += i64::from(!e.content.trim().is_empty());
        if e.role == "user" {
            *asked = e.content.clone();
        } else if let Some(t) = turn_of(e, asked) {
            keep(&tx, key, &k, &Row::Turn(Box::new(t)))?;
        }
    }
    for note in &notes {
        keep(&tx, key, &k, note)?;
    }
    set_place(&tx, key, &k, conv, place)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(place)
}

async fn read_one(app: &AppHandle, key: &[u8; 32], c: &ConversationInfo, conv: &Conv, from: Place) -> Result<(), String> {
    let touched = c.last_active_at.unwrap_or(c.started_at);
    let mut asked = String::new();
    if !reads_by_page(app, &c.agent_key).await {
        let mut all = crate::commands_holochain::get_conversation_transcript(c.agent_key.clone(), c.hash.clone(), app.state()).await?;
        let notes = all.iter().flat_map(|e| &e.kept).map(note_row).collect();
        keep_stretch(&mut open(app)?, key, conv, &mut all, notes, &mut asked, true, Place { after: None, whole: true, touched, seen: 0 })?;
        return Ok(());
    }
    let (mut place, mut first) = (from, from.after.is_none());
    loop {
        let mut page = crate::commands_holochain::transcript_page_07(key, &c.agent_key, &c.hash, place.after, 500).await?;
        let end = page.next.is_none();
        let next = Place { after: page.next.or(page.last_written).or(place.after), whole: end, touched: if end { touched } else { 0 }, seen: place.seen };
        let notes = page.kept.iter().map(note_row).collect();
        place = keep_stretch(&mut open(app)?, key, conv, &mut page.entries, notes, &mut asked, first, next)?;
        first = false;
        if end {
            return Ok(());
        }
    }
}

#[derive(Serialize, Debug)]
pub struct Filled {
    read: usize,
    failed: usize,
}

/// Read what is not held yet of this project's conversations. `agents`: the
/// person's AIs, by the keys their conversations are listed under.
#[tauri::command]
pub async fn project_changes_fill(app: AppHandle, folder: String, agents: Vec<String>) -> Result<Filled, String> {
    use futures::stream::{self, StreamExt};
    let _one = FILLING.lock().await;
    let began = std::time::Instant::now();
    let key = data_key(&app)?;
    let project = crate::project_identity::identity_without_writing(Path::new(&folder));
    let said = crate::memory_use::lengths(&crate::memory_rows::read_cache(&app, &key, crate::memory_items::SCOPE));
    let (mut to_read, mut listed, mut ais, mut failed) = (Vec::new(), HashSet::new(), HashSet::new(), 0usize);
    for agent in &agents {
        let Ok(convs) = crate::commands_holochain::get_conversations(app.clone(), agent.clone(), app.state(), Some(600), Some("changes in a project".into())).await else {
            failed += 1;
            continue;
        };
        for c in convs {
            listed.insert(c.hash.clone());
            ais.insert(c.ai_personality_id.clone());
            // Another program's sessions are not this app's work.
            let ours = c.source.as_deref().is_none_or(|s| !s.starts_with("import:") && s != crate::commands_holochain::WORKSPACE_MEMORY_SOURCE);
            if c.project.as_deref() != Some(&project) || !ours {
                continue;
            }
            let k = keyed(&key, &c.hash);
            let mut place = place_of(&open(&app)?, &k).unwrap_or_default();
            let grown = crate::memory_use::grew(said.get(&c.started_at).copied(), place.seen);
            if place.whole && c.last_active_at.unwrap_or(c.started_at) <= place.touched {
                let mut again = AGAIN.lock().unwrap_or_else(|e| e.into_inner());
                if !grown || again.contains(&k) {
                    continue;
                }
                // An older message arrived late, filed before the place kept.
                again.push(k);
                place = Place::default();
            }
            let conv = Conv { hash: c.hash.clone(), agent_key: c.agent_key.clone(), ai_id: c.ai_personality_id.clone(), ai_name: c.ai_personality_name.clone(), project: project.clone() };
            to_read.push((c, conv, place));
        }
    }
    let wanted = to_read.len();
    // As many at once as the search reads: the wait is the conductor's.
    let results: Vec<Result<(), String>> = stream::iter(to_read.into_iter().map(|(c, conv, place)| {
        let app = app.clone();
        async move { read_one(&app, &key, &c, &conv, place).await }
    }))
    .buffer_unordered(4)
    .collect()
    .await;
    for e in results.iter().filter_map(|r| r.as_ref().err()) {
        log::warn!("[changes] a conversation could not be read ({e}); it is read again next time");
        failed += 1;
    }
    // No longer in the records: deleted on another computer.
    let cache = open(&app)?;
    for (k, conv) in convs_in(&cache, &key)? {
        if ais.contains(&conv.ai_id) && !listed.contains(&conv.hash) {
            drop_conv(&cache, &k);
        }
    }
    log::info!("[changes] {wanted} conversations of the project read in {} ms, {failed} could not be", began.elapsed().as_millis());
    Ok(Filled { read: wanted, failed })
}

fn convs_in(cache: &Connection, key: &[u8; 32]) -> Result<Vec<(String, Conv)>, String> {
    let mut st = cache.prepare("SELECT k, meta_enc FROM change_convs").map_err(|e| e.to_string())?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))).map_err(|e| e.to_string())?;
    Ok(rows.flatten().filter_map(|(k, blob)| Some((k, serde_json::from_slice(&dec(key, &blob).ok()?).ok()?))).collect())
}

fn rows_of(cache: &Connection, key: &[u8; 32], k: &str) -> Result<Vec<Row>, String> {
    let mut st = cache.prepare("SELECT blob_enc FROM change_rows WHERE k = ?1").map_err(|e| e.to_string())?;
    let rows = st.query_map(params![k], |r| r.get::<_, Vec<u8>>(0)).map_err(|e| e.to_string())?;
    Ok(rows.flatten().filter_map(|blob| serde_json::from_slice(&dec(key, &blob).ok()?).ok()).collect())
}

// ------------------------------------------------- each file's history

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    conversation: String,
    agent_key: String,
    ai_id: String,
    reply: String,
    seq: u32,
    at: i64,
    ai_name: String,
    /// The person it was done for is the one at this computer.
    mine: bool,
    /// "edited" or "during" (see `project_turn.rs`).
    how: String,
    was: Option<String>,
    now: Option<String>,
    lines: Option<(u32, u32)>,
    /// From before turns had a record: known from its steps alone.
    from_before: bool,
    /// Done in a copy of the project, and brought in.
    copy: bool,
    /// Recorded by a newer version of the app.
    newer: bool,
    /// The person undid it, and the file was as before after that.
    undone: bool,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// As the last change left it.
    Same,
    /// Changed by something else after it.
    Since,
    /// The last change deleted it.
    Deleted,
    /// Deleted by something else after it.
    Gone,
    /// The last change was undone.
    Undone,
    /// Nothing to compare it with.
    Unknown,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FileHistory {
    path: String,
    state: State,
    /// Newest first.
    changes: Vec<Change>,
}

/// A path as one from the project's top on, with `/`.
fn from_top(path: &str, tops: &[&str]) -> String {
    let plain = |p: &str| p.replace('\\', "/").trim_end_matches('/').to_string();
    let path = if path.contains(":\\") || path.starts_with('/') || tops.iter().any(|t| t.contains('\\')) { plain(path) } else { path.to_string() };
    let inside = tops.iter().map(|t| plain(t)).filter(|t| !t.is_empty()).find_map(|t| path.strip_prefix(&t)?.strip_prefix('/').map(String::from));
    inside.unwrap_or_else(|| path.trim_start_matches("./").to_string())
}

/// What was brought in from `copy` after `at`, of this file, and not undone.
fn brought_after<'a>(notes: &[&'a Note], copy: &str, at: i64, path: &str) -> Option<&'a Option<String>> {
    // Each time this file came in: when, and as what. None: another time
    // the copy's changes came in, without it.
    let mut standing: Vec<Option<(i64, &'a Option<String>)>> = Vec::new();
    for note in notes {
        let Some(b) = note.brought.as_ref().filter(|b| b.copy == copy) else { continue };
        let named = b.files.iter().find(|(p, _)| p == path);
        match (b.undone, named) {
            (false, named) => standing.push(named.map(|(_, print)| (note.at, print))),
            (true, None) => _ = standing.pop(),
            (true, Some(_)) => {}
        }
    }
    standing.into_iter().flatten().filter(|(when, _)| *when > at).map(|(_, print)| print).next_back()
}

/// Every file's changes, the file changed last first.
fn histories(all: &[(Conv, Vec<Row>)], me: Option<&str>, top: &str, now: impl Fn(&str) -> Option<String>) -> Vec<FileHistory> {
    struct Seen {
        change: Change,
        /// The file's fingerprint in the project after it (outer None: not known).
        after: Option<Option<String>>,
        /// How the file was before it is known.
        started: bool,
    }
    let mut files: BTreeMap<String, Vec<Seen>> = BTreeMap::new();
    for (conv, rows) in all {
        let mut notes: Vec<&Note> = rows.iter().filter_map(|r| if let Row::Note(n) = r { Some(n) } else { None }).collect();
        notes.sort_by_key(|n| n.at);
        for t in rows.iter().filter_map(|r| if let Row::Turn(t) = r { Some(t) } else { None }) {
            let change = |ai_name: &str| Change {
                conversation: conv.hash.clone(),
                agent_key: conv.agent_key.clone(),
                ai_id: conv.ai_id.clone(),
                reply: t.reply.clone(),
                seq: t.seq,
                at: t.at,
                ai_name: if ai_name.is_empty() { conv.ai_name.clone() } else { ai_name.into() },
                mine: true,
                how: "edited".into(),
                was: None,
                now: None,
                lines: None,
                from_before: true,
                copy: false,
                newer: false,
                undone: notes.iter().any(|n| n.undone && n.about == t.reply),
            };
            let Some(r) = &t.record else {
                let mut by_path: BTreeMap<String, Option<(u32, u32)>> = BTreeMap::new();
                for e in &t.edits {
                    let lines = by_path.entry(from_top(&e.path, &[top, t.folder.as_deref().unwrap_or_default()])).or_default();
                    *lines = match (*lines, e.lines) {
                        (Some((a, b)), Some((x, y))) => Some((a + x, b + y)),
                        (had, new) => had.or(new),
                    };
                }
                for (path, lines) in by_path {
                    files.entry(path).or_default().push(Seen { change: Change { lines, ..change("") }, after: None, started: false });
                }
                continue;
            };
            let text = |v: &Value| v.as_str().map(String::from);
            let copy = text(&r["copy"]);
            let started = r["start"] != false;
            for f in r["files"].as_array().into_iter().flatten() {
                let Some(path) = f["path"].as_str() else { continue };
                let (was, now) = (text(&f["was"]), text(&f["now"]));
                let after = match &copy {
                    None => now.clone(),
                    // Not in the project until it was brought in.
                    Some(copy) => match brought_after(&notes, copy, t.at, path) {
                        Some(print) => print.clone(),
                        None => continue,
                    },
                };
                let n = |v: &Value| v.as_u64().map(|n| n as u32);
                let one = Change {
                    mine: r["person"].as_str().is_none_or(|p| me == Some(p)),
                    how: text(&f["how"]).unwrap_or_else(|| "during".into()),
                    lines: n(&f["lines"][0]).zip(n(&f["lines"][1])),
                    from_before: false,
                    copy: copy.is_some(),
                    newer: r["v"].as_u64() != Some(RECORD),
                    was: was.filter(|_| started),
                    now,
                    ..change(r["ai_name"].as_str().unwrap_or_default())
                };
                files.entry(path.into()).or_default().push(Seen { change: one, after: Some(after), started });
            }
        }
    }
    let mut out: Vec<FileHistory> = files
        .into_iter()
        .map(|(path, mut seen)| {
            seen.sort_by_key(|s| (s.change.at, s.change.seq));
            let here = now(&path);
            for i in 0..seen.len() {
                // What the file was when the next change began, or is now.
                // One done in a copy began in the copy. Undo leaves a file
                // alone that was changed since, so its word is not enough.
                let next = match seen.get(i + 1) {
                    Some(n) => (n.started && !n.change.copy).then(|| n.change.was.clone()),
                    None => Some(here.clone()),
                };
                let s = &mut seen[i];
                s.change.undone &= s.started && !s.change.copy && s.change.was != s.change.now && next == Some(s.change.was.clone());
            }
            let state = match seen.last() {
                Some(s) if s.change.undone => State::Undone,
                Some(Seen { after: Some(after), .. }) => match (after, &here) {
                    (None, None) => State::Deleted,
                    (Some(_), None) => State::Gone,
                    (a, h) if a == h => State::Same,
                    _ => State::Since,
                },
                _ => State::Unknown,
            };
            FileHistory { path, state, changes: seen.into_iter().rev().map(|s| s.change).collect() }
        })
        .collect();
    out.sort_by_key(|f| std::cmp::Reverse(f.changes.first().map_or(0, |c| c.at)));
    out
}

/// What is known here of a project's changes, without reading any record.
#[tauri::command]
pub async fn project_changes(app: AppHandle, folder: String) -> Result<Vec<FileHistory>, String> {
    tokio::task::spawn_blocking(move || {
        let (key, cache) = (data_key(&app)?, open(&app)?);
        let project = crate::project_identity::identity_without_writing(Path::new(&folder));
        let mut all = Vec::new();
        for (k, conv) in convs_in(&cache, &key)? {
            if conv.project == project {
                let rows = rows_of(&cache, &key, &k)?;
                all.push((conv, rows));
            }
        }
        let top = crate::project_look::top(Path::new(&folder));
        Ok(histories(&all, crate::profile::bound_identity(&app).as_deref(), &top.to_string_lossy(), |path| crate::project_look::print_now(&top, path)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// One turn, for the page of a file it changed.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TurnShown {
    asked: String,
    model: String,
    model_hash: Option<String>,
    record: Option<Value>,
    steps: Vec<Value>,
    review: Option<Value>,
}

#[tauri::command]
pub async fn project_change(app: AppHandle, conversation: String, reply: String) -> Result<Option<TurnShown>, String> {
    let (key, cache) = (data_key(&app)?, open(&app)?);
    let (mut turn, mut review) = (None, None::<(i64, Value)>);
    for row in rows_of(&cache, &key, &keyed(&key, &conversation))? {
        match row {
            Row::Turn(t) if t.reply == reply => turn = Some(t),
            Row::Note(Note { about, at, review: Some(r), .. }) if about == reply && review.as_ref().is_none_or(|(was, _)| *was <= at) => review = Some((at, r)),
            _ => {}
        }
    }
    Ok(turn.map(|t| TurnShown { asked: t.asked, model: t.model, model_hash: t.model_hash, record: t.record, steps: t.steps, review: review.map(|(_, r)| r) }))
}

#[cfg(test)]
#[path = "project_changes_tests.rs"]
mod tests;
