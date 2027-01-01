//! Full-text search across a person's conversations, own and imported.
//!
//! The records live on the chain, encrypted, a page at a time; the per-AI
//! episodic index is a recall CACHE (1,000 entries, text cut short) - not
//! an archive. Search needs its own index over the RECORDS, so:
//!
//!  - an encrypted text cache on disk (`search-cache.sqlite` beside the
//!    document library, every blob under the data key - never conversation
//!    text in the clear at rest), filled by reading the records and kept
//!    current by every turn recorded after that; rebuildable, never the
//!    source of truth;
//!  - an in-memory FTS5 index built from that cache the first time a search
//!    is asked for in a session, and fed by each new turn.
//!
//! Nothing in the file identifies a conversation either: row keys are a
//! keyed hash of the record id (the plain id rides inside the encrypted
//! blob), the agent key is not stored, and the metadata (title, AI name)
//! is a blob like the text. In the clear: the number of conversations and
//! messages, and sequence numbers.
//!
//! A search never reads the chain. "Read my conversations for search" does,
//! once per conversation (a conversation whose entry count has not changed
//! is not read again), with progress on `transcript-search-progress`.
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands_holochain::HolochainState;

/// The in-memory index for this session, or None until a search asks.
static INDEX: Mutex<Option<(PathBuf, Connection)>> = Mutex::new(None);
static BUILDING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
/// Agents refreshed from the records this session (once each).
static REFRESHED: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[derive(Serialize, Deserialize, Clone, Debug)]
struct ConvMeta {
    /// The conversation's record id (in the clear only in memory).
    #[serde(default)]
    hash: String,
    agent_key: String,
    ai_id: String,
    ai_name: String,
    title: Option<String>,
    source: Option<String>,
    started_at: i64,
    /// The project it was held in, by the project's identity, and the name
    /// it is known by where the conversation was held.
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    project_name: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct EntryText {
    role: String,
    at: i64,
    content: String,
    /// The reply was given exchanges from memory's search: it reports
    /// what was found, and is not found again as if it were a source.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    given: bool,
    /// The reply was handed anything memory holds on the question
    /// (exchanges, a kept item's note, a saved line): what it says of
    /// that is memory said back, and keeping does not keep it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    from_memory: bool,
    /// The person stopped the reply before its end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    stopped: bool,
    /// The turn was about the person's health.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    health: bool,
}

fn cache_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::profile::root(app).map_err(|e| format!("No app data dir: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("app data dir: {e}"))?;
    Ok(dir.join("search-cache.sqlite"))
}

/// The cache's layout. A file from an older layout is dropped and read
/// again - it is a cache, rebuildable by design, never the source of truth.
const CACHE_VERSION: i64 = 2;

/// The cache's tables. `reads`: where the read of a conversation has got to.
const TABLES: &str = "CREATE TABLE IF NOT EXISTS convs (
           k TEXT PRIMARY KEY,
           entries INTEGER NOT NULL,
           meta_enc BLOB NOT NULL,
           touched INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE IF NOT EXISTS entries (
           k TEXT NOT NULL,
           seq INTEGER NOT NULL,
           blob_enc BLOB NOT NULL,
           PRIMARY KEY (k, seq)
         );
         CREATE TABLE IF NOT EXISTS reads (
           k TEXT PRIMARY KEY,
           after INTEGER,
           whole INTEGER NOT NULL DEFAULT 0,
           listed INTEGER NOT NULL DEFAULT 0
         );";

pub(crate) fn open_cache(app: &AppHandle) -> Result<Connection, String> {
    let conn = Connection::open(cache_path(app)?).map_err(|e| format!("search cache: {e}"))?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap_or(0);
    if version != CACHE_VERSION {
        conn.execute_batch("DROP TABLE IF EXISTS convs; DROP TABLE IF EXISTS entries; DROP TABLE IF EXISTS reads;")
            .map_err(|e| format!("search cache reset: {e}"))?;
        conn.pragma_update(None, "user_version", CACHE_VERSION).map_err(|e| e.to_string())?;
        if version != 0 {
            log::info!("[search] cache was layout {version}, now {CACHE_VERSION}: emptied, read again on the next search");
        }
    }
    conn.execute_batch(&format!("PRAGMA journal_mode = WAL; {TABLES}"))
    .map_err(|e| format!("search cache schema: {e}"))?;
    Ok(conn)
}

pub(crate) fn enc(key: &[u8; 32], plain: &[u8]) -> Result<Vec<u8>, String> {
    let (nonce, cipher) = crate::transcript_crypto::encrypt(key, plain)?;
    let mut out = Vec::with_capacity(24 + cipher.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&cipher);
    Ok(out)
}

pub(crate) fn dec(key: &[u8; 32], blob: &[u8]) -> Result<Vec<u8>, String> {
    if blob.len() < 24 {
        return Err("search cache: blob too short".into());
    }
    crate::transcript_crypto::decrypt(key, &blob[..24], &blob[24..])
}

/// A row key nobody can turn back into a record id without the data key.
pub(crate) fn keyed(key: &[u8; 32], id: &str) -> String {
    blake3::keyed_hash(key, id.as_bytes()).to_hex().to_string()
}

pub(crate) fn data_key(app: &AppHandle) -> Result<[u8; 32], String> {
    let hc: State<'_, Arc<HolochainState>> = app.state();
    hc.get()?.data_key()
}

// ---------------------------------------------------------------- the index

fn fresh_index() -> Result<Connection, String> {
    let c = Connection::open_in_memory().map_err(|e| e.to_string())?;
    // Text is the only indexed column; the rest ride along for the result.
    c.execute_batch(
        "CREATE VIRTUAL TABLE e USING fts5(
           content,
           hash UNINDEXED, seq UNINDEXED, role UNINDEXED, at UNINDEXED,
           agent_key UNINDEXED, ai_id UNINDEXED, ai_name UNINDEXED,
           title UNINDEXED, source UNINDEXED,
           tokenize = 'unicode61 remove_diacritics 2'
         );",
    )
    .map_err(|e| e.to_string())?;
    Ok(c)
}

fn index_insert(c: &Connection, hash: &str, seq: u32, e: &EntryText, m: &ConvMeta) -> Result<(), String> {
    c.execute(
        "INSERT INTO e (content, hash, seq, role, at, agent_key, ai_id, ai_name, title, source) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![e.content, hash, seq, e.role, e.at, m.agent_key, m.ai_id, m.ai_name, m.title, m.source],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Load the in-memory index from the cache (once per session).
fn ensure_index(app: &AppHandle) -> Result<(), String> {
    let mut guard = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    let path = cache_path(app)?;
    if guard.as_ref().map(|(p, _)| p == &path).unwrap_or(false) {
        return Ok(());
    }
    let key = data_key(app)?;
    let cache = open_cache(app)?;
    let idx = fresh_index()?;
    let mut metas: std::collections::HashMap<String, ConvMeta> = std::collections::HashMap::new();
    {
        let mut stmt = cache.prepare("SELECT k, meta_enc FROM convs").map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))).map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            if let Ok(m) = serde_json::from_slice::<ConvMeta>(&dec(&key, &row.1)?) {
                if !m.hash.is_empty() {
                    metas.insert(row.0, m);
                }
            }
        }
    }
    let t0 = std::time::Instant::now();
    let mut n = 0usize;
    {
        let mut stmt = cache.prepare("SELECT k, seq, blob_enc FROM entries").map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?, r.get::<_, Vec<u8>>(2)?)))
            .map_err(|e| e.to_string())?;
        for (k, seq, blob) in rows.flatten() {
            let Some(m) = metas.get(&k) else { continue };
            if let Ok(e) = serde_json::from_slice::<EntryText>(&dec(&key, &blob)?) {
                index_insert(&idx, &m.hash, seq, &e, m)?;
                n += 1;
            }
        }
    }
    log::info!("[search] index loaded: {n} messages from {} conversations in {} ms", metas.len(), t0.elapsed().as_millis());
    *guard = Some((path, idx));
    Ok(())
}

// ---------------------------------------------------------------- building

