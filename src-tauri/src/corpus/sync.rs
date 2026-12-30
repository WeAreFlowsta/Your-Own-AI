//! Keep a folder in sync with the library.
//!
//! A dropped folder used to be a snapshot: a known path was skipped before
//! the file was even read, so an edited note kept its old passages and a
//! deleted one went on being quoted. A FOLDER here is a root the person
//! asked to keep current. A pass walks it and sorts every file into new /
//! changed / unchanged, and every known document whose file is gone into
//! removed:
//!  - new       -> read, split, embed, stored like any import, granted to
//!                 the folder's AIs;
//!  - changed   -> size or modified time differs AND the content hash
//!                 differs: passages replaced in place (`store_reread`), so
//!                 the document keeps its id, its card, its Mine flag and
//!                 its grants;
//!  - removed   -> the document leaves the library.
//! Identity is the file's path (`path_hash`), as everywhere else in the
//! library. The cheap check (size + modified time) keeps a pass over a large
//! unchanged vault to one `stat` per file.
//!
//! A root that cannot be read (an unplugged drive, a renamed folder) removes
//! NOTHING: absence of the whole folder is not evidence that every note was
//! deleted.

use super::*;
use std::collections::{HashMap, HashSet};

/// One sync pass at a time, across all folders.
static SYNC_CANCEL: AtomicBool = AtomicBool::new(false);
/// The run under way is the timer's (nobody waiting on it): it also stops
/// when the machine check says the computer is busy (machine.rs).
static SYNC_AUTOMATIC: AtomicBool = AtomicBool::new(false);
const SYNC_JOB: &str = "folder indexing";

/// Stop at this file? The person's Stop always; an automatic run also when
/// the computer got busy (the next run picks up where this one stopped:
/// unchanged files are skipped).
fn stop_now() -> bool {
    SYNC_CANCEL.load(Ordering::SeqCst) || (SYNC_AUTOMATIC.load(Ordering::SeqCst) && !crate::machine::may_run(crate::machine::Work::Heavy, SYNC_JOB))
}

/// Columns and the table a synced folder needs. Safe to run on every open.
pub(super) fn ensure_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS folders (
           folder_id TEXT PRIMARY KEY,
           path_hash TEXT NOT NULL UNIQUE,
           added_at INTEGER NOT NULL,
           last_scan_at INTEGER,
           meta_enc BLOB NOT NULL
         );",
    )
    .map_err(|e| format!("corpus folders schema: {e}"))?;
    let have: HashSet<String> = {
        let mut stmt = conn.prepare("PRAGMA table_info(documents)").map_err(|e| e.to_string())?;
        let cols = stmt.query_map([], |r| r.get::<_, String>(1)).map_err(|e| e.to_string())?;
        cols.flatten().collect()
    };
    for (col, ty) in [
        ("folder_id", "TEXT"),
        ("content_hash", "TEXT"),
        ("mtime", "INTEGER"),
        // How the document came in: "given" (the person's own hand), "folder"
        // (found by a synced folder), NULL = before this was kept (treated as
        // given: the careful reading).
        ("origin", "TEXT"),
        // Set while the file cannot be found. NEVER inferred from anything
        // else - an offline document still has its text.
        ("offline_since", "INTEGER"),
        // Set while the file is a cloud placeholder (named here, stored elsewhere).
        ("online_only", "INTEGER"),
        ("reread_at", "INTEGER"),
        // The device a record came from when its file was never added here:
        // listed so the person knows the document exists and where. Cleared
        // when this machine reads the file.
        ("held_on", "TEXT"),
    ] {
        if !have.contains(col) {
            conn.execute(&format!("ALTER TABLE documents ADD COLUMN {col} {ty}"), [])
                .map_err(|e| format!("corpus schema ({col}): {e}"))?;
        }
    }
    conn.execute_batch("CREATE INDEX IF NOT EXISTS documents_folder ON documents(folder_id);")
        .map_err(|e| e.to_string())
}

/// Encrypted per folder: where it is and who reads it.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct FolderMeta {
    pub path: String,
    /// AIs that are given every document found in the folder.
    pub ai_ids: Vec<String>,
    /// "logseq" | "obsidian" | None - only names the notes app for the UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// A name to show in place of the folder's own, for a folder whose
    /// own name says nothing (another program's notes for a project).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct FolderRecord {
    pub folder_id: String,
    pub added_at: i64,
    pub last_scan_at: Option<i64>,
    pub documents: i64,
    pub meta: FolderMeta,
    /// False when the folder cannot be read right now (drive away, renamed).
    pub reachable: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct SyncReport {
    pub folder_id: String,
    pub folder: String,
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub failed: Vec<ImportFailure>,
    /// Files that are online only (kept in a cloud): not read, not removed.
    pub online_only: usize,
    /// Kept for older readers of the report; the folder pass no longer marks
    /// anything offline (a file gone from a synced folder is removed).
    #[serde(default)]
    pub offline: usize,
    #[serde(default)]
    pub still_offline: usize,
    /// Offline documents whose file turned up in this folder (same words):
    /// pointed at it, not added again.
    #[serde(default)]
    pub relinked: usize,
    /// The folder could not be read: nothing was changed.
    pub unreachable: bool,
    pub cancelled: bool,
}

// ---------------------------------------------------------------- the plan

/// A file found in the folder.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Seen {
    pub path: String,
    pub size: i64,
    pub mtime: i64,
}

/// A document the library already holds for this folder.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Known {
    pub doc_id: String,
    pub path_hash: String,
    pub size: i64,
    pub mtime: Option<i64>,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Plan {
    /// Indexes into `seen`: files the library does not hold.
    pub add: Vec<usize>,
    /// (index into `seen`, doc_id): size or modified time differs - look at
    /// the content before deciding.
    pub look: Vec<(usize, String)>,
    pub unchanged: usize,
    /// Documents whose file is gone.
    pub remove: Vec<String>,
}

/// Sort a walk against what the library holds. Pure: no disk, no database.
pub(super) fn plan(seen: &[Seen], known: &[Known]) -> Plan {
    let by_hash: HashMap<&str, &Known> = known.iter().map(|k| (k.path_hash.as_str(), k)).collect();
    let mut out = Plan::default();
    let mut present: HashSet<&str> = HashSet::new();
    for (i, s) in seen.iter().enumerate() {
        let h = path_hash(&s.path);
        match by_hash.get(h.as_str()) {
            None => out.add.push(i),
            Some(k) => {
                present.insert(k.doc_id.as_str());
                if k.size == s.size && k.mtime == Some(s.mtime) {
                    out.unchanged += 1;
                } else {
                    out.look.push((i, k.doc_id.clone()));
                }
            }
        }
    }
    // New files, the most recently edited first: on a slow machine a large
    // folder takes hours, and the notes a person is working in are the ones
    // they ask about. Old ones fill in behind.
    out.add.sort_by(|a, b| seen[*b].mtime.cmp(&seen[*a].mtime).then_with(|| seen[*a].path.cmp(&seen[*b].path)));
    out.remove = known.iter().filter(|k| !present.contains(k.doc_id.as_str())).map(|k| k.doc_id.clone()).collect();
    out
}

/// Folders inside a notes vault that hold copies, not notes: Logseq keeps a
/// timestamped copy of every edited page under `logseq/bak` and
/// `logseq/version-files`. (Dot-folders - `.obsidian`, `.trash`,
/// `logseq/.recycle` - are already skipped by the walk.)
pub(super) fn is_vault_noise(root: &Path, file: &Path) -> bool {
    let Ok(rel) = file.strip_prefix(root) else { return false };
    let parts: Vec<&str> = rel.components().filter_map(|c| c.as_os_str().to_str()).collect();
    parts.windows(2).any(|w| w[0] == "logseq" && (w[1] == "bak" || w[1] == "version-files"))
}

/// The hash a changed file is compared by. Keyed with the person's data key,
/// so the column cannot be used to test whether a known file is present.
fn content_hash(key: &[u8; 32], bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(key);
    h.update(bytes);
    hex::encode(h.finalize())
}