#[derive(Serialize, Clone)]
pub struct SearchProgress {
    pub done: usize,
    pub total: usize,
    pub finished: bool,
    pub cancelled: bool,
}

#[derive(Serialize, Clone)]
pub struct SearchStatus {
    pub conversations: usize,
    pub messages: usize,
    pub building: bool,
}

#[tauri::command]
pub fn transcript_search_status(app: AppHandle) -> Result<SearchStatus, String> {
    let cache = open_cache(&app)?;
    let conversations: usize = cache.query_row("SELECT count(*) FROM convs", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? as usize;
    let messages: usize = cache.query_row("SELECT count(*) FROM entries", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? as usize;
    Ok(SearchStatus { conversations, messages, building: BUILDING.load(Ordering::SeqCst) })
}

#[tauri::command]
pub fn transcript_search_cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Read this agent's conversations into the cache (and the index, when it
/// is loaded): every conversation the cache does not hold at its current
/// entry count. Runs in the background; progress on
/// `transcript-search-progress`; one build at a time.
#[tauri::command]
pub async fn transcript_search_build(app: AppHandle, agent_key: String) -> Result<(), String> {
    if BUILDING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    CANCEL.store(false, Ordering::SeqCst);
    tauri::async_runtime::spawn(async move {
        let r = build(&app, &agent_key).await;
        BUILDING.store(false, Ordering::SeqCst);
        if let Err(e) = r {
            log::warn!("[search] reading conversations failed: {e}");
            let _ = app.emit("transcript-search-progress", SearchProgress { done: 0, total: 0, finished: true, cancelled: true });
        }
    });
    Ok(())
}

/// How one conversation's read ended in `build`.
enum Read {
    /// Read whole in one call: to be stored.
    Whole(Box<crate::commands_holochain::ConversationInfo>, i64, Vec<crate::commands_holochain::TranscriptEntryInfo>),
    /// Read by page, which keeps what it reads itself. `true`: asked to stop.
    ByPage(bool),
    Failed,
}

async fn build(app: &AppHandle, agent_key: &str) -> Result<(), String> {
    use futures::stream::{self, StreamExt};
    let key = data_key(app)?;
    // The list the drawer shows (its cache is write-through, so a fresh one IS the list).
    let convs = crate::commands_holochain::get_conversations(app.clone(), agent_key.to_string(), app.state(), Some(600), Some("search index".into())).await?;
    let total = convs.len();
    let t0 = std::time::Instant::now();
    // Known and untouched since the cache read it: nothing to read. A turn
    // recorded since goes into the cache as it happens (`note_recorded`),
    // which also moves the stamp forward.
    let mut done = 0usize;
    let mut to_read = Vec::new();
    let listed: std::collections::HashSet<String> = convs.iter().map(|c| c.hash.clone()).collect();
    // The list is one AI's (its older agent generations included): only that
    // AI's cached conversations are compared with it.
    let ais: std::collections::HashSet<String> = convs.iter().map(|c| c.ai_personality_id.clone()).collect();
    // An import still being written into this AI: its conversations are
    // left for the read that follows it (the import wakes memory's reader
    // when it ends). Read now, a half-written one would be kept as it is.
    let importing = crate::conversation_import::adopting_into(agent_key);
    // A conversation another device added to says so in a row of its own:
    // its place in the list does not change when it grows.
    let said = crate::memory_use::lengths(&crate::memory_rows::read_cache(app, &key, crate::memory_items::SCOPE));
    for c in convs {
        if importing && c.source.as_deref().is_some_and(|s| s.starts_with("import:")) {
            continue;
        }
        let touched_since = c.last_active_at.unwrap_or(c.started_at);
        let k = keyed(&key, &c.hash);
        let grown = crate::memory_use::grew(said.get(&c.started_at).copied(), cached_entries_count(app, &k));
        if touched_since <= cached_touch(app, &k) && !grown {
            done += 1;
        } else {
            to_read.push((c, touched_since, grown));
        }
    }
    let _ = app.emit("transcript-search-progress", SearchProgress { done, total, finished: false, cancelled: false });
    let by_page = reads_by_page(app, agent_key).await;
    // The cost of a read is the conductor's per-call latency, not the size of
    // a conversation (measured: ~580 ms each, 2-6 messages) - so several run
    // at once. Four: enough to hide the latency, few enough to leave the
    // conductor room for the chat.
    let read_count = to_read.len();
    let mut reads = stream::iter(to_read.into_iter().map(|(c, touched, grown)| {
        let app = app.clone();
        async move {
            if CANCEL.load(Ordering::SeqCst) {
                return None;
            }
            // A read that fails keeps nothing as the conversation's words:
            // kept as empty, it would never be read again.
            if by_page {
                let read = read_conversation_by_page(&app, &key, &c, touched, grown).await;
                if let Err(e) = &read {
                    log::warn!("[search] a conversation's read by page stopped ({e}); it carries on from its place next time");
                }
                return Some(Read::ByPage(matches!(read, Ok(PageRead::Stopped))));
            }
            match crate::commands_holochain::get_conversation_transcript(c.agent_key.clone(), c.hash.clone(), app.state()).await {
                Ok(entries) => Some(Read::Whole(Box::new(c), touched, entries)),
                Err(e) => {
                    log::warn!("[search] a conversation could not be read ({e}); it is read again next time");
                    Some(Read::Failed)
                }
            }
        }
    }))
    .buffer_unordered(4);
    let mut cancelled = false;
    while let Some(item) = reads.next().await {
        let (c, touched, entries) = match item {
            None | Some(Read::ByPage(true)) => { cancelled = true; break }
            Some(Read::ByPage(false)) | Some(Read::Failed) => {
                done += 1;
                let _ = app.emit("transcript-search-progress", SearchProgress { done, total, finished: false, cancelled: false });
                continue;
            }
            Some(Read::Whole(c, touched, entries)) => (*c, touched, entries),
        };
        let meta = meta_of(&c);
        store_conversation(app, &key, &c.hash, &meta, entries.iter().map(|e| (e.sequence, entry_text(e))), touched)?;
        done += 1;
        let _ = app.emit("transcript-search-progress", SearchProgress { done, total, finished: false, cancelled: false });
    }
    let gone = if cancelled { 0 } else { drop_missing(app, &key, &ais, &listed).unwrap_or(0) };
    log::info!("[search] read {read_count} of {total} conversations for search in {} ms{}{}", t0.elapsed().as_millis(), if cancelled { " - stopped" } else { "" }, if gone > 0 { format!(", {gone} no longer in the records dropped") } else { String::new() });
    let _ = app.emit("transcript-search-progress", SearchProgress { done, total, finished: true, cancelled });
    // New text may hold new words: an old list of them is made again now,
    // while nobody waits.
    if read_count > 0 {
        let _ = words(app, true);
    }
    Ok(())
}

/// A conversation as the text cache holds it, for memory's index (which
/// keeps vectors under the same row key and reads the words from here).
pub(crate) struct CachedConv {
    pub k: String,
    /// The highest sequence held, or -1 when no message is.
    pub last_seq: i64,
    pub touched: i64,
    pub hash: String,
    pub agent_key: String,
    pub ai_name: String,
    pub source: Option<String>,
    pub started_at: i64,
    pub title: Option<String>,
    pub project: Option<String>,
    pub project_name: Option<String>,
}

/// One message of a cached conversation.
pub(crate) struct CachedEntry {
    pub seq: u32,
    pub role: String,
    pub at: i64,
    pub content: String,
    pub given: bool,
    pub from_memory: bool,
    pub stopped: bool,
    pub health: bool,
}

/// Every conversation the text cache holds.
pub(crate) fn cached_conversations(app: &AppHandle) -> Result<Vec<CachedConv>, String> {
    let key = data_key(app)?;
    let cache = open_cache(app)?;
    let mut last: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    {
        let mut st = cache.prepare("SELECT k, max(seq) FROM entries GROUP BY k").map_err(|e| e.to_string())?;
        for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).map_err(|e| e.to_string())?.flatten() {
            last.insert(row.0, row.1);
        }
    }
    let mut st = cache.prepare("SELECT k, meta_enc, touched FROM convs").map_err(|e| e.to_string())?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?, r.get::<_, i64>(2)?))).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (k, blob, touched) in rows.flatten() {
        let Ok(m) = dec(&key, &blob).and_then(|p| serde_json::from_slice::<ConvMeta>(&p).map_err(|e| e.to_string())) else { continue };
        out.push(CachedConv { last_seq: last.get(&k).copied().unwrap_or(-1), k, touched, hash: m.hash, agent_key: m.agent_key, ai_name: m.ai_name, source: m.source, started_at: m.started_at, title: m.title, project: m.project, project_name: m.project_name });
    }
    Ok(out)
}