/// The file's identity (BLAKE3, streamed - a document has no size limit)
/// and the keyed value kept in the plain column, from ONE pass over the
/// file. None = the file is not fully on this computer right now.
fn identify(key: &[u8; 32], path: &Path) -> Result<Option<(String, String)>, String> {
    Ok(links::content_id(path)?.map(|id| {
        let keyed = content_hash(key, id.as_bytes());
        (id, keyed)
    }))
}

fn stat(path: &Path) -> Option<(i64, i64)> {
    let m = std::fs::metadata(path).ok()?;
    let mtime = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((m.len() as i64, mtime))
}

// ---------------------------------------------------------------- folders

fn new_folder_id() -> String {
    format!("f{}", &new_doc_id()[1..])
}

fn read_folder(key: &[u8; 32], blob: &[u8]) -> Option<FolderMeta> {
    serde_json::from_slice(&dec(key, blob).ok()?).ok()
}

fn list_folders(conn: &Connection, key: &[u8; 32]) -> Result<Vec<FolderRecord>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT f.folder_id, f.added_at, f.last_scan_at, f.meta_enc,
                    (SELECT COUNT(*) FROM documents d WHERE d.folder_id = f.folder_id)
             FROM folders f ORDER BY f.added_at",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Vec<u8>>(3)?, r.get::<_, i64>(4)?)))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (folder_id, added_at, last_scan_at, blob, documents) in rows.flatten() {
        let Some(meta) = read_folder(key, &blob) else { continue };
        let reachable = Path::new(&meta.path).is_dir();
        out.push(FolderRecord { folder_id, added_at, last_scan_at, documents, meta, reachable });
    }
    Ok(out)
}

/// Register a folder for an AI (or add the AI to a folder already kept).
pub(super) fn add_folder(conn: &Connection, key: &[u8; 32], path: &str, ai_id: &str, kind: Option<String>) -> Result<String, String> {
    let ph = path_hash(path);
    let existing: Option<(String, Vec<u8>)> = conn
        .query_row("SELECT folder_id, meta_enc FROM folders WHERE path_hash = ?1", params![ph], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some((folder_id, blob)) = existing {
        let mut meta = read_folder(key, &blob).unwrap_or(FolderMeta { path: path.to_string(), ..Default::default() });
        if !meta.ai_ids.iter().any(|a| a == ai_id) {
            meta.ai_ids.push(ai_id.to_string());
        }
        if kind.is_some() {
            meta.kind = kind;
        }
        let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
        conn.execute("UPDATE folders SET meta_enc = ?2 WHERE folder_id = ?1", params![folder_id, enc(key, &json)?])
            .map_err(|e| e.to_string())?;
        return Ok(folder_id);
    }
    let folder_id = new_folder_id();
    let meta = FolderMeta { path: path.to_string(), ai_ids: vec![ai_id.to_string()], kind, label: None };
    let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO folders (folder_id, path_hash, added_at, meta_enc) VALUES (?1, ?2, ?3, ?4)",
        params![folder_id, ph, now_secs(), enc(key, &json)?],
    )
    .map_err(|e| e.to_string())?;
    Ok(folder_id)
}

/// Keep a folder in sync for an AI on the app's own account, under a name
/// to show (another program's notes for a project, `tool_memory`). The
/// same folder asked for again only gains the AI and the name.
pub(crate) fn keep_folder_named(app: &AppHandle, key: &[u8; 32], path: &str, ai_id: &str, label: &str) -> Result<String, String> {
    if !Path::new(path).is_dir() {
        return Err("that folder is not on this computer".into());
    }
    let conn = open(app)?;
    let folder_id = add_folder(&conn, key, path, ai_id, None)?;
    let blob: Vec<u8> = conn.query_row("SELECT meta_enc FROM folders WHERE folder_id = ?1", params![folder_id], |r| r.get(0)).map_err(|e| e.to_string())?;
    let mut meta = read_folder(key, &blob).ok_or("the folder's record could not be read")?;
    if meta.label.as_deref() != Some(label) {
        meta.label = Some(label.to_string());
        let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
        conn.execute("UPDATE folders SET meta_enc = ?2 WHERE folder_id = ?1", params![folder_id, enc(key, &json)?]).map_err(|e| e.to_string())?;
    }
    Ok(folder_id)
}

/// Documents the library holds for a folder: the ones tagged with it, plus
/// any dropped earlier from inside it (adopted now, so a folder dropped
/// before it was kept in sync does not become a second copy of itself).
fn known_for(conn: &Connection, folder_id: &str, seen: &[Seen]) -> Result<Vec<Known>, String> {
    for s in seen {
        conn.execute(
            "UPDATE documents SET folder_id = ?1 WHERE path_hash = ?2 AND folder_id IS NULL",
            params![folder_id, path_hash(&s.path)],
        )
        .map_err(|e| e.to_string())?;
    }
    let mut stmt = conn
        .prepare("SELECT doc_id, path_hash, byte_size, mtime FROM documents WHERE folder_id = ?1 AND path_hash IS NOT NULL")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![folder_id], |r| Ok(Known { doc_id: r.get(0)?, path_hash: r.get(1)?, size: r.get(2)?, mtime: r.get(3)? }))
        .map_err(|e| e.to_string())?;
    Ok(rows.flatten().collect())
}