/// A cached conversation's messages from sequence `from` on, in order.
pub(crate) fn cached_entries(app: &AppHandle, k: &str, from: i64) -> Result<Vec<CachedEntry>, String> {
    let key = data_key(app)?;
    let cache = open_cache(app)?;
    let mut st = cache.prepare("SELECT seq, blob_enc FROM entries WHERE k = ?1 AND seq >= ?2 ORDER BY seq").map_err(|e| e.to_string())?;
    let rows = st.query_map(params![k, from], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (seq, blob) in rows.flatten() {
        let e: EntryText = serde_json::from_slice(&dec(&key, &blob)?).map_err(|e| e.to_string())?;
        out.push(CachedEntry { seq: seq as u32, role: e.role, at: e.at, content: e.content, given: e.given, from_memory: e.from_memory, stopped: e.stopped, health: e.health });
    }
    Ok(out)
}

/// Does any message the cache holds mention these words, together and in
/// this order? Asked of the keyword index (loaded on first use).
pub(crate) fn mentions(app: &AppHandle, phrase: &str) -> Result<bool, String> {
    let words: Vec<String> = phrase.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    if words.is_empty() {
        return Ok(true);
    }
    ensure_index(app)?;
    let guard = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, idx)) = guard.as_ref() else { return Err("the keyword index is not loaded".into()) };
    let found: Option<i64> = idx.query_row("SELECT 1 FROM e WHERE e MATCH ?1 LIMIT 1", params![format!("\"{}\"", words.join(" "))], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    Ok(found.is_some())
}

/// Every word in the keyword index, read once and kept for a while.
/// Listing them walks the whole index (seconds on a long history), so it
/// is never done while a person waits for a reply: the list is made in
/// the background, and until there is one the question "is there a word
/// spelled nearly like this" has no answer.
static WORDS: Mutex<Option<(std::time::Instant, std::sync::Arc<Vec<String>>)>> = Mutex::new(None);
static WORDS_BEING_READ: AtomicBool = AtomicBool::new(false);
/// A list this old is read again after conversations are next read in
/// (in the background; the old one serves meanwhile). A word first used
/// since then is found by `mentions`.
const WORDS_KEPT_FOR: std::time::Duration = std::time::Duration::from_secs(600);

fn read_words(app: &AppHandle) -> Result<Vec<String>, String> {
    ensure_index(app)?;
    let guard = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, idx)) = guard.as_ref() else { return Err("the keyword index is not loaded".into()) };
    idx.execute_batch("CREATE VIRTUAL TABLE IF NOT EXISTS temp.e_terms USING fts5vocab('main', 'e', 'row');").map_err(|e| e.to_string())?;
    let mut st = idx.prepare("SELECT term FROM temp.e_terms WHERE length(term) >= 3").map_err(|e| e.to_string())?;
    let terms = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
    Ok(terms.flatten().collect())
}

/// The list as it is now. It is made when there is none; an old one is
/// made again only when `again_when_old` (asked for after conversations
/// were read in, not when a person has just asked something: making it
/// holds the index, and their search would wait).
fn words(app: &AppHandle, again_when_old: bool) -> Option<std::sync::Arc<Vec<String>>> {
    let held = WORDS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let fresh = held.as_ref().is_some_and(|(at, _)| !again_when_old || at.elapsed() < WORDS_KEPT_FOR);
    if !fresh && !WORDS_BEING_READ.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        std::thread::spawn(move || {
            let began = std::time::Instant::now();
            if let Ok(all) = read_words(&app) {
                log::info!("[search] {} words of the keyword index listed in {} ms", all.len(), began.elapsed().as_millis());
                *WORDS.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::time::Instant::now(), std::sync::Arc::new(all)));
            }
            WORDS_BEING_READ.store(false, Ordering::SeqCst);
        });
    }
    held.map(|(_, w)| w)
}

/// Have the list of words made, if it is not there or is old, without
/// waiting for it.
pub(crate) fn words_soon(app: &AppHandle) {
    let _ = words(app, false);
}

/// Does the cache hold a word spelled nearly like this one (one or two
/// letters apart; one for a four-letter word; none for a shorter one)?
/// An error while the list of words is still being made: nothing can be
/// said yet.
pub(crate) fn has_close_spelling(app: &AppHandle, word: &str) -> Result<bool, String> {
    let word = word.to_lowercase();
    let n = word.chars().count();
    if n < 4 || word.contains(|c: char| !c.is_alphanumeric()) {
        return Ok(false);
    }
    let limit = if n == 4 { 1 } else { 2 };
    let Some(all) = words(app, false) else { return Err("the words of the keyword index are still being listed".into()) };
    Ok(all.iter().any(|term| {
        let len = term.chars().count();
        len + limit >= n && len <= n + limit && *term != word && crate::memory_block::edit_distance(&word, term, limit) <= limit
    }))
}

/// The row key of a conversation, from its record id.
pub(crate) fn row_key(app: &AppHandle, hash: &str) -> Result<String, String> {
    Ok(keyed(&data_key(app)?, hash))
}

/// Read one agent's conversations into the cache now and wait for it. One
/// read at a time: `false` when another is running (ask again later).
pub(crate) async fn read_agent(app: &AppHandle, agent_key: &str) -> Result<bool, String> {
    if BUILDING.swap(true, Ordering::SeqCst) {
        return Ok(false);
    }
    CANCEL.store(false, Ordering::SeqCst);
    let r = build(app, agent_key).await;
    BUILDING.store(false, Ordering::SeqCst);
    r.map(|_| true)
}

/// When the cache last read this conversation (the records' last-active
/// stamp at that moment); 0 when unknown. `k` = the keyed row key.
/// How many messages of a conversation this device holds the words of.
fn cached_entries_count(app: &AppHandle, k: &str) -> i64 {
    open_cache(app)
        .ok()
        .and_then(|c| c.query_row("SELECT count(*) FROM entries WHERE k = ?1", params![k], |r| r.get::<_, i64>(0)).ok())
        .unwrap_or(0)
}

fn cached_touch(app: &AppHandle, k: &str) -> i64 {
    open_cache(app)
        .ok()
        .and_then(|c| c.query_row("SELECT touched FROM convs WHERE k = ?1", params![k], |r| r.get::<_, i64>(0)).ok())
        .unwrap_or(0)
}

fn store_conversation(
    app: &AppHandle,
    key: &[u8; 32],
    hash: &str,
    meta: &ConvMeta,
    entries: impl Iterator<Item = (u32, EntryText)>,
    touched: i64,
) -> Result<(), String> {
    let k = keyed(key, hash);
    let mut cache = open_cache(app)?;
    let tx = cache.transaction().map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM entries WHERE k = ?1", params![k]).map_err(|e| e.to_string())?;
    let mut n = 0i64;
    let mut for_index: Vec<(u32, EntryText)> = Vec::new();
    for (seq, e) in entries {
        if e.content.trim().is_empty() {
            continue;
        }
        let blob = enc(key, &serde_json::to_vec(&e).map_err(|e| e.to_string())?)?;
        tx.execute("INSERT OR REPLACE INTO entries (k, seq, blob_enc) VALUES (?1, ?2, ?3)", params![k, seq, blob]).map_err(|e| e.to_string())?;
        n += 1;
        for_index.push((seq, e));
    }
    let meta_blob = enc(key, &serde_json::to_vec(meta).map_err(|e| e.to_string())?)?;
    tx.execute(
        "INSERT OR REPLACE INTO convs (k, entries, meta_enc, touched) VALUES (?1, ?2, ?3, ?4)",
        params![k, n, meta_blob, touched],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    // The loaded index follows the cache.
    let guard = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, idx)) = guard.as_ref() {
        idx.execute("DELETE FROM e WHERE hash = ?1", params![hash]).map_err(|e| e.to_string())?;
        for (seq, e) in &for_index {
            index_insert(idx, hash, *seq, e, meta)?;
        }
    }
    Ok(())
}