/// Record how a document came in, and what its file looked like then, so the
/// later check can tell "unchanged" from "changed" without reading it.
pub(super) fn mark_origin(conn: &Connection, doc_id: &str, origin: &str, path: &Path) -> Result<(), String> {
    let (size, mtime) = match links::file_state(path) {
        links::FileState::Present { size, mtime } => (Some(size), Some(mtime)),
        _ => (None, None),
    };
    conn.execute(
        "UPDATE documents SET origin = ?2, mtime = COALESCE(?3, mtime), byte_size = COALESCE(?4, byte_size) WHERE doc_id = ?1",
        params![doc_id, origin, mtime, size],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

fn stamp(conn: &Connection, doc_id: &str, folder_id: &str, size: i64, mtime: i64, hash: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE documents SET folder_id = ?2, byte_size = ?3, mtime = ?4, content_hash = ?5 WHERE doc_id = ?1",
        params![doc_id, folder_id, size, mtime, hash],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- a pass

/// Read, split and embed one file. Err = why it could not be taken in.
async fn read_and_embed(
    app: &AppHandle,
    llm_state: &State<'_, crate::llm::LLMState>,
    path: &Path,
) -> Result<(Vec<String>, Vec<Vec<f32>>), String> {
    let text = extract_text_safe(path)?;
    let passages = chunk_text(&text, PASSAGE_CHARS);
    if passages.is_empty() {
        return Err("no readable text (a scanned PDF or an empty file)".into());
    }
    let mut vectors: Vec<Vec<f32>> = Vec::with_capacity(passages.len());
    for batch in passages.chunks(EMBED_BATCH) {
        if stop_now() {
            return Err("stopped".into());
        }
        let v = crate::llm::embed_texts(app.clone(), llm_state.clone(), batch.to_vec(), EMBEDDING_MODEL_FILE.to_string())
            .await
            .map_err(|e| format!("embedding: {e}"))?;
        vectors.extend(v);
    }
    if vectors.len() != passages.len() {
        return Err("embedding returned fewer pieces than were sent".into());
    }
    Ok((passages, vectors))
}

async fn sync_one(
    app: &AppHandle,
    llm_state: &State<'_, crate::llm::LLMState>,
    key: &[u8; 32],
    folder: &FolderRecord,
) -> Result<SyncReport, String> {
    let mut report = SyncReport { folder_id: folder.folder_id.clone(), folder: folder.meta.path.clone(), ..Default::default() };
    let root = PathBuf::from(&folder.meta.path);
    if !root.is_dir() || std::fs::read_dir(&root).is_err() {
        report.unreachable = true;
        return Ok(report);
    }
    let found = walk_found(&[folder.meta.path.clone()]);
    let seen: Vec<Seen> = found
        .files
        .into_iter()
        .filter(|p| !is_vault_noise(&root, p))
        .filter_map(|p| stat(&p).map(|(size, mtime)| Seen { path: p.to_string_lossy().to_string(), size, mtime }))
        .collect();
    // Named here, stored in a cloud: never read, and - the point - never
    // taken for deleted. A document the library already holds keeps its text.
    let cloud: HashSet<String> = found
        .online_only
        .iter()
        .filter(|p| !is_vault_noise(&root, p))
        .map(|p| path_hash(&p.to_string_lossy()))
        .collect();
    report.online_only = cloud.len();
    let known_places = links::known_folders(app);
    let mut conn = open(app)?;
    let known = known_for(&conn, &folder.folder_id, &seen)?;
    let mut plan = plan(&seen, &known);
    plan.remove.retain(|doc_id| {
        let is_cloud = known.iter().any(|k| &k.doc_id == doc_id && cloud.contains(&k.path_hash));
        if is_cloud {
            let _ = conn.execute("UPDATE documents SET online_only = 1, offline_since = NULL WHERE doc_id = ?1", params![doc_id]);
        }
        !is_cloud
    });
    report.unchanged = plan.unchanged;
    let total = plan.add.len() + plan.look.len();
    let ai_label = folder.meta.ai_ids.first().cloned().unwrap_or_default();
    let mut done = 0usize;
    let progress = |phase: &'static str, file: &str, done: usize, added: usize, failed: usize| {
        emit_progress(app, &Progress { phase, file: file.to_string(), done, total, added, failed, pieces_done: 0, pieces_total: 0, ai_id: ai_label.clone() });
    };

    // Changed files first: a person who just edited a note asks about it next.
    for (i, doc_id) in &plan.look {
        if stop_now() {
            report.cancelled = true;
            break;
        }
        let s = &seen[*i];
        let path = Path::new(&s.path);
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("document").to_string();
        progress("reading", &name, done, report.added, report.failed.len());
        done += 1;
        let (content_id, hash) = match identify(key, path) {
            Ok(Some(pair)) => pair,
            Ok(None) => {
                // Went online only between the walk and now: leave it be.
                report.online_only += 1;
                continue;
            }
            Err(_) => {
                report.failed.push(ImportFailure { file: name, reason: "could not be read".into() });
                continue;
            }
        };
        let stored: Option<String> = conn
            .query_row("SELECT content_hash FROM documents WHERE doc_id = ?1", params![doc_id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?
            .flatten();
        // Touched but not changed - or a document from before folders kept a
        // hash, whose size still matches: note the hash and move on.
        let same_size = known.iter().any(|k| &k.doc_id == doc_id && k.size == s.size);
        if stored.as_deref() == Some(hash.as_str()) || (stored.is_none() && same_size) {
            stamp(&conn, doc_id, &folder.folder_id, s.size, s.mtime, &hash)?;
            report.unchanged += 1;
            continue;
        }
        progress("embedding", &name, done, report.added, report.failed.len());
        match read_and_embed(app, llm_state, path).await {
            Ok((passages, vectors)) => {
                let mut meta = document_meta(&conn, key, doc_id)?.unwrap_or_else(|| DocMeta { filename: name.clone(), ..Default::default() });
                // The words changed, so what was written ABOUT them is stale:
                // the card is written again from the new text. (Mine, author
                // and title are about the document, not its wording - kept.)
                meta.summary = None;
                meta.content_id = Some(content_id.clone());
                meta.anchor = links::anchor_among(path, &known_places);
                store_reread(&mut conn, key, doc_id, meta, &s.path, s.size, &passages, &vectors)?;
                stamp(&conn, doc_id, &folder.folder_id, s.size, s.mtime, &hash)?;
                conn.execute("UPDATE documents SET reread_at = ?2 WHERE doc_id = ?1", params![doc_id, now_secs()]).map_err(|e| e.to_string())?;
                report.updated += 1;
            }
            Err(e) if e == "stopped" => {
                report.cancelled = true;
                break;
            }
            Err(e) => report.failed.push(ImportFailure { file: name, reason: e }),
        }
    }

    // Records that came back from a backup without their text: a file of the
    // folder that matches one fills THAT record (its card, Mine flag and
    // grants kept) instead of becoming a second document beside it.
    let mut waiting = waiting_records(&conn, key)?;
    let mut known_words = by_content_id(&conn, key)?;

    if !report.cancelled {
        for i in &plan.add {
            if stop_now() {
                report.cancelled = true;
                break;
            }
            let s = &seen[*i];
            let path = Path::new(&s.path);
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("document").to_string();
            progress("embedding", &name, done, report.added, report.failed.len());
            done += 1;
            let Ok(Some((content_id, hash))) = identify(key, path) else {
                report.online_only += 1;
                continue;
            };
            // The same words as a document whose own file is gone: it moved
            // here. Point that document at the file (its words, card, grants
            // and history stay) - nothing is read again.
            let moved = known_words.get(&content_id).filter(|(_, old)| {
                old.as_deref().map(|p| p != s.path.as_str() && links::file_state(Path::new(p)) == links::FileState::Missing).unwrap_or(true)
            }).map(|(id, _)| id.clone());
            if let Some(doc_id) = moved {
                known_words.remove(&content_id);
                if let Some(mut meta) = document_meta(&conn, key, &doc_id)? {
                    meta.path = Some(s.path.clone());
                    meta.filename = name.clone();
                    meta.anchor = links::anchor_among(path, &known_places);
                    let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
                    conn.execute(
                        "UPDATE documents SET path_hash = ?2, meta_enc = ?3, offline_since = NULL, online_only = NULL, origin = 'folder' WHERE doc_id = ?1",
                        params![doc_id, path_hash(&s.path), enc(key, &json)?],
                    )
                    .map_err(|e| e.to_string())?;
                    stamp(&conn, &doc_id, &folder.folder_id, s.size, s.mtime, &hash)?;
                    for ai in &folder.meta.ai_ids {
                        conn.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![doc_id, ai])
                            .map_err(|e| e.to_string())?;
                    }
                    report.relinked += 1;
                    continue;
                }
            }
            match read_and_embed(app, llm_state, path).await {
                Ok((passages, vectors)) => {
                    if let Some(w) = match_waiting(&waiting, &name, s.size) {
                        let (doc_id, _, meta) = waiting.remove(w);
                        store_reread(&mut conn, key, &doc_id, meta, &s.path, s.size, &passages, &vectors)?;
                        stamp(&conn, &doc_id, &folder.folder_id, s.size, s.mtime, &hash)?;
                        report.updated += 1;
                        continue;
                    }
                    let info = doc_info(path);
                    let meta = DocMeta {
                        filename: name.clone(),
                        path: Some(s.path.clone()),
                        author: info.author,
                        title: info.title,
                        content_id: Some(content_id.clone()),
                        anchor: links::anchor_among(path, &known_places),
                        ..Default::default()
                    };
                    let first = folder.meta.ai_ids.first().cloned().unwrap_or_default();
                    match insert_document(&mut conn, key, &meta, s.size, &passages, &vectors, &first) {
                        Ok(rec) => {
                            for ai in folder.meta.ai_ids.iter().skip(1) {
                                conn.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![rec.doc_id, ai])
                                    .map_err(|e| e.to_string())?;
                            }
                            stamp(&conn, &rec.doc_id, &folder.folder_id, s.size, s.mtime, &hash)?;
                            conn.execute("UPDATE documents SET origin = 'folder' WHERE doc_id = ?1", params![rec.doc_id]).map_err(|e| e.to_string())?;
                            report.added += 1;
                        }
                        Err(e) => report.failed.push(ImportFailure { file: name, reason: e }),
                    }
                }
                Err(e) if e == "stopped" => {
                    report.cancelled = true;
                    break;
                }
                Err(e) => report.failed.push(ImportFailure { file: name, reason: e }),
            }
        }
    }

    // A file that is gone takes its document with it - but never on a pass
    // that was stopped part way, and never when the walk came back empty
    // for a folder that held documents (a vault mid-move looks like that).
    if !report.cancelled && !(seen.is_empty() && !known.is_empty()) {
        for doc_id in &plan.remove {
            retire(&conn, doc_id)?;
            report.removed += 1;
        }
    }
    for s in &seen {
        conn.execute(
            "UPDATE documents SET offline_since = NULL, online_only = NULL WHERE path_hash = ?1 AND (offline_since IS NOT NULL OR online_only IS NOT NULL)",
            params![path_hash(&s.path)],
        )
        .map_err(|e| e.to_string())?;
    }
    conn.execute("UPDATE folders SET last_scan_at = ?2 WHERE folder_id = ?1", params![folder.folder_id, now_secs()])
        .map_err(|e| e.to_string())?;
    if report.added + report.updated + report.removed > 0 {
        cache_invalidate();
    }
    progress("done", "", total, report.added, report.failed.len());
    log::info!(
        "[corpus] folder sync {}{}: {} new, {} changed, {} gone, {} offline, {} online only, {} unchanged, {} failed{}",
        folder.folder_id,
        // The half-hour timer's look (it waits for the machine check) or one
        // the person started (Check now, a documents screen, the app back in
        // front), which does not wait.
        if SYNC_AUTOMATIC.load(Ordering::SeqCst) { " (timer)" } else { "" },
        report.added,
        report.updated,
        report.removed,
        report.offline,
        report.online_only,
        report.unchanged,
        report.failed.len(),
        if report.cancelled { " (stopped)" } else { "" }
    );
    Ok(report)
}

/// A synced folder's file is gone. True = the document was removed; false =
/// it was kept and marked offline.
///
/// Only a note the FOLDER found leaves when the person deletes it. A document
/// given by the person's own hand - or one from before origins were kept,
/// the careful reading - is never removed without them: it keeps its text,
/// goes on answering, and waits to be relinked or removed.
/// A file gone from a synced folder takes its document with it, whatever
/// the document's origin: inside a synced folder the folder decides, and a
/// deletion there is a deletion (a note deleted in Obsidian sat "still
/// waiting for its file" on every check for two days because the folder
/// had ADOPTED it after a hand drop). Outside a synced folder nothing is
/// ever removed for the person - that is `check_linked`, which only marks
/// offline. The callers' guards stay: never on a pass stopped part way,
/// never when a folder's walk came back empty (a vault mid-move).
pub(super) fn retire(conn: &Connection, doc_id: &str) -> Result<(), String> {
    delete_document(conn, doc_id)
}

fn document_meta(conn: &Connection, key: &[u8; 32], doc_id: &str) -> Result<Option<DocMeta>, String> {
    let blob: Option<Vec<u8>> = conn
        .query_row("SELECT meta_enc FROM documents WHERE doc_id = ?1", params![doc_id], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(blob.and_then(|b| dec(key, &b).ok()).and_then(|p| serde_json::from_slice(&p).ok()))
}

/// Sync one folder, or every kept folder. One pass at a time: a second call
/// while one runs returns at once with nothing done.
pub async fn sync_folders(
    app: &AppHandle,
    hc_state: &State<'_, Arc<HolochainState>>,
    llm_state: &State<'_, crate::llm::LLMState>,
    only: Option<String>,
    // The half-hour timer, which nobody is waiting on: it asks the machine
    // check. A look when a documents screen opens or the app comes to the
    // front is the person's own (they are in the app, waiting to see it).
    automatic: bool,
) -> Result<Vec<SyncReport>, String> {
    // The automatic look (open, focus, timer) asks for `only = None` and
    // takes "busy" as "not now"; a person's Check now gets the reason.
    // The timer's look runs only when the computer is idle (machine.rs).
    if automatic && !crate::machine::may_run(crate::machine::Work::Heavy, SYNC_JOB) {
        return Ok(Vec::new());
    }
    let _job = match begin_job("a folder check") {
        Ok(j) => j,
        Err(e) => return if only.is_none() { Ok(Vec::new()) } else { Err(e) },
    };
    SYNC_CANCEL.store(false, Ordering::SeqCst);
    SYNC_AUTOMATIC.store(automatic, Ordering::SeqCst);
    let key = data_key(hc_state)?;
    let folders = {
        let conn = open(app)?;
        list_folders(&conn, &key)?
    };
    let mut out = Vec::new();
    let mut stopped = false;
    for f in folders.iter().filter(|f| only.as_deref().map_or(true, |id| id == f.folder_id)) {
        let r = sync_one(app, llm_state, &key, f).await?;
        stopped = r.cancelled;
        out.push(r);
        if stopped {
            break;
        }
    }
    // A full pass (not one folder's "Check now") also looks at the documents
    // that are linked to a file on their own.
    if only.is_none() && !stopped {
        match check_linked(app, llm_state, &key).await {
            Ok(r) if r.changed() => {
                let _ = app.emit("corpus-folders-synced", &r);
            }
            Ok(_) => {}
            Err(e) => log::warn!("[corpus] linked documents check failed: {e}"),
        }
    }
    // Notes that memory points at are looked at again when files changed
    // or left: a changed line stops being used, a deleted note says so.
    if out.iter().any(|r| r.updated > 0 || r.removed > 0) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = crate::memory_notes::memory_notes_follow(app).await {
                log::warn!("[memory] notes were not looked at again after the folder check: {e}");
            }
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------- linked documents

/// What a look at the single (not-in-a-folder) documents found.
#[derive(Serialize, Clone, Debug, Default)]
pub struct LinkReport {
    pub reread: usize,
    /// Found again somewhere else (its well-known folder on this machine).
    pub relinked: usize,
    pub offline: usize,
    pub online_only: usize,
    pub failed: Vec<ImportFailure>,
}

impl LinkReport {
    pub fn changed(&self) -> bool {
        self.reread + self.relinked + self.offline + self.online_only > 0
    }
}

/// Read a document again from `path` into its record. `same_words` = the file
/// is the one already read (relinking a moved file): the path is updated and
/// nothing is embedded again.
/// Every document with words and a fingerprint, keyed by the fingerprint:
/// (doc_id, its path). A file that turns up in a synced folder with the
/// same words as a document whose own file is now GONE is that document,
/// moved - it is relinked, never added again beside itself. Not only the
/// records already flagged offline: the folder pass runs before the linked
/// documents are checked, so a file moved into the vault a minute ago is
/// "new" to the folder while its old record still looks fine (seen in the field: the
/// boat survey twice, 2026-09-22). A same-words file whose old copy still
/// exists is a copy in two places: a new document.
pub(crate) fn by_content_id(conn: &Connection, key: &[u8; 32]) -> Result<HashMap<String, (String, Option<String>)>, String> {
    let mut stmt = conn
        .prepare("SELECT doc_id, meta_enc FROM documents WHERE chunk_count > 0")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))
        .map_err(|e| e.to_string())?;
    let mut out = HashMap::new();
    for row in rows {
        let (id, blob) = row.map_err(|e| e.to_string())?;
        let meta: DocMeta = serde_json::from_slice(&dec(key, &blob)?).map_err(|e| e.to_string())?;
        if let Some(cid) = meta.content_id {
            out.insert(cid, (id, meta.path));
        }
    }
    Ok(out)
}

async fn take_in(
    app: &AppHandle,
    llm_state: &State<'_, crate::llm::LLMState>,
    key: &[u8; 32],
    doc_id: &str,
    path: &Path,
) -> Result<bool, String> {
    let links::FileState::Present { size, mtime } = links::file_state(path) else {
        return Err(match links::file_state(path) {
            links::FileState::OnlineOnly => "is online only - it is kept in a cloud drive; make it available on this computer first".into(),
            _ => "is not a file this computer can read".into(),
        });
    };
    let Some((content_id, keyed)) = identify(key, path)? else {
        return Err("is online only - it is kept in a cloud drive; make it available on this computer first".into());
    };
    let path_str = path.to_string_lossy().to_string();
    let known_places = links::known_folders(app);
    let mut conn = open(app)?;
    let mut meta = document_meta(&conn, key, doc_id)?.ok_or("this document is no longer in the library")?;
    let had_text: i64 = conn
        .query_row("SELECT chunk_count FROM documents WHERE doc_id = ?1", params![doc_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let same_words = had_text > 0 && meta.content_id.as_deref() == Some(content_id.as_str());
    meta.anchor = links::anchor_among(path, &known_places);
    meta.filename = path.file_name().and_then(|n| n.to_str()).unwrap_or(&meta.filename).to_string();
    if same_words {
        meta.path = Some(path_str.clone());
        let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE documents SET path_hash = ?2, meta_enc = ?3 WHERE doc_id = ?1",
            params![doc_id, path_hash(&path_str), enc(key, &json)?],
        )
        .map_err(|e| e.to_string())?;
    } else {
        drop(conn);
        let (passages, vectors) = read_and_embed(app, llm_state, path).await?;
        conn = open(app)?;
        meta.summary = None;
        meta.content_id = Some(content_id);
        store_reread(&mut conn, key, doc_id, meta, &path_str, size, &passages, &vectors)?;
        conn.execute("UPDATE documents SET reread_at = ?2 WHERE doc_id = ?1", params![doc_id, now_secs()]).map_err(|e| e.to_string())?;
    }
    conn.execute(
        "UPDATE documents SET byte_size = ?2, mtime = ?3, content_hash = ?4, offline_since = NULL, online_only = NULL WHERE doc_id = ?1",
        params![doc_id, size, mtime, keyed],
    )
    .map_err(|e| e.to_string())?;
    cache_invalidate();
    Ok(!same_words)
}

/// A present record of the same document as an offline one: the same
/// fingerprint when the offline record has one, else the same name and
/// size (a fingerprint lost to an old "Read again"). (doc_id, path,
/// folder_id, size, mtime, content_hash, origin).
struct Twin {
    doc_id: String,
    path: String,
    folder_id: Option<String>,
    size: i64,
    mtime: Option<i64>,
    keyed: Option<String>,
    origin: Option<String>,
}

fn present_twin(app: &AppHandle, key: &[u8; 32], want: &CheckRow) -> Result<Option<Twin>, String> {
    let conn = open(app)?;
    let mut stmt = conn
        .prepare("SELECT doc_id, folder_id, byte_size, mtime, content_hash, origin, meta_enc FROM documents WHERE chunk_count > 0 AND offline_since IS NULL AND doc_id <> ?1")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![want.doc_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Vec<u8>>(6)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows.flatten() {
        let (doc_id, folder_id, size, mtime, keyed, origin, blob) = row;
        let Ok(meta) = serde_json::from_slice::<DocMeta>(&dec(key, &blob)?) else { continue };
        let Some(path) = meta.path.clone() else { continue };
        let same = match (&want.meta.content_id, &meta.content_id) {
            (Some(a), Some(b)) => a == b,
            _ => meta.filename.eq_ignore_ascii_case(&want.meta.filename) && size == want.size,
        };
        if !same || !matches!(links::file_state(Path::new(&path)), links::FileState::Present { .. }) {
            continue;
        }
        return Ok(Some(Twin { doc_id, path, folder_id, size, mtime, keyed, origin }));
    }
    Ok(None)
}

/// The older record takes the newer twin's file, folder and grants; the
/// twin is deleted. The card, the Mine flag and the history stay with the
/// older record - it is the one the person knows.
fn merge_into(conn: &Connection, key: &[u8; 32], keep: &str, twin: &Twin, known_places: &[(&str, PathBuf)]) -> Result<(), String> {
    let mut meta = document_meta(conn, key, keep)?.ok_or("this document is no longer in the library")?;
    meta.path = Some(twin.path.clone());
    meta.anchor = links::anchor_among(Path::new(&twin.path), known_places);
    if meta.content_id.is_none() {
        meta.content_id = links::content_id(Path::new(&twin.path)).ok().flatten();
    }
    let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
    conn.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) SELECT ?1, ai_id FROM grants WHERE doc_id = ?2", params![keep, twin.doc_id])
        .map_err(|e| e.to_string())?;
    delete_document(conn, &twin.doc_id)?;
    conn.execute(
        "UPDATE documents SET path_hash = ?2, meta_enc = ?3, folder_id = ?4, byte_size = ?5, mtime = ?6, content_hash = ?7, origin = COALESCE(?8, origin), offline_since = NULL, online_only = NULL WHERE doc_id = ?1",
        params![keep, path_hash(&twin.path), enc(key, &json)?, twin.folder_id, twin.size, twin.mtime, twin.keyed, twin.origin],
    )
    .map_err(|e| e.to_string())?;
    cache_invalidate();
    Ok(())
}

/// One linked document as the check reads it.
struct CheckRow {
    doc_id: String,
    size: i64,
    mtime: Option<i64>,
    keyed: Option<String>,
    offline: bool,
    cloud: bool,
    meta: DocMeta,
}

/// Look at every document that is linked to a file on its own (not part of a
/// synced folder): changed -> read again; missing -> looked for under its
/// well-known folder on this machine, else OFFLINE (kept, still answering);
/// kept in a cloud -> marked online only and left alone. One `stat` per
/// document when nothing changed.
async fn check_linked(
    app: &AppHandle,
    llm_state: &State<'_, crate::llm::LLMState>,
    key: &[u8; 32],
) -> Result<LinkReport, String> {
    let mut report = LinkReport::default();
    let known_places = links::known_folders(app);
    type Row = CheckRow;
    let rows: Vec<Row> = {
        let conn = open(app)?;
        let mut stmt = conn
            .prepare("SELECT doc_id, byte_size, mtime, content_hash, offline_since, online_only, meta_enc FROM documents WHERE folder_id IS NULL AND chunk_count > 0")
            .map_err(|e| e.to_string())?;
        let found = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, Vec<u8>>(6)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        found
            .flatten()
            .filter_map(|(doc_id, size, mtime, keyed, off, cloud, blob)| {
                let meta: DocMeta = serde_json::from_slice(&dec(key, &blob).ok()?).ok()?;
                Some(Row { doc_id, size, mtime, keyed, offline: off.is_some(), cloud: cloud.unwrap_or(0) != 0, meta })
            })
            .collect()
    };
    links::never_download_on_this_thread();
    for row in rows {
        if stop_now() {
            break;
        }
        // A document with no known file (given before paths were kept, or
        // migrated) is a copy: there is nothing to look at.
        let Some(path_str) = row.meta.path.clone() else { continue };
        let path = PathBuf::from(&path_str);
        match links::file_state(&path) {
            links::FileState::Present { size, mtime } => {
                if size == row.size && Some(mtime) == row.mtime && !row.offline && !row.cloud {
                    continue;
                }
                let Ok(Some((_, keyed))) = identify(key, &path) else { continue };
                let first_look = row.keyed.is_none() && size == row.size;
                if row.keyed.as_deref() == Some(keyed.as_str()) || first_look {
                    // Touched, found again, or first seen by this check: note it.
                    let conn = open(app)?;
                    conn.execute(
                        "UPDATE documents SET byte_size = ?2, mtime = ?3, content_hash = ?4, offline_since = NULL, online_only = NULL WHERE doc_id = ?1",
                        params![row.doc_id, size, mtime, keyed],
                    )
                    .map_err(|e| e.to_string())?;
                    if first_look && row.meta.content_id.is_none() {
                        if let Ok(Some(id)) = links::content_id(&path) {
                            let mut meta = row.meta.clone();
                            meta.content_id = Some(id);
                            meta.anchor = links::anchor_among(&path, &known_places);
                            let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
                            conn.execute("UPDATE documents SET meta_enc = ?2 WHERE doc_id = ?1", params![row.doc_id, enc(key, &json)?])
                                .map_err(|e| e.to_string())?;
                        }
                    }
                    continue;
                }
                match take_in(app, llm_state, key, &row.doc_id, &path).await {
                    Ok(_) => report.reread += 1,
                    Err(e) if e == "stopped" => break,
                    Err(e) => report.failed.push(ImportFailure { file: row.meta.filename.clone(), reason: e }),
                }
            }
            links::FileState::OnlineOnly => {
                if !row.cloud {
                    let conn = open(app)?;
                    conn.execute("UPDATE documents SET online_only = 1, offline_since = NULL WHERE doc_id = ?1", params![row.doc_id])
                        .map_err(|e| e.to_string())?;
                    report.online_only += 1;
                }
            }
            links::FileState::Missing => {
                // The same place on THIS machine (another user name, a moved
                // Documents folder): only a file with the SAME words counts.
                let elsewhere = row
                    .meta
                    .anchor
                    .as_ref()
                    .and_then(|a| links::resolve_among(a, &known_places))
                    .filter(|p| p != &path)
                    .filter(|p| match (&row.meta.content_id, links::content_id(p)) {
                        (Some(want), Ok(Some(got))) => want == &got,
                        _ => false,
                    });
                if let Some(p) = elsewhere {
                    if take_in(app, llm_state, key, &row.doc_id, &p).await.is_ok() {
                        report.relinked += 1;
                        continue;
                    }
                }
                // The same words already live under ANOTHER record whose file
                // is present (a synced folder registered the moved file before
                // this record was known to be missing): one document, twice.
                // This record - the older, with the card, grants and history -
                // takes that file; the newer copy goes.
                if let Some(twin) = present_twin(app, key, &row)? {
                    let conn = open(app)?;
                    merge_into(&conn, key, &row.doc_id, &twin, &known_places)?;
                    log::info!("[corpus] {} was already in the library under a newer record - merged, one document", crate::report_scrub::nth("document", &row.meta.filename));
                    report.relinked += 1;
                    continue;
                }
                if !row.offline {
                    let conn = open(app)?;
                    conn.execute("UPDATE documents SET offline_since = ?2, online_only = NULL WHERE doc_id = ?1", params![row.doc_id, now_secs()])
                        .map_err(|e| e.to_string())?;
                    report.offline += 1;
                }
            }
        }
    }
    if report.changed() {
        log::info!(
            "[corpus] linked documents: {} read again, {} found elsewhere, {} offline, {} online only, {} failed",
            report.reread, report.relinked, report.offline, report.online_only, report.failed.len()
        );
    }
    Ok(report)
}

// ---------------------------------------------------------------- commands

/// Keep a folder in sync for an AI. Registers it; the caller runs the first
/// pass with `corpus_folder_sync` (so progress shows like an import).
#[tauri::command]
pub fn corpus_folder_add(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    path: String,
    ai_id: String,
    kind: Option<String>,
) -> Result<String, String> {
    if !Path::new(&path).is_dir() {
        return Err("That is not a folder this computer can read.".into());
    }
    let key = data_key(&hc_state)?;
    add_folder(&open(&app)?, &key, &path, &ai_id, kind)
}

#[tauri::command]
pub fn corpus_folders(app: AppHandle, hc_state: State<'_, Arc<HolochainState>>) -> Result<Vec<FolderRecord>, String> {
    let key = data_key(&hc_state)?;
    list_folders(&open(&app)?, &key)
}

/// The most notes the map inside a folder shows at once.
const FOLDER_MAP_NOTES: usize = 60;
/// A note longer than this is not read for its links (a note is a note).
const NOTE_READ_MOST: u64 = 2 * 1024 * 1024;

/// A folder's notes with their links, as last read, with the folder and
/// the scan they were read for: reading thousands of files again for
/// every press would make the map slow.
static FOLDER_NOTES: std::sync::Mutex<Option<(String, Option<i64>, std::sync::Arc<Vec<graph::Note>>)>> = std::sync::Mutex::new(None);

/// The map inside a folder: the notes to show and the links among them.
/// With no `center`, the notes linked with the most others; with one, that
/// note and the notes it is linked with. The links are read from the
/// notes' own files; a note whose file is not on this computer now is on
/// the map with no links of its own.
#[tauri::command]
pub async fn corpus_folder_map(app: AppHandle, hc_state: State<'_, Arc<HolochainState>>, folder_id: String, center: Option<String>) -> Result<graph::FolderMap, String> {
    let key = data_key(&hc_state)?;
    let (scanned, docs): (Option<i64>, Vec<(String, DocMeta)>) = {
        let conn = open(&app)?;
        let scanned = conn.query_row("SELECT last_scan_at FROM folders WHERE folder_id = ?1", params![folder_id], |r| r.get::<_, Option<i64>>(0)).map_err(|_| "That folder is not kept in step any more.".to_string())?;
        let mut stmt = conn.prepare("SELECT doc_id, meta_enc FROM documents WHERE folder_id = ?1").map_err(|e| e.to_string())?;
        let rows = stmt.query_map(params![folder_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))).map_err(|e| e.to_string())?;
        let docs = rows.flatten().filter_map(|(id, blob)| dec(&key, &blob).ok().and_then(|p| serde_json::from_slice::<DocMeta>(&p).ok()).map(|m| (id, m))).collect();
        (scanned, docs)
    };
    let held = FOLDER_NOTES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(f, s, _)| *f == folder_id && *s == scanned).map(|(_, _, n)| n.clone());
    let notes = match held {
        Some(n) => n,
        None => {
            let read = tauri::async_runtime::spawn_blocking(move || {
                docs.into_iter()
                    .map(|(id, meta)| {
                        let stem = Path::new(&meta.filename).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| meta.filename.clone());
                        let is_note = Path::new(&meta.filename).extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
                        let targets = meta
                            .path
                            .as_deref()
                            .filter(|_| is_note)
                            .map(Path::new)
                            .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.len() <= NOTE_READ_MOST))
                            .and_then(|p| std::fs::read(p).ok())
                            .map(|raw| notes::link_targets(&String::from_utf8_lossy(&raw)))
                            .unwrap_or_default();
                        let mut keys = vec![stem.to_lowercase()];
                        if let Some(t) = meta.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                            keys.push(t.to_lowercase());
                        }
                        graph::Note { id, name: stem, keys, targets }
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .map_err(|e| e.to_string())?;
            let read = std::sync::Arc::new(read);
            *FOLDER_NOTES.lock().unwrap_or_else(|e| e.into_inner()) = Some((folder_id.clone(), scanned, read.clone()));
            read
        }
    };
    Ok(graph::folder_map(&notes, center.as_deref(), FOLDER_MAP_NOTES))
}

/// The notes of a folder whose names hold every one of these words, thirty
/// at most: how any one note is reached when the map shows only some. Reads
/// what the folder's map last read.
#[tauri::command]
pub fn corpus_folder_notes_find(folder_id: String, words: String) -> Vec<graph::MapNote> {
    let wanted: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let held = FOLDER_NOTES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(f, _, _)| *f == folder_id).map(|(_, _, n)| n.clone());
    let Some(notes) = held else { return Vec::new() };
    let mut found: Vec<&graph::Note> = notes.iter().filter(|n| wanted.iter().all(|w| n.name.to_lowercase().contains(w))).collect();
    found.sort_by_key(|n| n.name.to_lowercase());
    found.into_iter().take(30).map(|n| graph::MapNote { id: n.id.clone(), name: n.name.clone(), links: 0, center: false }).collect()
}

/// Stop keeping a folder in sync. Its documents stay in the library as
/// ordinary documents unless `remove_documents` is set.
#[tauri::command]
pub fn corpus_folder_remove(app: AppHandle, folder_id: String, remove_documents: bool) -> Result<(), String> {
    let conn = open(&app)?;
    if remove_documents {
        let ids: Vec<String> = {
            let mut stmt = conn.prepare("SELECT doc_id FROM documents WHERE folder_id = ?1").map_err(|e| e.to_string())?;
            let rows = stmt.query_map(params![folder_id], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for id in ids {
            delete_document(&conn, &id)?;
        }
        cache_invalidate();
    } else {
        conn.execute("UPDATE documents SET folder_id = NULL WHERE folder_id = ?1", params![folder_id]).map_err(|e| e.to_string())?;
    }
    conn.execute("DELETE FROM folders WHERE folder_id = ?1", params![folder_id]).map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn corpus_folder_sync(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
    folder_id: Option<String>,
) -> Result<Vec<SyncReport>, String> {
    sync_folders(&app, &hc_state, &llm_state, folder_id, false).await
}

/// Point ONE document at a file the person chose. A file with the same words
/// only updates where the document lives; a different file is read in its
/// place (same document: its grants and Mine flag stay).
#[tauri::command]
pub async fn corpus_relink_one(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
    doc_id: String,
    path: String,
) -> Result<bool, String> {
    let key = data_key(&hc_state)?;
    SYNC_CANCEL.store(false, Ordering::SeqCst);
    take_in(&app, &llm_state, &key, &doc_id, Path::new(&path)).await
}

/// Read ONE document again from where it lives (a card gone stale, or a
/// change the periodic look has not reached yet).
#[tauri::command]
pub async fn corpus_read_again(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
    doc_id: String,
) -> Result<(), String> {
    let key = data_key(&hc_state)?;
    let path = {
        let conn = open(&app)?;
        let mut meta = document_meta(&conn, &key, &doc_id)?.ok_or("this document is no longer in the library")?;
        let p = meta.path.clone().ok_or("this document has no file to read again")?;
        // Forget the identity so the same words are still read again - but
        // only when there IS a file to read: the fingerprint of a missing
        // file is what finds it when it turns up somewhere else.
        if links::file_state(Path::new(&p)) != links::FileState::Missing {
            meta.content_id = None;
            let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
            conn.execute("UPDATE documents SET meta_enc = ?2 WHERE doc_id = ?1", params![doc_id, enc(&key, &json)?])
                .map_err(|e| e.to_string())?;
        }
        p
    };
    // Asked to read a file that is gone: that IS the news. The document goes
    // offline now (its row then offers Relink) instead of waiting for the
    // periodic look to notice.
    if links::file_state(Path::new(&path)) == links::FileState::Missing {
        let conn = open(&app)?;
        conn.execute(
            "UPDATE documents SET offline_since = COALESCE(offline_since, ?2), online_only = NULL WHERE doc_id = ?1",
            params![doc_id, now_secs()],
        )
        .map_err(|e| e.to_string())?;
        return Err("is no longer where it was - relink it to where it is now.".into());
    }
    SYNC_CANCEL.store(false, Ordering::SeqCst);
    take_in(&app, &llm_state, &key, &doc_id, Path::new(&path)).await.map(|_| ())
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct LocateReport {
    pub relinked: usize,
    pub still_missing: usize,
    pub failed: Vec<ImportFailure>,
}

/// A whole folder moved: every document that needs its file and was under
/// `old_dir` is looked for at the same place under `new_dir`.
#[tauri::command]
pub async fn corpus_locate(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
    old_dir: String,
    new_dir: String,
) -> Result<LocateReport, String> {
    let key = data_key(&hc_state)?;
    let _job = begin_job("finding documents in a folder")?;
    SYNC_CANCEL.store(false, Ordering::SeqCst);
    let wanted: Vec<(String, String, PathBuf)> = {
        let conn = open(&app)?;
        let mut stmt = conn
            .prepare("SELECT doc_id, meta_enc FROM documents WHERE offline_since IS NOT NULL OR chunk_count = 0")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))).map_err(|e| e.to_string())?;
        rows.flatten()
            .filter_map(|(doc_id, blob)| {
                let meta: DocMeta = serde_json::from_slice(&dec(&key, &blob).ok()?).ok()?;
                let old = meta.path?;
                let rest = Path::new(&old).strip_prefix(&old_dir).ok()?.to_path_buf();
                Some((doc_id, meta.filename, Path::new(&new_dir).join(rest)))
            })
            .collect()
    };
    let mut report = LocateReport::default();
    for (doc_id, filename, candidate) in wanted {
        if !matches!(links::file_state(&candidate), links::FileState::Present { .. }) {
            report.still_missing += 1;
            continue;
        }
        match take_in(&app, &llm_state, &key, &doc_id, &candidate).await {
            Ok(_) => report.relinked += 1,
            Err(e) => report.failed.push(ImportFailure { file: filename, reason: e }),
        }
    }
    Ok(report)
}

/// "Search for them": look for every offline document on this computer -
/// the home folder and the OS well-known folders (never an external or
/// network drive uninvited - that is `corpus_locate` with a chosen folder).
/// A file with the same name and size is a candidate; only the same
/// FINGERPRINT (the words) proves it - a namesake of a different size or
/// different words is left alone. Each find goes through the same relink
/// as a hand pick. With Vault file sync this becomes the fallback after
/// the index says where the file is.
#[tauri::command]
pub async fn corpus_search_missing(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
) -> Result<LocateReport, String> {
    let key = data_key(&hc_state)?;
    let _job = begin_job("a search for missing files")?;
    SYNC_CANCEL.store(false, Ordering::SeqCst);
    // (doc_id, filename lower, size, content_id)
    let wanted: Vec<(String, String, i64, Option<String>)> = {
        let conn = open(&app)?;
        let mut stmt = conn
            .prepare("SELECT doc_id, byte_size, meta_enc FROM documents WHERE offline_since IS NOT NULL OR chunk_count = 0")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?)))
            .map_err(|e| e.to_string())?;
        rows.flatten()
            .filter_map(|(doc_id, size, blob)| {
                let meta: DocMeta = serde_json::from_slice(&dec(&key, &blob).ok()?).ok()?;
                Some((doc_id, meta.filename.to_lowercase(), size, meta.content_id))
            })
            .collect()
    };
    let mut report = LocateReport::default();
    if wanted.is_empty() {
        return Ok(report);
    }
    // One walk, off the async runtime: the home folder covers the well-known
    // folders when they live under it; any that do not are walked too.
    let roots: Vec<String> = {
        let mut r: Vec<PathBuf> = links::known_folders(&app).into_iter().map(|(_, p)| p).collect();
        let home = app.path().home_dir().ok();
        r.retain(|p| home.as_ref().map(|h| !p.starts_with(h) || p == h).unwrap_or(true));
        r.sort();
        r.dedup();
        r.into_iter().map(|p| p.to_string_lossy().to_string()).collect()
    };
    let files = tokio::task::spawn_blocking(move || walk(&roots)).await.map_err(|e| e.to_string())?;
    let names: HashSet<&str> = wanted.iter().map(|(_, n, _, _)| n.as_str()).collect();
    // Candidates by lower-cased name, cheap: name and size before any hash.
    let mut by_name: HashMap<String, Vec<(PathBuf, i64)>> = HashMap::new();
    for f in files {
        let Some(n) = f.file_name().and_then(|n| n.to_str()).map(|n| n.to_lowercase()) else { continue };
        if !names.contains(n.as_str()) {
            continue;
        }
        if let links::FileState::Present { size, .. } = links::file_state(&f) {
            by_name.entry(n).or_default().push((f, size));
        }
    }
    let mut taken: HashSet<PathBuf> = HashSet::new();
    for (doc_id, name, size, content_id) in wanted {
        if stop_now() {
            break;
        }
        let Some(cands) = by_name.get(&name) else { report.still_missing += 1; continue };
        // Same size first; a text-less restore (no fingerprint) accepts the
        // only same-size namesake, a document with words wants its own.
        let found = cands.iter().filter(|(p, _)| !taken.contains(p)).find(|(p, sz)| {
            if *sz != size {
                return false;
            }
            match &content_id {
                Some(id) => links::content_id(p).ok().flatten().as_deref() == Some(id.as_str()),
                None => true,
            }
        });
        match found {
            Some((p, _)) => {
                let p = p.clone();
                taken.insert(p.clone());
                match take_in(&app, &llm_state, &key, &doc_id, &p).await {
                    Ok(_) => report.relinked += 1,
                    Err(e) => report.failed.push(ImportFailure { file: name, reason: e }),
                }
            }
            None => report.still_missing += 1,
        }
    }
    log::info!(
        "[corpus] search for missing files: {} found, {} still missing, {} could not be read",
        report.relinked, report.still_missing, report.failed.len()
    );
    Ok(report)
}