/// A turn just recorded: into the cache (when the conversation is known to
/// it) and the loaded index, so search sees it without a rebuild.
#[allow(clippy::too_many_arguments)]
pub fn note_recorded(app: &AppHandle, hash: &str, seq: u32, role: &str, content: &str, at: i64, given: bool, from_memory: bool, stopped: bool, health: bool) {
    if content.trim().is_empty() {
        return;
    }
    let Ok(key) = data_key(app) else { return };
    let Ok(cache) = open_cache(app) else { return };
    let k = keyed(&key, hash);
    let meta: Option<ConvMeta> = cache
        .query_row("SELECT meta_enc FROM convs WHERE k = ?1", params![k], |r| r.get::<_, Vec<u8>>(0))
        .optional()
        .ok()
        .flatten()
        .and_then(|b| dec(&key, &b).ok())
        .and_then(|p| serde_json::from_slice(&p).ok());
    let Some(meta) = meta else { return }; // not read yet: the next build takes it whole
    let e = EntryText { role: role.to_string(), at, content: content.to_string(), given, from_memory, stopped, health };
    let Ok(plain) = serde_json::to_vec(&e) else { return };
    let Ok(blob) = enc(&key, &plain) else { return };
    let _ = cache.execute("INSERT OR REPLACE INTO entries (k, seq, blob_enc) VALUES (?1, ?2, ?3)", params![k, seq, blob]);
    let _ = cache.execute("UPDATE convs SET entries = entries + 1, touched = ?2 WHERE k = ?1", params![k, at]);
    // A conversation read to its end stays read to its end: the next read
    // by page starts after this message, which was written just now.
    let _ = cache.execute("UPDATE reads SET after = ?2 WHERE k = ?1 AND whole = 1", params![k, now_micros()]);
    let guard = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, idx)) = guard.as_ref() {
        let _ = index_insert(idx, hash, seq, &e, &meta);
    }
}

/// A conversation this computer is about to write itself (an import): known
/// to the cache from its first message, so each one goes in as it is
/// recorded and the conversation never has to be read back.
pub(crate) fn note_started(app: &AppHandle, c: &crate::commands_holochain::ConversationInfo) {
    let Ok(key) = data_key(app) else { return };
    let Ok(cache) = open_cache(app) else { return };
    let k = keyed(&key, &c.hash);
    let Ok(blob) = serde_json::to_vec(&meta_of(c)).map_err(|e| e.to_string()).and_then(|m| enc(&key, &m)) else { return };
    let _ = cache.execute("INSERT OR IGNORE INTO convs (k, entries, meta_enc, touched) VALUES (?1, 0, ?2, ?3)", params![k, blob, c.started_at]);
    let _ = cache.execute("INSERT OR IGNORE INTO reads (k, after, whole, listed) VALUES (?1, ?2, 1, 0)", params![k, now_micros()]);
}

fn now_micros() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros() as i64).unwrap_or(0)
}

fn meta_of(c: &crate::commands_holochain::ConversationInfo) -> ConvMeta {
    ConvMeta {
        hash: c.hash.clone(),
        agent_key: c.agent_key.clone(),
        ai_id: c.ai_personality_id.clone(),
        ai_name: c.ai_personality_name.clone(),
        title: c.title.clone(),
        source: c.source.clone(),
        started_at: c.started_at,
        project: c.project.clone(),
        project_name: c.project_name.clone(),
    }
}

fn entry_text(e: &crate::commands_holochain::TranscriptEntryInfo) -> EntryText {
    EntryText {
        role: e.role.clone(),
        at: e.timestamp,
        content: e.content.clone(),
        given: e.given.as_ref().is_some_and(crate::memory_block::GivenRecord::gave_exchanges),
        from_memory: e.given.as_ref().is_some_and(crate::memory_block::GivenRecord::gave_anything),
        stopped: e.stopped == Some(true),
        health: crate::memory_health::marked(e.health, e.routing_reason.as_deref()),
    }
}

// ------------------------------------------------- reading a page at a time
//
// A conversation is read from the records 500 messages at a time. One too
// long to read in one go (an imported session of many thousand messages)
// is read across as many calls as it takes: each page is kept as it comes,
// with the place the next one starts, so a read that is stopped (the app
// closed, the conductor busy) carries on from there and never starts over.

/// Where the read of a conversation has got to.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    /// The next page starts after this moment (None: at the first message).
    after: Option<i64>,
    /// The read reached the conversation's end.
    whole: bool,
    /// Messages the conversation listed at the last page read.
    listed: u32,
}

fn place_of(cache: &Connection, k: &str) -> Option<Place> {
    cache
        .query_row("SELECT after, whole, listed FROM reads WHERE k = ?1", params![k], |r| {
            Ok(Place { after: r.get::<_, Option<i64>>(0)?, whole: r.get::<_, i64>(1)? != 0, listed: r.get::<_, i64>(2)? as u32 })
        })
        .optional()
        .ok()
        .flatten()
}