/// Every kept folder's metadata, for the backup.
pub(super) fn folders_for_backup(conn: &Connection, key: &[u8; 32]) -> Result<Vec<FolderMeta>, String> {
    let mut stmt = conn.prepare("SELECT meta_enc FROM folders").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0)).map_err(|e| e.to_string())?;
    Ok(rows.flatten().filter_map(|blob| read_folder(key, &blob)).collect())
}

/// "Check again" on an offline row: is the file back where the document
/// points? Back with the same words = the row clears, nothing is read;
/// back with different words = read again in place; still gone = say so.
#[tauri::command]
pub async fn corpus_check_one(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
    doc_id: String,
) -> Result<bool, String> {
    let key = data_key(&hc_state)?;
    let path = {
        let conn = open(&app)?;
        document_meta(&conn, &key, &doc_id)?
            .and_then(|m| m.path)
            .ok_or("this document has no file to look for")?
    };
    match links::file_state(Path::new(&path)) {
        links::FileState::Missing => Err("is still not where it was.".into()),
        links::FileState::OnlineOnly => Err("is online only - make it available on this computer first.".into()),
        links::FileState::Present { .. } => {
            SYNC_CANCEL.store(false, Ordering::SeqCst);
            take_in(&app, &llm_state, &key, &doc_id, Path::new(&path)).await
        }
    }
}