fn set_place(cache: &Connection, k: &str, place: Place) -> Result<(), String> {
    cache
        .execute(
            "INSERT OR REPLACE INTO reads (k, after, whole, listed) VALUES (?1, ?2, ?3, ?4)",
            params![k, place.after, place.whole as i64, place.listed],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// One page of a conversation's messages into the cache, with the place the
/// next page starts. `first`: the read starts at the first message, so
/// whatever was held for the conversation goes first (an older read, cut
/// short or made before the place was kept). Returns how many were kept.
fn keep_page(cache: &mut Connection, key: &[u8; 32], k: &str, entries: &[(u32, EntryText)], first: bool, place: Place) -> Result<usize, String> {
    let tx = cache.transaction().map_err(|e| e.to_string())?;
    if first {
        tx.execute("DELETE FROM entries WHERE k = ?1", params![k]).map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM convs WHERE k = ?1", params![k]).map_err(|e| e.to_string())?;
    }
    let mut n = 0usize;
    for (seq, e) in entries {
        if e.content.trim().is_empty() {
            continue;
        }
        let blob = enc(key, &serde_json::to_vec(e).map_err(|e| e.to_string())?)?;
        tx.execute("INSERT OR REPLACE INTO entries (k, seq, blob_enc) VALUES (?1, ?2, ?3)", params![k, seq, blob]).map_err(|e| e.to_string())?;
        n += 1;
    }
    set_place(&tx, k, place)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(n)
}

/// The read reached the end: the conversation is known to the cache, with
/// the count of what is held.
fn keep_whole(cache: &Connection, key: &[u8; 32], k: &str, meta: &ConvMeta, touched: i64) -> Result<(), String> {
    let meta_blob = enc(key, &serde_json::to_vec(meta).map_err(|e| e.to_string())?)?;
    cache
        .execute(
            "INSERT OR REPLACE INTO convs (k, entries, meta_enc, touched) VALUES (?1, (SELECT count(*) FROM entries WHERE k = ?1), ?2, ?3)",
            params![k, meta_blob, touched],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// How much of a conversation's words this computer holds.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct TextState {
    /// Messages held.
    pub held: u32,
    /// All of it is held (as far as the last read knew).
    pub whole: bool,
    /// Messages the conversation listed at the last page read (0: unknown).
    pub listed: u32,
    /// The highest sequence held, -1 when none.
    pub last_seq: i64,
}

fn text_state(cache: &Connection, k: &str) -> TextState {
    let (held, last_seq): (i64, Option<i64>) =
        cache.query_row("SELECT count(*), max(seq) FROM entries WHERE k = ?1", params![k], |r| Ok((r.get(0)?, r.get(1)?))).unwrap_or((0, None));
    let known: bool = cache.query_row("SELECT 1 FROM convs WHERE k = ?1", params![k], |_| Ok(true)).optional().ok().flatten().unwrap_or(false);
    let place = place_of(cache, k);
    TextState {
        held: held as u32,
        // Known with no place kept: read whole before places were.
        whole: known && place.map_or(true, |p| p.whole),
        listed: place.map_or(0, |p| p.listed),
        last_seq: last_seq.unwrap_or(-1),
    }
}

/// One message as the cache holds it, for a conversation opened from it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct TextEntry {
    pub sequence: u32,
    pub role: String,
    pub content: String,
    pub timestamp: i64,
    pub stopped: bool,
}

/// The `limit` messages before sequence `before` (None: the newest), oldest first.
fn text_page(cache: &Connection, key: &[u8; 32], k: &str, before: Option<i64>, limit: u32) -> Result<Vec<TextEntry>, String> {
    let mut st = cache
        .prepare("SELECT seq, blob_enc FROM entries WHERE k = ?1 AND seq < ?2 ORDER BY seq DESC LIMIT ?3")
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map(params![k, before.unwrap_or(i64::MAX), limit], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (seq, blob) in rows.flatten() {
        let e: EntryText = serde_json::from_slice(&dec(key, &blob)?).map_err(|e| e.to_string())?;
        out.push(TextEntry { sequence: seq as u32, role: e.role, content: e.content, timestamp: e.at, stopped: e.stopped });
    }
    out.reverse();
    Ok(out)
}

/// Conversations being read by page right now (by row key): one reader each.
static READING: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn claim(k: &str) -> bool {
    let mut reading = READING.lock().unwrap_or_else(|e| e.into_inner());
    if reading.iter().any(|r| r == k) {
        return false;
    }
    reading.push(k.to_string());
    true
}

fn release(k: &str) {
    READING.lock().unwrap_or_else(|e| e.into_inner()).retain(|r| r != k);
}

/// This AI's conversations are read a page at a time: it lives on the 0.7
/// line alone (with a 0.6 cell the whole read falls back on it).
pub(crate) async fn reads_by_page(app: &AppHandle, agent_key: &str) -> bool {
    let hc: State<'_, Arc<HolochainState>> = app.state();
    let Ok(manager) = hc.get() else { return false };
    !manager.is_provisioned(agent_key).await && crate::conductor::ports(flowsta_hc_lines::Line::V07).is_some()
}

/// How a read by page ended.
#[derive(Debug, PartialEq)]
pub(crate) enum PageRead {
    /// At the conversation's end, with how many messages this read kept.
    Whole(usize),
    /// Asked to stop: it carries on from its place next time.
    Stopped,
    /// Another reader has this conversation.
    Busy,
}

/// Read a conversation into the cache from where the last read stopped, to
/// its end. An error leaves what was read, and its place.
async fn read_by_page(app: &AppHandle, key: &[u8; 32], c: &crate::commands_holochain::ConversationInfo, touched: i64) -> Result<PageRead, String> {
    let k = keyed(key, &c.hash);
    if !claim(&k) {
        return Ok(PageRead::Busy);
    }
    let r = read_by_page_claimed(app, key, c, &k, touched).await;
    release(&k);
    r
}

async fn read_by_page_claimed(app: &AppHandle, key: &[u8; 32], c: &crate::commands_holochain::ConversationInfo, k: &str, touched: i64) -> Result<PageRead, String> {
    let meta = meta_of(c);
    let mut after = place_of(&open_cache(app)?, k).and_then(|p| p.after);
    let from_start = after.is_none();
    let mut first = true;
    let mut kept = 0usize;
    loop {
        if CANCEL.load(Ordering::SeqCst) {
            return Ok(PageRead::Stopped);
        }
        let page = crate::commands_holochain::transcript_page_07(key, &c.agent_key, &c.hash, after, 500).await?;
        let end = page.next.is_none();
        let entries: Vec<(u32, EntryText)> = page.entries.iter().map(|e| (e.sequence, entry_text(e))).collect();
        // At the end the place is the last record's own time: a message
        // written after it is filed after it.
        let next = page.next.or(page.last_written).or(after);
        let place = Place { after: next, whole: end, listed: page.listed };
        if first && from_start && end {
            // All of it in one page: replaced whole, in one step.
            store_conversation(app, key, &c.hash, &meta, entries.into_iter(), touched)?;
            set_place(&open_cache(app)?, k, place)?;
            return Ok(PageRead::Whole(page.entries.len()));
        }
        let mut cache = open_cache(app)?;
        kept += keep_page(&mut cache, key, k, &entries, first && from_start, place)?;
        first = false;
        if end {
            keep_whole(&cache, key, k, &meta, touched)?;
            drop(cache);
            index_again(app, key, k, &meta);
            log::info!("[search] a conversation read by page to its end: {kept} message(s) kept this time, {} listed", page.listed);
            return Ok(PageRead::Whole(kept));
        }
        after = next;
    }
}

/// The loaded index takes a conversation again from what the cache holds.
fn index_again(app: &AppHandle, key: &[u8; 32], k: &str, meta: &ConvMeta) {
    let guard = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, idx)) = guard.as_ref() else { return };
    let Ok(cache) = open_cache(app) else { return };
    let _ = idx.execute("DELETE FROM e WHERE hash = ?1", params![meta.hash]);
    let Ok(mut st) = cache.prepare("SELECT seq, blob_enc FROM entries WHERE k = ?1") else { return };
    let Ok(rows) = st.query_map(params![k], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, Vec<u8>>(1)?))) else { return };
    for (seq, blob) in rows.flatten() {
        if let Some(e) = dec(key, &blob).ok().and_then(|p| serde_json::from_slice::<EntryText>(&p).ok()) {
            let _ = index_insert(idx, &meta.hash, seq, &e, meta);
        }
    }
}

/// A read by page that found nothing new for a conversation another
/// computer says has grown: an older message arrived late, filed before
/// the place kept. Read again from the first message, once.
async fn read_conversation_by_page(app: &AppHandle, key: &[u8; 32], c: &crate::commands_holochain::ConversationInfo, touched: i64, grown: bool) -> Result<PageRead, String> {
    let read = read_by_page(app, key, c, touched).await?;
    if read == PageRead::Whole(0) && grown {
        let k = keyed(key, &c.hash);
        let _ = open_cache(app)?.execute("DELETE FROM reads WHERE k = ?1", params![k]);
        return read_by_page(app, key, c, touched).await;
    }
    Ok(read)
}

// ------------------------------------------------ the newest part, first
//
// The records give a conversation's messages oldest first, from a moment
// on. So the newest part of a long one is found by asking for "everything
// after" a moment and moving that moment until what comes back is a
// screenful: first further and further back from now, then between the
// last moment that gave too little and the one that gave too much.

/// At least this many messages are a part worth opening on.
const NEWEST_ENOUGH: usize = 100;
/// A look asks for this many at most: more than that after the moment, and
/// the moment is too early.
const NEWEST_AT_MOST: u32 = 600;
/// Looks before it settles for the best it has. Messages all written in
/// one short burst long ago take the most: about thirty.
const NEWEST_LOOKS: u32 = 40;

/// The search for the moment the newest part starts after.
#[derive(Debug)]
struct NewestSearch {
    now: i64,
    /// When the conversation's first message was written.
    first: i64,
    /// How far back from now the next widening look goes.
    back: i64,
    /// The latest moment that gave too many.
    too_many: Option<i64>,
    /// The earliest moment that gave too few.
    too_few: Option<i64>,
    looks: u32,
    found: bool,
}

impl NewestSearch {
    fn new(now: i64, first: i64) -> Self {
        NewestSearch { now, first, back: 60_000_000, too_many: None, too_few: None, looks: 0, found: false }
    }

    /// The moment to ask after next; None when the search is over.
    fn look(&self) -> Option<i64> {
        if self.found || self.looks >= NEWEST_LOOKS {
            return None;
        }
        let at = match (self.too_many, self.too_few) {
            // Nothing gave too many yet: further back, down to before the
            // first message (all of it).
            (None, _) => (self.now - self.back).max(self.first - 1),
            (Some(early), late) => {
                let late = late.unwrap_or(self.now);
                // Closer than a millisecond: no moment between them.
                if late - early < 1_000 {
                    return None;
                }
                early + (late - early) / 2
            }
        };
        // Asked before, and it gave too few: that was all of it.
        (self.too_few != Some(at)).then_some(at)
    }

    /// What asking after `at` gave: how many, and whether there were more.
    fn gave(&mut self, at: i64, messages: usize, more: bool) {
        self.looks += 1;
        if more {
            self.too_many = Some(at);
        } else if messages >= NEWEST_ENOUGH || at < self.first {
            // Enough, or every message there is.
            self.found = true;
        } else {
            self.too_few = Some(at);
            if self.too_many.is_none() {
                self.back = self.back.saturating_mul(4);
            }
        }
    }
}

/// The newest messages of a conversation, read from the records without
/// reading the rest: at most `NEWEST_AT_MOST`, oldest first. For a long
/// conversation whose words are not kept on this computer yet, so it can
/// open on them while the rest is read.
#[tauri::command]
pub async fn conversation_newest(app: AppHandle, agent_key: String, conversation_hash: String) -> Result<Vec<TextEntry>, String> {
    let key = data_key(&app)?;
    if !reads_by_page(&app, &agent_key).await {
        return Err("this AI's conversations are read whole".into());
    }
    let t0 = std::time::Instant::now();
    let first = crate::commands_holochain::transcript_page_07(&key, &agent_key, &conversation_hash, None, 1)
        .await?
        .last_written
        .ok_or("the conversation lists no message")?;
    let mut search = NewestSearch::new(now_micros(), first);
    let mut best: Vec<crate::commands_holochain::TranscriptEntryInfo> = Vec::new();
    while let Some(at) = search.look() {
        let page = crate::commands_holochain::transcript_page_07(&key, &agent_key, &conversation_hash, Some(at), NEWEST_AT_MOST).await?;
        let more = page.next.is_some();
        search.gave(at, page.entries.len(), more);
        // Everything after a moment is the conversation's end: the fullest
        // such answer is kept.
        if !more && page.entries.len() > best.len() {
            best = page.entries;
        }
    }
    if best.is_empty() {
        return Err("the newest messages were not found".into());
    }
    best.sort_by(|a, b| a.sequence.cmp(&b.sequence).then(a.timestamp.cmp(&b.timestamp)));
    log::info!("[search] the newest {} message(s) of a long conversation found in {} look(s), {} ms", best.len(), search.looks, t0.elapsed().as_millis());
    Ok(best
        .into_iter()
        .filter(|e| !e.content.trim().is_empty())
        .map(|e| TextEntry { sequence: e.sequence, role: e.role, content: e.content, timestamp: e.timestamp, stopped: e.stopped == Some(true) })
        .collect())
}

/// How much of a conversation's words this computer holds.
#[tauri::command]
pub fn conversation_text_state(app: AppHandle, conversation_hash: String) -> Result<TextState, String> {
    let key = data_key(&app)?;
    Ok(text_state(&open_cache(&app)?, &keyed(&key, &conversation_hash)))
}

/// A part of a conversation from the words kept on this computer: the
/// `limit` messages before sequence `before` (None: its newest), oldest first.
#[tauri::command]
pub fn conversation_text_page(app: AppHandle, conversation_hash: String, before: Option<i64>, limit: u32) -> Result<Vec<TextEntry>, String> {
    let key = data_key(&app)?;
    text_page(&open_cache(&app)?, &key, &keyed(&key, &conversation_hash), before, limit.min(1000))
}

/// Read a conversation's words onto this computer now, from where the last
/// read stopped to its end, and answer how much is held. While another
/// reader has it, waits for that one.
#[tauri::command]
pub async fn conversation_text_fill(app: AppHandle, agent_key: String, conversation_hash: String) -> Result<TextState, String> {
    let key = data_key(&app)?;
    let k = keyed(&key, &conversation_hash);
    if !reads_by_page(&app, &agent_key).await {
        return Err("this AI's conversations are read whole".into());
    }
    let convs = crate::commands_holochain::get_conversations(app.clone(), agent_key.clone(), app.state(), Some(86_400), Some("opening a long conversation".into())).await?;
    let c = convs.into_iter().find(|c| c.hash == conversation_hash).ok_or("the conversation is not listed")?;
    let touched = c.last_active_at.unwrap_or(c.started_at);
    let waiting = std::time::Instant::now();
    loop {
        // A stop asked of the background read is not a stop asked of this one.
        match read_by_page(&app, &key, &c, touched).await? {
            PageRead::Whole(_) => break,
            PageRead::Stopped | PageRead::Busy => {
                if waiting.elapsed() > std::time::Duration::from_secs(1800) {
                    return Err("the read did not finish".into());
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    }
    Ok(text_state(&open_cache(&app)?, &k))
}

/// A conversation deleted from the records leaves the cache and the loaded
/// index at the same moment - a hit must never open a conversation whose
/// records are gone (the deleted ones were found by searching, 2026-09-22).
pub fn forget_conversation(app: &AppHandle, hash: &str) {
    crate::project_changes::forget_conversation(app, hash);
    let Ok(key) = data_key(app) else { return };
    let k = keyed(&key, hash);
    if let Ok(cache) = open_cache(app) {
        let _ = cache.execute("DELETE FROM entries WHERE k = ?1", params![k]);
        let _ = cache.execute("DELETE FROM convs WHERE k = ?1", params![k]);
        let _ = cache.execute("DELETE FROM reads WHERE k = ?1", params![k]);
    }
    let guard = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, idx)) = guard.as_ref() {
        let _ = idx.execute("DELETE FROM e WHERE hash = ?1", params![hash]);
    }
}

/// After a read: whatever the cache holds for this agent that the records
/// no longer list (deleted while the app was closed, or before this
/// existed) goes too.
fn drop_missing(app: &AppHandle, key: &[u8; 32], ais: &std::collections::HashSet<String>, listed: &std::collections::HashSet<String>) -> Result<usize, String> {
    let cache = open_cache(app)?;
    let mut stmt = cache.prepare("SELECT k, meta_enc FROM convs").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))).map_err(|e| e.to_string())?;
    let mut gone = Vec::new();
    for (k, blob) in rows.flatten() {
        let Ok(m) = serde_json::from_slice::<ConvMeta>(&dec(key, &blob)?) else { continue };
        if ais.contains(&m.ai_id) && !listed.contains(&m.hash) {
            gone.push((k, m.hash));
        }
    }
    drop(stmt);
    for (k, hash) in &gone {
        let _ = cache.execute("DELETE FROM entries WHERE k = ?1", params![k]);
        let _ = cache.execute("DELETE FROM convs WHERE k = ?1", params![k]);
        let _ = cache.execute("DELETE FROM reads WHERE k = ?1", params![k]);
        let guard = INDEX.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, idx)) = guard.as_ref() {
            let _ = idx.execute("DELETE FROM e WHERE hash = ?1", params![hash]);
        }
    }
    Ok(gone.len())
}

// ---------------------------------------------------------------- searching

#[derive(Serialize, Clone, Debug)]
pub struct SearchHit {
    pub hash: String,
    pub seq: u32,
    pub role: String,
    pub at: i64,
    pub ai_id: String,
    pub ai_name: String,
    pub title: Option<String>,
    pub source: Option<String>,
    /// The matching stretch, matches wrapped in `\u{1}` … `\u{2}` (the page
    /// turns them into marks; never HTML from here).
    pub snippet: String,
    /// Other matching messages in the same conversation.
    pub more: usize,
}

#[derive(Serialize, Clone, Debug)]
pub struct SearchAnswer {
    pub hits: Vec<SearchHit>,
    /// The cache holds nothing for this agent yet: offer to read.
    pub needs_read: bool,
    pub building: bool,
    /// The records are not answering yet (just after launch): ask again shortly.
    #[serde(default)]
    pub warming: bool,
}