#[tauri::command]
pub fn corpus_folder_sync_cancel() {
    SYNC_CANCEL.store(true, Ordering::SeqCst);
}

/// Kept folders are looked at a few minutes after launch and then every half
/// hour. Quiet when there are none, when the records are not open yet, or
/// when the embedding model is not on this computer.
pub fn start_folder_sync(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut wait = std::time::Duration::from_secs(240);
        loop {
            tokio::time::sleep(wait).await;
            // Held by a busy computer: look again in five minutes, not thirty.
            if !crate::machine::may_run(crate::machine::Work::Heavy, SYNC_JOB) {
                wait = std::time::Duration::from_secs(5 * 60);
                continue;
            }
            wait = std::time::Duration::from_secs(30 * 60);
            let hc = app.state::<Arc<HolochainState>>();
            let llm = app.state::<crate::llm::LLMState>();
            match sync_folders(&app, &hc, &llm, None, true).await {
                Ok(reports) => {
                    let changed: usize = reports.iter().map(|r| r.added + r.updated + r.removed + r.offline + r.relinked).sum();
                    if changed > 0 {
                        let _ = app.emit("corpus-folders-synced", &reports);
                    }
                }
                Err(e) => log::debug!("[corpus] folder sync skipped: {e}"),
            }
            crate::machine::done(SYNC_JOB);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(path: &str, size: i64, mtime: i64) -> Seen {
        Seen { path: path.into(), size, mtime }
    }
    fn known(id: &str, path: &str, size: i64, mtime: Option<i64>) -> Known {
        Known { doc_id: id.into(), path_hash: path_hash(path), size, mtime }
    }

    #[test]
    fn new_files_are_read_newest_first() {
        let walk = vec![seen("/n/archive/old.md", 10, 100), seen("/n/current/today.md", 10, 900), seen("/n/guides/last-month.md", 10, 500), seen("/n/guides/same-day.md", 10, 500)];
        let p = plan(&walk, &[]);
        let order: Vec<&str> = p.add.iter().map(|i| walk[*i].path.as_str()).collect();
        assert_eq!(order, vec!["/n/current/today.md", "/n/guides/last-month.md", "/n/guides/same-day.md", "/n/archive/old.md"], "the most recently edited first; the same moment, by name");
    }

    #[test]
    fn a_walk_is_sorted_into_new_changed_unchanged_and_gone() {
        let s = vec![
            seen("/v/pages/same.md", 10, 100),
            seen("/v/pages/edited.md", 12, 200),
            seen("/v/pages/touched.md", 10, 300),
            seen("/v/pages/new.md", 5, 100),
        ];
        let k = vec![
            known("d1", "/v/pages/same.md", 10, Some(100)),
            known("d2", "/v/pages/edited.md", 10, Some(100)),
            known("d3", "/v/pages/touched.md", 10, Some(100)),
            known("d4", "/v/pages/deleted.md", 10, Some(100)),
        ];
        let p = plan(&s, &k);
        assert_eq!(p.add, vec![3]);
        assert_eq!(p.look, vec![(1, "d2".to_string()), (2, "d3".to_string())]);
        assert_eq!(p.unchanged, 1);
        assert_eq!(p.remove, vec!["d4".to_string()]);
    }

    #[test]
    fn a_document_from_before_folders_is_looked_at_once_not_assumed() {
        let p = plan(&[seen("/v/a.md", 10, 100)], &[known("d1", "/v/a.md", 10, None)]);
        assert_eq!(p.look, vec![(0, "d1".to_string())]);
        assert_eq!(p.unchanged, 0);
    }

    #[test]
    fn logseq_copies_are_not_notes() {
        let root = Path::new("/home/me/graph");
        assert!(is_vault_noise(root, Path::new("/home/me/graph/logseq/bak/pages/a/2026-09-01.md")));
        assert!(is_vault_noise(root, Path::new("/home/me/graph/logseq/version-files/x.md")));
        assert!(!is_vault_noise(root, Path::new("/home/me/graph/pages/bak.md")));
        assert!(!is_vault_noise(root, Path::new("/home/me/graph/journals/2026_09_20.md")));
        assert!(!is_vault_noise(root, Path::new("/home/me/graph/notes/logseq/tips.md")));
    }

    #[test]
    fn the_store_gains_its_columns_once_and_folders_round_trip() {
        let dir = std::env::temp_dir().join(format!("yoai-sync-{}", new_doc_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = open_at(&dir.join("corpus.sqlite")).unwrap();
        ensure_schema(&conn).unwrap(); // a second run changes nothing
        let key = [7u8; 32];
        let id = add_folder(&conn, &key, "/home/me/My Notes", "ai-1", Some("obsidian".into())).unwrap();
        let again = add_folder(&conn, &key, "/home/me/My Notes", "ai-2", None).unwrap();
        assert_eq!(id, again, "the same folder is one folder");
        let folders = list_folders(&conn, &key).unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].meta.ai_ids, vec!["ai-1".to_string(), "ai-2".to_string()]);
        assert_eq!(folders[0].meta.kind.as_deref(), Some("obsidian"));
        assert!(!folders[0].reachable);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_gone_from_a_synced_folder_takes_its_document_whatever_its_origin() {
        let dir = std::env::temp_dir().join(format!("yoai-retire-{}", new_doc_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut conn = open_at(&dir.join("corpus.sqlite")).unwrap();
        let key = [3u8; 32];
        let mut add = |name: &str, origin: Option<&str>| {
            let meta = DocMeta { filename: name.into(), path: Some(format!("/v/{name}")), ..Default::default() };
            let rec = insert_document(&mut conn, &key, &meta, 10, &["text".to_string()], &[vec![0.1f32, 0.2]], "ai-1").unwrap();
            if let Some(o) = origin {
                conn.execute("UPDATE documents SET origin = ?2 WHERE doc_id = ?1", params![rec.doc_id, o]).unwrap();
            }
            rec.doc_id
        };
        let found = add("found.md", Some("folder"));
        let given = add("given.md", Some("given"));
        let older = add("older.md", None);
        retire(&conn, &found).unwrap();
        retire(&conn, &given).unwrap();
        retire(&conn, &older).unwrap();
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM documents", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "inside a synced folder the folder decides");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_content_hash_is_keyed() {
        assert_ne!(content_hash(&[1u8; 32], b"note"), content_hash(&[2u8; 32], b"note"));
        assert_eq!(content_hash(&[1u8; 32], b"note"), content_hash(&[1u8; 32], b"note"));
    }
}