/// What a person typed, as an FTS5 query: each word quoted (no operators
/// leak), the last one a prefix so typing narrows as it goes.
pub fn fts_query(text: &str) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| w.replace('"', ""))
        .filter(|w| !w.is_empty())
        .collect();
    let n = words.len();
    words
        .iter()
        .enumerate()
        .map(|(i, w)| if i + 1 == n && w.chars().count() >= 2 { format!("\"{w}\"*") } else { format!("\"{w}\"") })
        .collect::<Vec<_>>()
        .join(" ")
}

#[tauri::command]
pub fn transcript_search(app: AppHandle, ai_id: String, agent_key: String, query: String, limit: Option<u32>) -> Result<SearchAnswer, String> {
    let q = fts_query(&query);
    let building = BUILDING.load(Ordering::SeqCst);
    if q.is_empty() {
        return Ok(SearchAnswer { hits: vec![], needs_read: false, building, warming: false });
    }
    if data_key(&app).is_err() {
        // The conductor is still starting: not an error, a wait.
        return Ok(SearchAnswer { hits: vec![], needs_read: false, building, warming: true });
    }
    ensure_index(&app)?;
    // The cache is what was read last time. Once a session, per AI, the
    // records are asked what changed since (new or continued conversations
    // read, deleted ones dropped) - in the background, a list call plus a
    // few reads, while the search answers from what is here.
    {
        let mut done = REFRESHED.lock().unwrap_or_else(|e| e.into_inner());
        if !done.iter().any(|a| a == &agent_key) {
            done.push(agent_key.clone());
            let app2 = app.clone();
            let agent = agent_key.clone();
            tauri::async_runtime::spawn(async move {
                let _ = transcript_search_build(app2, agent).await;
            });
        }
    }
    found(&q, Some(&ai_id), limit, building)
}

/// The same search over every AI's conversations at once. `agent_keys` are
/// the AIs' current agents: each is asked, once a session, what changed.
#[tauri::command]
pub fn transcript_search_all(app: AppHandle, agent_keys: Vec<String>, query: String, limit: Option<u32>) -> Result<SearchAnswer, String> {
    let q = fts_query(&query);
    let building = BUILDING.load(Ordering::SeqCst);
    if q.is_empty() {
        return Ok(SearchAnswer { hits: vec![], needs_read: false, building, warming: false });
    }
    if data_key(&app).is_err() {
        return Ok(SearchAnswer { hits: vec![], needs_read: false, building, warming: true });
    }
    ensure_index(&app)?;
    let fresh: Vec<String> = {
        let mut done = REFRESHED.lock().unwrap_or_else(|e| e.into_inner());
        let fresh: Vec<String> = agent_keys.into_iter().filter(|k| !k.is_empty() && !done.iter().any(|a| a == k)).collect();
        done.extend(fresh.iter().cloned());
        fresh
    };
    if !fresh.is_empty() {
        let app2 = app.clone();
        // One after another: a read of the records is one at a time.
        tauri::async_runtime::spawn(async move {
            for agent in fresh {
                let _ = transcript_search_build(app2.clone(), agent).await;
            }
        });
    }
    found(&q, None, limit, building)
}

/// The conversations whose messages match, best first: one AI's, or all.
fn found(q: &str, ai_id: Option<&str>, limit: Option<u32>, building: bool) -> Result<SearchAnswer, String> {
    let guard = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, idx)) = guard.as_ref() else { return Ok(SearchAnswer { hits: vec![], needs_read: true, building, warming: false }) };
    // Nothing read for this AI yet: the index (loaded from the cache) has no row of its.
    // By the AI, not the agent key: an AI's older agent generations hold
    // conversations too, and the drawer lists them all.
    let ai = ai_id.unwrap_or("");
    let known: i64 = idx.query_row("SELECT count(*) FROM e WHERE ?1 = '' OR ai_id = ?1", params![ai], |r| r.get(0)).unwrap_or(0);
    if known == 0 {
        return Ok(SearchAnswer { hits: vec![], needs_read: true, building, warming: false });
    }
    // Best match per conversation, ranked; the count of other matches rides along.
    let mut stmt = idx
        .prepare(
            "SELECT hash, seq, role, at, ai_id, ai_name, title, source,
                    snippet(e, 0, char(1), char(2), ' … ', 18) AS snip,
                    bm25(e) AS score
             FROM e WHERE e MATCH ?1 AND (?2 = '' OR ai_id = ?2)
             ORDER BY score LIMIT 2000",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![q, ai], |r| {
            Ok(SearchHit {
                hash: r.get(0)?,
                seq: r.get(1)?,
                role: r.get(2)?,
                at: r.get(3)?,
                ai_id: r.get(4)?,
                ai_name: r.get(5)?,
                title: r.get(6)?,
                source: r.get(7)?,
                snippet: r.get(8)?,
                more: 0,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut by_conv: Vec<SearchHit> = Vec::new();
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for h in rows.flatten() {
        match seen.get(&h.hash) {
            Some(&i) => by_conv[i].more += 1,
            None => {
                seen.insert(h.hash.clone(), by_conv.len());
                by_conv.push(h);
            }
        }
    }
    by_conv.truncate(limit.unwrap_or(30) as usize);
    Ok(SearchAnswer { hits: by_conv, needs_read: false, building, warming: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(TABLES).unwrap();
        c
    }

    fn said(n: u32) -> Vec<(u32, EntryText)> {
        (0..n).map(|i| (i, EntryText { role: if i % 2 == 0 { "user" } else { "assistant" }.into(), at: 1_000 + i64::from(i), content: format!("message {i}"), given: false, from_memory: false, stopped: false, health: false })).collect()
    }

    fn meta() -> ConvMeta {
        ConvMeta { hash: "h1".into(), agent_key: "a".into(), ai_id: "ai".into(), ai_name: "Reeves".into(), title: None, source: Some("import:claude-code".into()), started_at: 1, project: None, project_name: None }
    }

    #[test]
    fn a_long_conversation_is_kept_a_page_at_a_time_and_is_whole_only_at_its_end() {
        let key = [7u8; 32];
        let mut c = scratch();
        let all = said(1200);
        // The first page: held, with its place, and not yet a conversation
        // the cache knows.
        let kept = keep_page(&mut c, &key, "k", &all[..500], true, Place { after: Some(50), whole: false, listed: 1200 }).unwrap();
        assert_eq!(kept, 500);
        assert_eq!(text_state(&c, "k"), TextState { held: 500, whole: false, listed: 1200, last_seq: 499 });
        assert_eq!(place_of(&c, "k"), Some(Place { after: Some(50), whole: false, listed: 1200 }));
        // Stopped here and started again: the next page goes on from the
        // place, and what was read is still there.
        keep_page(&mut c, &key, "k", &all[500..1000], false, Place { after: Some(90), whole: false, listed: 1200 }).unwrap();
        assert_eq!(text_state(&c, "k").held, 1000);
        keep_page(&mut c, &key, "k", &all[1000..], false, Place { after: Some(120), whole: true, listed: 1200 }).unwrap();
        // Read to its end, but known to the cache only once it is said so.
        assert!(!text_state(&c, "k").whole);
        keep_whole(&c, &key, "k", &meta(), 99).unwrap();
        assert_eq!(text_state(&c, "k"), TextState { held: 1200, whole: true, listed: 1200, last_seq: 1199 });
        let entries: i64 = c.query_row("SELECT entries FROM convs WHERE k = 'k'", [], |r| r.get(0)).unwrap();
        assert_eq!(entries, 1200);
    }

    #[test]
    fn a_read_from_the_first_message_replaces_what_an_older_read_left() {
        let key = [7u8; 32];
        let mut c = scratch();
        let all = said(30);
        keep_page(&mut c, &key, "k", &all, true, Place { after: Some(9), whole: true, listed: 30 }).unwrap();
        keep_whole(&c, &key, "k", &meta(), 5).unwrap();
        keep_page(&mut c, &key, "k", &all[..10], true, Place { after: Some(3), whole: false, listed: 40 }).unwrap();
        assert_eq!(text_state(&c, "k"), TextState { held: 10, whole: false, listed: 40, last_seq: 9 });
        // Another conversation's words are not touched.
        keep_page(&mut c, &key, "other", &all, true, Place { after: None, whole: true, listed: 30 }).unwrap();
        keep_page(&mut c, &key, "k", &all[..5], true, Place { after: Some(1), whole: false, listed: 40 }).unwrap();
        assert_eq!(text_state(&c, "other").held, 30);
    }

    #[test]
    fn a_conversation_kept_before_places_were_is_whole() {
        let key = [7u8; 32];
        let mut c = scratch();
        keep_page(&mut c, &key, "k", &said(4), true, Place { after: None, whole: true, listed: 4 }).unwrap();
        keep_whole(&c, &key, "k", &meta(), 5).unwrap();
        c.execute("DELETE FROM reads WHERE k = 'k'", []).unwrap();
        assert!(text_state(&c, "k").whole);
        // Nothing kept and nothing known: not whole.
        assert_eq!(text_state(&c, "none"), TextState { held: 0, whole: false, listed: 0, last_seq: -1 });
    }

    #[test]
    fn the_newest_part_comes_first_and_earlier_parts_follow_in_order() {
        let key = [7u8; 32];
        let mut c = scratch();
        keep_page(&mut c, &key, "k", &said(1200), true, Place { after: None, whole: true, listed: 1200 }).unwrap();
        let newest = text_page(&c, &key, "k", None, 200).unwrap();
        assert_eq!(newest.len(), 200);
        assert_eq!((newest[0].sequence, newest[199].sequence), (1000, 1199));
        assert_eq!(newest[199].content, "message 1199");
        assert_eq!(newest[0].role, "user");
        // The part before the first one shown, and so on to the start.
        let before = text_page(&c, &key, "k", Some(i64::from(newest[0].sequence)), 200).unwrap();
        assert_eq!((before[0].sequence, before[199].sequence), (800, 999));
        let first = text_page(&c, &key, "k", Some(100), 200).unwrap();
        assert_eq!((first.len(), first[0].sequence, first[99].sequence), (100, 0, 99));
        assert!(text_page(&c, &key, "k", Some(0), 200).unwrap().is_empty());
    }

    #[test]
    fn an_empty_message_is_not_kept_and_a_read_twice_is_kept_once() {
        let key = [7u8; 32];
        let mut c = scratch();
        let mut some = said(6);
        some[2].1.content = "   ".into();
        assert_eq!(keep_page(&mut c, &key, "k", &some, true, Place { after: Some(1), whole: false, listed: 6 }).unwrap(), 5);
        // The last message of a page read again at the start of the next.
        keep_page(&mut c, &key, "k", &some[5..], false, Place { after: Some(2), whole: true, listed: 6 }).unwrap();
        assert_eq!(text_state(&c, "k").held, 5);
    }

    #[test]
    fn a_read_refused_for_length_says_how_long() {
        use crate::commands_holochain::{too_long, TOO_LONG};
        assert_eq!(too_long(&format!("{TOO_LONG}17046")), Some(17046));
        assert_eq!(too_long("no answer within 60 s"), None);
        assert_eq!(too_long(TOO_LONG), None);
    }

    /// Run the search over messages written at `written`, as the records
    /// would answer it. (the moment settled on, how many it gives, looks)
    fn newest_of(written: &[i64], now: i64) -> (Option<usize>, u32) {
        let mut search = NewestSearch::new(now, written[0]);
        let mut best: Option<usize> = None;
        while let Some(at) = search.look() {
            let after = written.iter().filter(|w| **w > at).count();
            let more = after > NEWEST_AT_MOST as usize;
            search.gave(at, after.min(NEWEST_AT_MOST as usize), more);
            if !more && after > best.unwrap_or(0) {
                best = Some(after);
            }
        }
        (best, search.looks)
    }

    #[test]
    fn the_newest_part_of_a_long_conversation_is_found_in_a_few_looks() {
        let hour = 3_600_000_000i64;
        let now = 1_000 * hour;
        // 17,000 messages written over three days, a tenth of a second
        // apart in bursts, ending a moment ago.
        let steady: Vec<i64> = (0..17_000).map(|i| now - 72 * hour + i * (72 * hour / 17_000)).collect();
        let (found, looks) = newest_of(&steady, now);
        assert!(matches!(found, Some(n) if (NEWEST_ENOUGH..=NEWEST_AT_MOST as usize).contains(&n)), "{found:?}");
        assert!(looks <= 12, "{looks}");
        // All of it written within a minute, a month ago.
        let burst: Vec<i64> = (0..17_000).map(|i| now - 720 * hour + i * 3_000).collect();
        let (found, looks) = newest_of(&burst, now);
        assert!(matches!(found, Some(n) if (NEWEST_ENOUGH..=NEWEST_AT_MOST as usize).contains(&n)), "{found:?}");
        assert!(looks <= NEWEST_LOOKS, "{looks}");
    }

    #[test]
    fn a_short_conversation_is_all_its_newest_part() {
        let now = 9_000_000_000_000i64;
        let few: Vec<i64> = (0..40).map(|i| now - 5_000_000_000 + i * 1_000_000).collect();
        assert_eq!(newest_of(&few, now).0, Some(40));
        // One message, written long ago.
        assert_eq!(newest_of(&[5], now).0, Some(1));
    }

    #[test]
    fn messages_written_at_one_moment_end_the_search_with_what_it_has() {
        let now = 9_000_000_000_000i64;
        // 5,000 written at the same microsecond, then 30 a second later:
        // no moment gives a screenful, and the search stops.
        let mut written = vec![now - 10_000_000; 5_000];
        written.extend((0..30).map(|i| now - 9_000_000 + i));
        let (found, looks) = newest_of(&written, now);
        assert_eq!(found, Some(30));
        assert!(looks <= NEWEST_LOOKS);
    }

    #[test]
    fn one_reader_at_a_time_has_a_conversation() {
        assert!(claim("reader-test"));
        assert!(!claim("reader-test"));
        assert!(claim("reader-test-other"));
        release("reader-test");
        assert!(claim("reader-test"));
        release("reader-test");
        release("reader-test-other");
    }

    #[test]
    fn a_typed_query_becomes_a_safe_prefix_match() {
        assert_eq!(fts_query("boat survey"), "\"boat\" \"survey\"*");
        assert_eq!(fts_query("port"), "\"port\"*");
        assert_eq!(fts_query("a"), "\"a\"");
        // operators and quotes never reach the engine as syntax
        assert_eq!(fts_query("NOT \"quote\" OR"), "\"NOT\" \"quote\" \"OR\"*");
        assert_eq!(fts_query("   "), "");
    }

    #[test]
    fn the_index_finds_words_and_marks_them() {
        let idx = fresh_index().unwrap();
        let m = ConvMeta { hash: "h1".into(), agent_key: "a".into(), ai_id: "ai".into(), ai_name: "Reeves".into(), title: Some("Boat".into()), source: None, started_at: 1, project: None, project_name: None };
        index_insert(&idx, "h1", 1, &EntryText { role: "user".into(), at: 1, content: "The survey of the sloop Wren was done at Port Quillon.".into(), given: false, from_memory: false, stopped: false, health: false }, &m).unwrap();
        index_insert(&idx, "h1", 2, &EntryText { role: "assistant".into(), at: 2, content: "Two planks on the starboard side need refastening.".into(), given: false, from_memory: false, stopped: false, health: false }, &m).unwrap();
        index_insert(&idx, "h2", 1, &EntryText { role: "user".into(), at: 3, content: "what colour is the sky".into(), given: false, from_memory: false, stopped: false, health: false }, &m).unwrap();
        let q = fts_query("quill");
        let snip: String = idx
            .query_row("SELECT snippet(e, 0, char(1), char(2), ' … ', 18) FROM e WHERE e MATCH ?1 AND agent_key = 'a'", params![q], |r| r.get(0))
            .unwrap();
        assert!(snip.contains("\u{1}Quillon\u{2}"), "{snip}");
        // diacritics do not matter
        let n: i64 = idx.query_row("SELECT count(*) FROM e WHERE e MATCH ?1", params![fts_query("Quíllon")], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        // another agent sees nothing
        let n: i64 = idx.query_row("SELECT count(*) FROM e WHERE e MATCH ?1 AND agent_key = 'b'", params![fts_query("sloop")], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }
}
