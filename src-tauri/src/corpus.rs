//! The corpus: the person's own document library, owned at the user level,
//! with each AI granted access per document.
//!
//! Why this exists (audit 2026-09-05): document
//! knowledge used to live inside each AI's encrypted embedding blob, which is
//! decrypted and parsed whole on every chat turn and rewritten whole per
//! document - fine for a few files, impossible for "ten years of articles".
//! Here every passage is a row in SQLite (text and vector encrypted under the
//! same data key as the other stores), the vectors sit in one in-memory cache
//! for recall, an import writes one document at a time, and the Vault backup
//! carries the document records only (passages are re-derivable from the
//! person's own files).
//!
//! Scope: a document belongs to the person; `grants` says which AIs may draw
//! on it. The Knowledge tab's "Add documents" means "add to my library and
//! give this AI access".
use crate::commands_holochain::HolochainState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

/// Keeping a folder in sync with the library.
pub mod sync;
/// Markdown from a notes app, made ready for the splitter.
mod notes;
pub(crate) mod graph;
/// A document's link to its file: state on disk, identity, anchor.
pub mod links;

/// Target passage size. Larger than the old 600 so book prose keeps its
/// sense; well under the embed server's 1400-character input cap.
pub const PASSAGE_CHARS: usize = 900;
/// A folder drop walks this deep and no deeper.
const MAX_DEPTH: usize = 8;
/// Folders a document library never means.
const SKIP_DIRS: &[&str] = &["node_modules", ".git", "target", "dist", "build", ".cache", "__pycache__"];
/// What the reader handles (mirrors the attachment reader in lib.rs).
pub const DOC_EXTENSIONS: &[&str] = &[
    "txt", "md", "markdown", "csv", "json", "xml", "yaml", "yml", "toml", "log", "ini", "cfg", "conf",
    "pdf", "docx", "doc", "xlsx", "xls", "ods", "odt", "rtf", "html", "htm", "sql", "epub",
    "py", "js", "ts", "tsx", "jsx", "rs", "go", "java", "c", "cpp", "h", "cs", "rb", "php",
];
/// Recall: the same floor as conversational memory. No relative margin here -
/// a document's fourth-best passage is still worth reading.
/// EmbeddingGemma (2026-10-12 matrix): right passages 0.21-0.75, the best wrong
/// one <= 0.32; 0.25 drops only noise. bge sat at 0.45.
const RECALL_THRESHOLD: f32 = 0.25;
/// Embedding batch size (the embed server takes a batch per request).
const EMBED_BATCH: usize = 24;
/// A whole-library re-index sends this many passages per request: one per
/// lane of the embedding server, so a question waits one round at most.
const REEMBED_BATCH: usize = 4;

/// A whole-library re-index is running (the truth matrix says so instead of
/// failing the checks it starves).
pub(crate) static REEMBED_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn reembed_running() -> bool {
    REEMBED_RUNNING.load(std::sync::atomic::Ordering::SeqCst)
}
/// The memory component (mirrors EMBEDDING_MODEL in src/data/recommended-models.ts).
pub use crate::embedding_model::FILE as EMBEDDING_MODEL_FILE;

// ---------------------------------------------------------------- records

/// Encrypted per document: everything a person could recognise a file by.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct DocMeta {
    pub filename: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Written on the device by the helper model, later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Written by the person (guessed from metadata, flippable).
    #[serde(default)]
    pub mine: bool,
    /// The file's identity: BLAKE3 of its bytes (links.rs). "The same file"
    /// is decided by this, never by the path's spelling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
    /// Where the file lives in terms every computer shares
    /// ("documents" + "Research/paper.pdf").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<links::Anchor>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DocRecord {
    pub doc_id: String,
    pub added_at: i64,
    pub byte_size: i64,
    pub chunk_count: i64,
    pub meta: DocMeta,
    /// AIs granted this document.
    pub ai_ids: Vec<String>,
    /// How its link to the file stands. Read from the store; never trusted
    /// from a backup (a restored record is simply "needs its file").
    #[serde(default, skip_serializing_if = "DocLink::is_default")]
    pub link: DocLink,
}

/// The state of a document's link to its file (links.rs, sync.rs).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DocLink {
    /// Set while the file cannot be found. The document keeps its text.
    #[serde(default)]
    pub offline_since: Option<i64>,
    /// The file is named here but kept in a cloud drive.
    #[serde(default)]
    pub online_only: bool,
    /// When its file last changed and was read again.
    #[serde(default)]
    pub reread_at: Option<i64>,
    /// It belongs to a folder kept in sync.
    #[serde(default)]
    pub in_folder: bool,
    /// The person's other device it was added on, while this machine has
    /// not read the file (the card came over in that device's backup).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_on: Option<String>,
}

impl DocLink {
    fn is_default(&self) -> bool {
        *self == DocLink::default()
    }
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct ImportFailure {
    pub file: String,
    pub reason: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct ImportReport {
    pub added: Vec<DocRecord>,
    pub failed: Vec<ImportFailure>,
    /// Files skipped because the same path was already in the library.
    pub already: usize,
    /// Files that matched a record restored without its text (name, and
    /// size when it agrees) and were read back into that record.
    #[serde(default)]
    pub reread: usize,
    pub cancelled: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct RecallHit {
    pub doc_id: String,
    pub filename: String,
    pub idx: u32,
    pub text: String,
    pub score: f32,
    pub mine: bool,
    /// The date the passage speaks from, in seconds: when its file last
    /// changed; for a document with no file on this device, when it was
    /// last read again, else when it was added.
    pub as_of: i64,
}

/// The date a document's passages speak from (seconds): the file's own
/// modified time when it is known, else the last time it was read again,
/// else the day it was added.
pub(crate) fn hit_date(mtime: Option<i64>, reread_at: Option<i64>, added_at: i64) -> i64 {
    mtime.filter(|t| *t > 0).or(reread_at.filter(|t| *t > 0)).unwrap_or(added_at)
}

// ---------------------------------------------------------------- epub + metadata

/// The most one archive entry is ever read (a zip bomb inside a "document"
/// stops here instead of at the machine's memory).
const MAX_ZIP_ENTRY_BYTES: u64 = 64 * 1024 * 1024;

fn zip_entry_string<R: std::io::Read + std::io::Seek>(archive: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
    let f = archive.by_name(name).ok()?;
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(f, MAX_ZIP_ENTRY_BYTES), &mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// The text of the first `<tag>` (any namespace prefix), entities decoded.
/// Small documents' metadata only - never the body.
pub fn xml_tag_text(xml: &str, tag: &str) -> Option<String> {
    let lower = xml.to_ascii_lowercase();
    let needle = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find('<') {
        let start = from + pos + 1;
        let end = lower[start..].find('>')? + start;
        let head = &lower[start..end];
        let local = head.split(|c: char| c.is_whitespace()).next().unwrap_or("");
        let local = local.rsplit(':').next().unwrap_or(local);
        if local == needle && !head.ends_with('/') {
            let close = lower[end + 1..].find("</")? + end + 1;
            let inner = xml[end + 1..close].trim();
            let text = inner
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'");
            return if text.is_empty() { None } else { Some(text) };
        }
        from = end + 1;
    }
    None
}

/// An EPUB is a zip of XHTML files in the order the OPF spine gives.
pub(crate) fn extract_epub_text(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Failed to open EPUB: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Failed to read EPUB archive: {e}"))?;
    let mut order: Vec<String> = Vec::new();
    if let Some(opf_path) = epub_opf_path(&mut archive) {
        if let Some(opf) = zip_entry_string(&mut archive, &opf_path) {
            let dir = match opf_path.rfind('/') {
                Some(i) => opf_path[..=i].to_string(),
                None => String::new(),
            };
            let hrefs = epub_manifest(&opf);
            for id in epub_spine(&opf) {
                if let Some(h) = hrefs.get(&id) {
                    order.push(format!("{dir}{h}"));
                }
            }
        }
    }
    if order.is_empty() {
        // No usable spine: every page in archive order.
        let mut names: Vec<String> = (0..archive.len())
            .filter_map(|i| archive.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string())))
            .filter(|n| {
                let l = n.to_ascii_lowercase();
                l.ends_with(".xhtml") || l.ends_with(".html") || l.ends_with(".htm")
            })
            .collect();
        names.sort();
        order = names;
    }
    let mut text = String::new();
    for name in order {
        if let Some(page) = zip_entry_string(&mut archive, &name) {
            let body = strip_tags(&page);
            let body = body.split_whitespace().collect::<Vec<_>>().join(" ");
            if !body.trim().is_empty() {
                text.push_str(body.trim());
                text.push_str("\n\n");
            }
        }
    }
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        return Err("No text content found in EPUB".to_string());
    }
    Ok(trimmed)
}

fn epub_opf_path<R: std::io::Read + std::io::Seek>(archive: &mut zip::ZipArchive<R>) -> Option<String> {
    let container = zip_entry_string(archive, "META-INF/container.xml")?;
    let lower = container.to_ascii_lowercase();
    let i = lower.find("full-path=")? + "full-path=".len();
    let quote = container[i..].chars().next()?;
    let rest = &container[i + 1..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

/// manifest id -> href
fn epub_manifest(opf: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for item in opf.split("<item ").skip(1) {
        let tag = item.split('>').next().unwrap_or("");
        if let (Some(id), Some(href)) = (attr(tag, "id"), attr(tag, "href")) {
            out.insert(id, href);
        }
    }
    out
}

fn epub_spine(opf: &str) -> Vec<String> {
    opf.split("<itemref ")
        .skip(1)
        .filter_map(|it| attr(it.split('>').next().unwrap_or(""), "idref"))
        .collect()
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find(name) {
        let at = from + pos;
        let before_ok = at == 0 || !lower.as_bytes()[at - 1].is_ascii_alphanumeric();
        let after = &lower[at + name.len()..];
        if before_ok && after.trim_start().starts_with('=') {
            let eq = after.find('=')? + at + name.len() + 1;
            let rest = tag[eq..].trim_start();
            let quote = rest.chars().next()?;
            if quote != '"' && quote != '\'' {
                return None;
            }
            let inner = &rest[1..];
            let end = inner.find(quote)?;
            return Some(inner[..end].to_string());
        }
        from = at + name.len();
    }
    None
}

/// Author and title from a file's own metadata, when it carries any.
#[derive(Default, Debug, PartialEq)]
pub struct DocInfo {
    pub author: Option<String>,
    pub title: Option<String>,
}

pub(crate) fn doc_info(path: &Path) -> DocInfo {
    let ext = ext_of(path);
    let clean = |s: Option<String>| s.map(|t| t.trim().to_string()).filter(|t| !t.is_empty() && t.len() <= 200);
    match ext.as_str() {
        "docx" | "odt" | "epub" => {
            let Ok(file) = std::fs::File::open(path) else { return DocInfo::default() };
            let Ok(mut archive) = zip::ZipArchive::new(file) else { return DocInfo::default() };
            let xml = match ext.as_str() {
                "docx" => zip_entry_string(&mut archive, "docProps/core.xml"),
                "odt" => zip_entry_string(&mut archive, "meta.xml"),
                _ => epub_opf_path(&mut archive).and_then(|p| zip_entry_string(&mut archive, &p)),
            };
            let Some(xml) = xml else { return DocInfo::default() };
            let author = xml_tag_text(&xml, "creator").or_else(|| xml_tag_text(&xml, "initial-creator"));
            DocInfo { author: clean(author), title: clean(xml_tag_text(&xml, "title")) }
        }
        "pdf" => {
            // The Info dictionary's literal strings, read from the raw file:
            // enough for a guess, and no parser to feed hostile input to.
            let Ok(raw) = std::fs::read(path) else { return DocInfo::default() };
            DocInfo { author: clean(pdf_info_string(&raw, b"/Author")), title: clean(pdf_info_string(&raw, b"/Title")) }
        }
        _ => DocInfo::default(),
    }
}

fn pdf_info_string(raw: &[u8], key: &[u8]) -> Option<String> {
    let mut from = 0;
    while let Some(pos) = raw[from..].windows(key.len()).position(|w| w == key) {
        let mut i = from + pos + key.len();
        while i < raw.len() && raw[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < raw.len() && raw[i] == b'(' {
            let mut out = Vec::new();
            let mut depth = 1;
            let mut j = i + 1;
            while j < raw.len() && depth > 0 {
                match raw[j] {
                    b'\\' if j + 1 < raw.len() => {
                        out.push(raw[j + 1]);
                        j += 2;
                        continue;
                    }
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                out.push(raw[j]);
                j += 1;
            }
            // UTF-16 with a byte-order mark, else treat as Latin-1/UTF-8.
            let text = if out.starts_with(&[0xFE, 0xFF]) {
                let units: Vec<u16> = out[2..].chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&units)
            } else {
                String::from_utf8_lossy(&out).into_owned()
            };
            if !text.trim().is_empty() {
                return Some(text);
            }
        }
        from = i.max(from + pos + 1);
    }
    None
}

fn norm_name(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Does the author field look like this person? Equal after normalising, or
/// one of the person's names appears in it as whole words (a first name in
/// "Ada Lovelace"; never "ann" inside "Hannah").
pub fn looks_mine(author: &str, names: &[String]) -> bool {
    let a = norm_name(author);
    if a.is_empty() {
        return false;
    }
    let a_words: Vec<&str> = a.split(' ').collect();
    names.iter().map(|n| norm_name(n)).filter(|n| n.len() >= 3).any(|n| {
        if n == a {
            return true;
        }
        let n_words: Vec<&str> = n.split(' ').collect();
        a_words.windows(n_words.len()).any(|w| w == n_words.as_slice())
    })
}

// ---------------------------------------------------------------- storage

fn db_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::profile::root(&app).map_err(|e| format!("No app data dir: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("app data dir: {e}"))?;
    Ok(dir.join("corpus.sqlite"))
}

fn open_at(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|e| format!("corpus db: {e}"))?;
    // A second writer waits its turn instead of failing the whole job.
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS documents (
           doc_id TEXT PRIMARY KEY,
           added_at INTEGER NOT NULL,
           byte_size INTEGER NOT NULL,
           chunk_count INTEGER NOT NULL,
           path_hash TEXT,
           meta_enc BLOB NOT NULL
         );
         CREATE TABLE IF NOT EXISTS grants (
           doc_id TEXT NOT NULL,
           ai_id TEXT NOT NULL,
           PRIMARY KEY (doc_id, ai_id)
         );
         CREATE TABLE IF NOT EXISTS passages (
           doc_id TEXT NOT NULL,
           idx INTEGER NOT NULL,
           text_enc BLOB NOT NULL,
           vec_enc BLOB NOT NULL,
           PRIMARY KEY (doc_id, idx)
         );
         CREATE INDEX IF NOT EXISTS grants_ai ON grants(ai_id);",
    )
    .map_err(|e| format!("corpus schema: {e}"))?;
    sync::ensure_schema(&conn)?;
    Ok(conn)
}

fn open(app: &AppHandle) -> Result<Connection, String> {
    open_at(&db_path(app)?)
}

fn data_key(hc: &State<'_, Arc<HolochainState>>) -> Result<[u8; 32], String> {
    hc.get()?.data_key()
}

/// nonce || ciphertext, so one blob column carries both.
fn enc(key: &[u8; 32], plain: &[u8]) -> Result<Vec<u8>, String> {
    let (nonce, cipher) = crate::transcript_crypto::encrypt(key, plain)?;
    let mut out = Vec::with_capacity(24 + cipher.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&cipher);
    Ok(out)
}

fn dec(key: &[u8; 32], blob: &[u8]) -> Result<Vec<u8>, String> {
    if blob.len() < 24 {
        return Err("corpus: blob too short".into());
    }
    crate::transcript_crypto::decrypt(key, &blob[..24], &blob[24..])
}

fn vec_to_bytes(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out
}

fn bytes_to_vec(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn path_hash(path: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(path.as_bytes()))
}

fn new_doc_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("d{:x}{:03x}", nanos, COUNTER.fetch_add(1, Ordering::Relaxed) & 0xfff)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------- the vector cache

struct CachedVec {
    doc_id: String,
    idx: u32,
    vec: Vec<f32>,
}

static CACHE: Mutex<Option<Arc<Vec<CachedVec>>>> = Mutex::new(None);

fn cache_invalidate() {
    if let Ok(mut g) = CACHE.lock() {
        *g = None;
    }
}

fn cache_load(conn: &Connection, key: &[u8; 32]) -> Result<Arc<Vec<CachedVec>>, String> {
    if let Ok(g) = CACHE.lock() {
        if let Some(c) = g.as_ref() {
            return Ok(c.clone());
        }
    }
    let mut stmt = conn
        .prepare("SELECT doc_id, idx, vec_enc FROM passages")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?)))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (doc_id, idx, blob) = row.map_err(|e| e.to_string())?;
        let vec = bytes_to_vec(&dec(key, &blob)?);
        out.push(CachedVec { doc_id, idx: idx as u32, vec });
    }
    let arc = Arc::new(out);
    if let Ok(mut g) = CACHE.lock() {
        *g = Some(arc.clone());
    }
    Ok(arc)
}

/// Does the library hold any passage at all (the model-change migration asks
/// before scheduling a rebuild on a fresh install).
pub fn any_passages(app: &AppHandle) -> bool {
    match open(app) {
        Ok(conn) => conn.query_row("SELECT COUNT(*) FROM passages", [], |r| r.get::<_, i64>(0)).map(|n| n > 0).unwrap_or(false),
        Err(_) => false,
    }
}

const REEMBED_JOB: &str = "re-indexing documents";

/// Re-embed every stored passage with the current embedding model (a model
/// change: the old vectors belong to another space and would score as
/// noise). Walks the table in batches, emits `corpus-reembed-progress`
/// {done, total}, invalidates the vector cache at the end. Idempotent.
#[tauri::command]
pub async fn corpus_reembed_all(
    app: AppHandle,
    hc: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
) -> Result<usize, String> {
    let key = data_key(&hc)?;
    let rows: Vec<(String, i64, String)> = {
        let conn = open(&app)?;
        let mut stmt = conn.prepare("SELECT doc_id, idx, text_enc FROM passages").map_err(|e| e.to_string())?;
        let it = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?)))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in it {
            let (doc_id, idx, blob) = row.map_err(|e| e.to_string())?;
            out.push((doc_id, idx, String::from_utf8_lossy(&dec(&key, &blob)?).into_owned()));
        }
        out
    };
    let total = rows.len();
    let mut done = 0usize;
    REEMBED_RUNNING.store(true, std::sync::atomic::Ordering::SeqCst);
    struct Running;
    impl Drop for Running {
        fn drop(&mut self) {
            REEMBED_RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
            crate::machine::done(REEMBED_JOB);
        }
    }
    let _running = Running;
    // One passage per lane of the embedding server and a breath between:
    // a question's embedding then waits one short round, not a 24-passage
    // batch (10-20: on a processor-run embedder a re-index of 6,397
    // passages held every routing question past its 15 s limit, and the
    // router fell back to keywords for the whole run).
    for batch in rows.chunks(REEMBED_BATCH) {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        // Minutes of embedding: only while the computer is idle (machine.rs).
        while !crate::machine::may_run(crate::machine::Work::Heavy, REEMBED_JOB) {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        }
        let texts: Vec<String> = batch.iter().map(|(_, _, t)| format!("{}{}", crate::embedding_model::DOC_PREFIX, t)).collect();
        let vecs = crate::llm::embed_texts(app.clone(), llm_state.clone(), texts, EMBEDDING_MODEL_FILE.to_string()).await?;
        let conn = open(&app)?;
        for ((doc_id, idx, _), v) in batch.iter().zip(vecs.iter()) {
            conn.execute(
                "UPDATE passages SET vec_enc = ?3 WHERE doc_id = ?1 AND idx = ?2",
                params![doc_id, idx, enc(&key, &vec_to_bytes(v))?],
            )
            .map_err(|e| e.to_string())?;
        }
        done += batch.len();
        let _ = app.emit("corpus-reembed-progress", serde_json::json!({ "done": done, "total": total }));
    }
    cache_invalidate();
    log::info!("[corpus] {total} passages re-embedded with {}", EMBEDDING_MODEL_FILE);
    Ok(total)
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..a.len() {
        dot += a[i] * b[i];
        na += a[i] * a[i];
        nb += b[i] * b[i];
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

// ---------------------------------------------------------------- text

/// Cut a document into passages: whole paragraphs, then oversize paragraphs
/// by sentence, tiny fragments merged into the previous passage, and the
/// last sentence of each passage repeated at the start of the next so a
/// fact split across a boundary is still findable. Ported from the
/// frontend's chunkDocumentText with the overlap made explicit.
/// A run with no sentence end that is longer than a passage (a long list, a
/// table row, a page of fragments): cut at a line end or a space, never
/// inside a word. Only a single "word" longer than `max` is cut by length.
fn split_long(run: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut len = 0usize;
    for word in run.split_inclusive(|c: char| c == ' ' || c == '\n') {
        let w = word.chars().count();
        if len + w > max && !buf.trim().is_empty() {
            out.push(buf.trim().to_string());
            buf.clear();
            len = 0;
        }
        if w > max {
            let chars: Vec<char> = word.chars().collect();
            for piece in chars.chunks(max) {
                out.push(piece.iter().collect::<String>().trim().to_string());
            }
            continue;
        }
        buf.push_str(word);
        len += w;
    }
    if !buf.trim().is_empty() {
        out.push(buf.trim().to_string());
    }
    out
}

pub fn chunk_text(text: &str, max: usize) -> Vec<String> {
    let clean = text.replace("\r\n", "\n");
    let clean = clean
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    let clean = clean.trim();
    if clean.is_empty() {
        return vec![];
    }
    let mut units: Vec<String> = Vec::new();
    for para in clean.split("\n\n") {
        let p = para.trim();
        if p.is_empty() {
            continue;
        }
        if p.chars().count() <= max {
            units.push(p.to_string());
            continue;
        }
        let mut buf = String::new();
        for sentence in split_sentences(p) {
            let s_len = sentence.chars().count();
            if !buf.is_empty() && buf.chars().count() + s_len + 1 > max {
                units.push(buf.trim().to_string());
                buf.clear();
            }
            if s_len > max {
                units.extend(split_long(sentence, max));
            } else {
                if !buf.is_empty() {
                    buf.push(' ');
                }
                buf.push_str(sentence);
            }
        }
        if !buf.trim().is_empty() {
            units.push(buf.trim().to_string());
        }
    }
    let mut chunks: Vec<String> = Vec::new();
    for u in units {
        if u.is_empty() {
            continue;
        }
        if let Some(last) = chunks.last_mut() {
            if last.chars().count() + u.chars().count() + 1 <= max {
                last.push(' ');
                last.push_str(&u);
                continue;
            }
        }
        chunks.push(u);
    }
    // Overlap: carry the previous passage's last sentence forward.
    let mut out: Vec<String> = Vec::with_capacity(chunks.len());
    for (i, c) in chunks.iter().enumerate() {
        if i == 0 {
            out.push(c.clone());
            continue;
        }
        let prev_tail = split_sentences(&chunks[i - 1]).last().map(|s| s.to_string()).unwrap_or_default();
        if !prev_tail.is_empty() && prev_tail.chars().count() < max / 3 && !c.starts_with(&prev_tail) {
            out.push(format!("{prev_tail} {c}"));
        } else {
            out.push(c.clone());
        }
    }
    out
}

fn split_sentences(p: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = p.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if (b == b'.' || b == b'!' || b == b'?') && i + 1 < bytes.len() && bytes[i + 1].is_ascii_whitespace() {
            let s = p[start..=i].trim();
            if !s.is_empty() {
                out.push(s);
            }
            start = i + 1;
        }
        i += 1;
    }
    let s = p[start..].trim();
    if !s.is_empty() {
        out.push(s);
    }
    out
}

/// Strip the overlap when reassembling a document from its passages.
fn join_passages(passages: &[String]) -> String {
    let mut out = String::new();
    for (i, p) in passages.iter().enumerate() {
        if i == 0 {
            out.push_str(p);
            continue;
        }
        let prev_tail = split_sentences(&passages[i - 1]).last().map(|s| s.to_string()).unwrap_or_default();
        let body = if !prev_tail.is_empty() && p.starts_with(&prev_tail) {
            p[prev_tail.len()..].trim_start()
        } else {
            p.as_str()
        };
        out.push_str("\n\n");
        out.push_str(body);
    }
    out
}

fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn is_document(path: &Path) -> bool {
    DOC_EXTENSIONS.contains(&ext_of(path).as_str())
}

/// What a walk found.
#[derive(Debug, Default)]
pub struct Walked {
    /// Documents that are on this computer and can be read.
    pub files: Vec<PathBuf>,
    /// Documents that are here in name only: their data is in a cloud
    /// (OneDrive, iCloud, Dropbox). Never read - reading downloads them - and
    /// never mistaken for deleted. Reported under their REAL name.
    pub online_only: Vec<PathBuf>,
}

/// Every document under the given paths: files as they are, folders walked
/// (bounded depth, hidden and build folders skipped). Order is stable.
pub fn walk(paths: &[String]) -> Vec<PathBuf> {
    walk_found(paths).files
}

/// The walk, telling apart what is here from what is only named here. Looks
/// at attributes and never at data; a cloud-only FOLDER is not listed at all
/// (on macOS listing it is what downloads it).
pub fn walk_found(paths: &[String]) -> Walked {
    fn rec(dir: &Path, depth: usize, out: &mut Walked) {
        if depth > MAX_DEPTH {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // An evicted iCloud file (macOS 13 and earlier) leaves a hidden
            // stub `.<name>.icloud`: the document is online only, not gone.
            if links::is_icloud_stub(name) {
                let real = dir.join(&name[1..name.len() - ".icloud".len()]);
                if is_document(&real) {
                    out.online_only.push(real);
                }
                continue;
            }
            if name.starts_with('.') {
                continue;
            }
            // A symlink is never followed: a link to the home directory
            // inside a dropped folder must not import the home directory.
            let Ok(meta) = std::fs::symlink_metadata(&p) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            let cloud = links::is_online_only(&meta, name);
            if meta.is_dir() {
                if !cloud && !SKIP_DIRS.contains(&name) {
                    rec(&p, depth + 1, out);
                }
            } else if is_document(&p) {
                if cloud {
                    out.online_only.push(p);
                } else {
                    out.files.push(p);
                }
            }
        }
    }
    links::never_download_on_this_thread();
    let mut out = Walked::default();
    for s in paths {
        let p = PathBuf::from(s);
        match links::file_state(&p) {
            links::FileState::OnlineOnly => out.online_only.push(p),
            _ if p.is_dir() => rec(&p, 0, &mut out),
            links::FileState::Present { .. } => out.files.push(p),
            _ => {}
        }
    }
    out
}

/// The document's text, uncapped: the attachment reader cuts at 256 KB
/// because it feeds one prompt; a library entry is read whole.
pub(crate) fn extract_text(path: &Path) -> Result<String, String> {
    let ext = ext_of(path);
    match ext.as_str() {
        "docx" | "doc" => crate::extract_docx_text(path),
        "odt" => crate::extract_odt_text(path),
        "pdf" => crate::extract_pdf_text(path),
        "epub" => extract_epub_text(path),
        "xlsx" | "xls" | "ods" => crate::extract_spreadsheet_text(path),
        "html" | "htm" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            Ok(strip_tags(&String::from_utf8_lossy(&raw)))
        }
        "md" | "markdown" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            Ok(notes::prepare_markdown(&String::from_utf8_lossy(&raw)))
        }
        _ => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            Ok(String::from_utf8_lossy(&raw).into_owned())
        }
    }
}

/// Tags out, text in. Walks CHARS, not bytes: the byte walk it replaces
/// sliced the string at byte offsets and panicked on the first multibyte
/// character (a curly quote, an accent), which hung every EPUB or HTML
/// import of real prose at "reading" (a real 10 MB EPUB, 2026-09-08).
/// Script and style bodies are skipped; the common entities are decoded.
fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut in_script = false;
    // to_ascii_lowercase keeps every byte offset, so a char boundary in
    // `html` is a char boundary in `lower`.
    let lower = html.to_ascii_lowercase();
    for (i, c) in html.char_indices() {
        let rest = &lower[i..];
        if !in_tag && (rest.starts_with("<script") || rest.starts_with("<style")) {
            in_script = true;
        }
        if in_script && (rest.starts_with("</script>") || rest.starts_with("</style>")) {
            in_script = false;
        }
        if c == '<' {
            in_tag = true;
        } else if c == '>' {
            in_tag = false;
            out.push(' ');
        } else if !in_tag && !in_script {
            out.push(c);
        }
    }
    decode_entities(&out)
}

/// The entities prose actually carries; anything else is left as written.
fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = tail.find(';').filter(|&e| e <= 10);
        let Some(e) = end else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..e];
        let decoded: Option<String> = match ent {
            "amp" => Some("&".into()),
            "lt" => Some("<".into()),
            "gt" => Some(">".into()),
            "quot" => Some("\"".into()),
            "apos" => Some("'".into()),
            "nbsp" => Some(" ".into()),
            "hellip" => Some("\u{2026}".into()),
            "mdash" => Some("\u{2014}".into()),
            "ndash" => Some("\u{2013}".into()),
            "lsquo" => Some("\u{2018}".into()),
            "rsquo" => Some("\u{2019}".into()),
            "ldquo" => Some("\u{201C}".into()),
            "rdquo" => Some("\u{201D}".into()),
            _ => ent
                .strip_prefix('#')
                .and_then(|n| {
                    if let Some(h) = n.strip_prefix('x').or_else(|| n.strip_prefix('X')) {
                        u32::from_str_radix(h, 16).ok()
                    } else {
                        n.parse::<u32>().ok()
                    }
                })
                .and_then(char::from_u32)
                .map(|c| c.to_string()),
        };
        match decoded {
            Some(d) => {
                out.push_str(&d);
                rest = &tail[e + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A reader that stops unexpectedly must fail THIS file, never hang the
/// whole import: the command's future would otherwise die with the panic
/// and the drop zone would say "reading" forever.
pub(crate) fn extract_text_safe(path: &Path) -> Result<String, String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| extract_text(path))) {
        Ok(r) => r,
        Err(_) => Err("the reader stopped unexpectedly on this file".to_string()),
    }
}

// ---------------------------------------------------------------- import

static CANCEL: AtomicBool = AtomicBool::new(false);

/// The library does ONE job at a time - an import, a folder check, a search
/// for missing files, a relink - each with its own Stop. A second job asked
/// for while one runs is refused with the running job's name, never queued
/// behind it in silence and never run beside it (two writers racing the
/// same store, two progress bars over one list).
static LIBRARY_JOB: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

pub(crate) struct JobGuard;
impl Drop for JobGuard {
    fn drop(&mut self) {
        *LIBRARY_JOB.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Take the library for `what` ("adding documents", "a folder check", ...),
/// or say which job has it.
pub(crate) fn begin_job(what: &'static str) -> Result<JobGuard, String> {
    let mut slot = LIBRARY_JOB.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(running) = *slot {
        return Err(format!("The library is busy with {running} - wait for it to finish, or stop it first."));
    }
    *slot = Some(what);
    Ok(JobGuard)
}
/// The job the library is doing now, when it is doing one. Work nobody
/// waits on (a card for each new document) holds off while this answers:
/// reading a folder and writing cards would share the same processor.
#[tauri::command]
pub fn corpus_busy() -> Option<&'static str> {
    *LIBRARY_JOB.lock().unwrap_or_else(|e| e.into_inner())
}

/// One relink pass at a time (the restore starts one, the notice may too).

#[derive(Serialize, Clone)]
struct Progress {
    phase: &'static str,
    file: String,
    done: usize,
    total: usize,
    added: usize,
    failed: usize,
    /// Inside one document: pieces embedded so far, of how many. A book is
    /// thousands of pieces; without this the row reads as stuck.
    #[serde(default)]
    pieces_done: usize,
    #[serde(default)]
    pieces_total: usize,
    /// The AI the documents are being given to; empty for a re-read, which
    /// fills records whichever AIs hold them.
    #[serde(default)]
    ai_id: String,
}

fn emit_progress(app: &AppHandle, p: &Progress) {
    let _ = app.emit("corpus-progress", p);
}

fn insert_document(
    conn: &mut Connection,
    key: &[u8; 32],
    meta: &DocMeta,
    byte_size: i64,
    passages: &[String],
    vectors: &[Vec<f32>],
    ai_id: &str,
) -> Result<DocRecord, String> {
    let doc_id = new_doc_id();
    let added_at = now_secs();
    let meta_json = serde_json::to_vec(meta).map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    tx.execute(
        "INSERT INTO documents (doc_id, added_at, byte_size, chunk_count, path_hash, meta_enc) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            doc_id,
            added_at,
            byte_size,
            passages.len() as i64,
            meta.path.as_deref().map(path_hash),
            enc(key, &meta_json)?
        ],
    )
    .map_err(|e| e.to_string())?;
    for (i, (text, vec)) in passages.iter().zip(vectors.iter()).enumerate() {
        tx.execute(
            "INSERT INTO passages (doc_id, idx, text_enc, vec_enc) VALUES (?1, ?2, ?3, ?4)",
            params![doc_id, i as i64, enc(key, text.as_bytes())?, enc(key, &vec_to_bytes(vec))?],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![doc_id, ai_id])
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(DocRecord {
        doc_id,
        added_at,
        byte_size,
        chunk_count: passages.len() as i64,
        meta: meta.clone(),
        ai_ids: vec![ai_id.to_string()],
        link: DocLink::default(),
    })
}

fn already_have(conn: &Connection, path: &str) -> Result<Option<String>, String> {
    conn.query_row(
        "SELECT doc_id FROM documents WHERE path_hash = ?1",
        params![path_hash(path)],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

/// Add files and folders to the library and grant them to one AI. Reads,
/// cuts, embeds and stores one document at a time, reporting progress on
/// `corpus-progress`; `corpus_cancel` stops after the current document.
#[tauri::command]
pub async fn corpus_import(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
    paths: Vec<String>,
    ai_id: String,
    // The person's names (display name, username, what they told an AI)
    // for the Mine guess; the tag stays flippable on the row.
    names: Option<Vec<String>>,
) -> Result<ImportReport, String> {
    let _job = begin_job("adding documents")?;
    CANCEL.store(false, Ordering::SeqCst);
    let names = names.unwrap_or_default();
    let key = data_key(&hc_state)?;
    let found = walk_found(&paths);
    let files = found.files;
    let total = files.len();
    let mut report = ImportReport::default();
    // Named here, stored in a cloud: reading one would download it, so it is
    // said plainly instead.
    for p in &found.online_only {
        let file = p.file_name().and_then(|s| s.to_str()).unwrap_or("document").to_string();
        report.failed.push(ImportFailure { file, reason: "is online only - it is kept in a cloud drive; make it available on this computer first".into() });
    }
    let known = links::known_folders(&app);
    let mut conn = open(&app)?;
    // Records restored from a backup without their text: a dropped file
    // that matches one goes back into that record (its card, Mine flag and
    // grants kept) instead of becoming a second document. The files can
    // come from anywhere - this is the re-read path for dropped files.
    let mut waiting = waiting_records(&conn, &key)?;
    let embed_model = EMBEDDING_MODEL_FILE.to_string();
    for (n, path) in files.iter().enumerate() {
        if CANCEL.load(Ordering::SeqCst) {
            report.cancelled = true;
            break;
        }
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("document").to_string();
        let path_str = path.to_string_lossy().to_string();
        emit_progress(&app, &Progress { phase: "reading", file: name.clone(), done: n, total, added: report.added.len(), failed: report.failed.len(), pieces_done: 0, pieces_total: 0, ai_id: ai_id.clone() });
        if let Some(existing) = already_have(&conn, &path_str)? {
            // Same file again: make sure this AI has it, count it, move on.
            conn.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![existing, ai_id])
                .map_err(|e| e.to_string())?;
            report.already += 1;
            continue;
        }
        let size = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(-1);
        let waiting_match = match_waiting(&waiting, &name, size);
        let text = match extract_text_safe(path) {
            Ok(t) => t,
            Err(e) => {
                report.failed.push(ImportFailure { file: name, reason: e });
                continue;
            }
        };
        let passages = chunk_text(&text, PASSAGE_CHARS);
        if passages.is_empty() {
            report.failed.push(ImportFailure { file: name, reason: "no readable text (a scanned PDF or an empty file)".into() });
            continue;
        }
        emit_progress(&app, &Progress { phase: "embedding", file: name.clone(), done: n, total, added: report.added.len(), failed: report.failed.len(), pieces_done: 0, pieces_total: 0, ai_id: ai_id.clone() });
        let mut vectors: Vec<Vec<f32>> = Vec::with_capacity(passages.len());
        let mut failed = None;
        let embed_started = std::time::Instant::now();
        for batch in passages.chunks(EMBED_BATCH) {
            if CANCEL.load(Ordering::SeqCst) {
                break;
            }
            match crate::llm::embed_texts(app.clone(), llm_state.clone(), batch.iter().map(|t| format!("{}{}", crate::embedding_model::DOC_PREFIX, t)).collect(), embed_model.clone()).await {
                Ok(v) => vectors.extend(v),
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
            emit_progress(&app, &Progress { phase: "embedding", file: name.clone(), done: n, total, added: report.added.len(), failed: report.failed.len(), pieces_done: vectors.len(), pieces_total: passages.len(), ai_id: ai_id.clone() });
        }
        log::info!(
            "[corpus] {}: {} pieces embedded in {:.1} s{}",
            crate::report_scrub::nth("document", &name),
            vectors.len(),
            embed_started.elapsed().as_secs_f64(),
            if failed.is_some() { " (stopped on an error)" } else { "" }
        );
        if let Some(e) = failed {
            report.failed.push(ImportFailure { file: name, reason: format!("embedding: {e}") });
            continue;
        }
        if vectors.len() != passages.len() {
            report.cancelled = true;
            break;
        }
        if let Some(i) = waiting_match {
            let (doc_id, _, meta) = waiting.remove(i);
            store_reread(&mut conn, &key, &doc_id, meta, &path_str, size.max(0), &passages, &vectors)?;
            conn.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![doc_id, ai_id])
                .map_err(|e| e.to_string())?;
            report.reread += 1;
            continue;
        }
        let byte_size = if size >= 0 { size } else { text.len() as i64 };
        let info = doc_info(path);
        let mine = info.author.as_deref().map(|a| looks_mine(a, &names)).unwrap_or(false);
        let meta = DocMeta {
            filename: name.clone(),
            path: Some(path_str),
            author: info.author,
            title: info.title,
            mine,
            content_id: links::content_id(path).ok().flatten(),
            anchor: links::anchor_among(path, &known),
            ..Default::default()
        };
        match insert_document(&mut conn, &key, &meta, byte_size, &passages, &vectors, &ai_id) {
            Ok(rec) => {
                // Given by the person's own hand: linked to its file, and
                // never removed without them (sync.rs, rule 4).
                let _ = sync::mark_origin(&conn, &rec.doc_id, "given", path);
                report.added.push(rec)
            }
            Err(e) => report.failed.push(ImportFailure { file: name, reason: e }),
        }
    }
    cache_invalidate();
    emit_progress(&app, &Progress { phase: "done", file: String::new(), done: total, total, added: report.added.len(), failed: report.failed.len(), pieces_done: 0, pieces_total: 0, ai_id: ai_id.clone() });
    log::info!(
        "[corpus] import for AI {}: {} added, {} read again, {} failed, {} already, cancelled={}",
        &ai_id[..8.min(ai_id.len())],
        report.added.len(),
        report.reread,
        report.failed.len(),
        report.already,
        report.cancelled
    );
    Ok(report)
}

/// Records restored without their text: (doc_id, byte_size, meta).
fn waiting_records(conn: &Connection, key: &[u8; 32]) -> Result<Vec<(String, i64, DocMeta)>, String> {
    let mut stmt = conn
        .prepare("SELECT doc_id, byte_size, meta_enc FROM documents WHERE chunk_count = 0")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?)))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (id, size, blob) = row.map_err(|e| e.to_string())?;
        let meta: DocMeta = serde_json::from_slice(&dec(key, &blob)?).map_err(|e| e.to_string())?;
        out.push((id, size, meta));
    }
    Ok(out)
}

/// Which waiting record a file on disk belongs to: same name (case-
/// insensitive) and the same size wins; a same-name record with a
/// different size is taken only when it is the only candidate.
pub fn match_waiting(waiting: &[(String, i64, DocMeta)], name: &str, size: i64) -> Option<usize> {
    let lower = name.to_lowercase();
    let by_name: Vec<usize> = waiting
        .iter()
        .enumerate()
        .filter(|(_, (_, _, m))| m.filename.to_lowercase() == lower)
        .map(|(i, _)| i)
        .collect();
    by_name
        .iter()
        .copied()
        .find(|&i| waiting[i].1 == size)
        .or_else(|| if by_name.len() == 1 { Some(by_name[0]) } else { None })
}

/// Put a re-read document's passages and vectors under its EXISTING record:
/// the id, the card, the Mine flag and every grant stay; the path and the
/// piece count are set.
#[allow(clippy::too_many_arguments)]
fn store_reread(
    conn: &mut Connection,
    key: &[u8; 32],
    doc_id: &str,
    mut meta: DocMeta,
    path_str: &str,
    size: i64,
    passages: &[String],
    vectors: &[Vec<f32>],
) -> Result<(), String> {
    meta.path = Some(path_str.to_string());
    let meta_json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM passages WHERE doc_id = ?1", params![doc_id]).map_err(|e| e.to_string())?;
    for (idx, (text, vec)) in passages.iter().zip(vectors.iter()).enumerate() {
        tx.execute(
            "INSERT INTO passages (doc_id, idx, text_enc, vec_enc) VALUES (?1, ?2, ?3, ?4)",
            params![doc_id, idx as i64, enc(key, text.as_bytes())?, enc(key, &vec_to_bytes(vec))?],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.execute(
        "UPDATE documents SET chunk_count = ?2, byte_size = ?3, path_hash = ?4, meta_enc = ?5 WHERE doc_id = ?1",
        params![doc_id, passages.len() as i64, size, path_hash(path_str), enc(key, &meta_json)?],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct RereadReport {
    /// Documents that got their text back.
    pub restored: usize,
    /// Files in the folder that matched no waiting record.
    pub unmatched: usize,
    /// Records still waiting for their file after this pass.
    pub remaining: usize,
    pub failed: Vec<ImportFailure>,
    pub cancelled: bool,
}

/// The same path under this machine's home folder: `/home/old/Documents/a.pdf`,
/// `/Users/old/Documents/a.pdf` or `C:\Users\old\Documents\a.pdf` become
/// `<home>/Documents/a.pdf`. None when the path is not under a home folder.
pub(crate) fn translate_home(old: &str, home: &Path) -> Option<PathBuf> {
    let norm = old.replace('\\', "/");
    let rest = if let Some(r) = norm.strip_prefix("/home/").or_else(|| norm.strip_prefix("/Users/")) {
        r.split_once('/').map(|(_, rest)| rest)?
    } else if norm.len() > 3 && norm.as_bytes()[1] == b':' && norm[2..].to_lowercase().starts_with("/users/") {
        norm[9..].split_once('/').map(|(_, rest)| rest)?
    } else {
        return None;
    };
    if rest.is_empty() {
        return None;
    }
    let mut p = home.to_path_buf();
    for part in rest.split('/').filter(|s| !s.is_empty()) {
        p.push(part);
    }
    Some(p)
}

/// Where each waiting record's file is now, if anywhere: its last known
/// path, then that path under this machine's home folder. A candidate must
/// carry the record's file name; a size match wins over a name-only match.
pub(crate) fn relink_candidates(waiting: &[(String, i64, DocMeta)], home: Option<&Path>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, size, meta) in waiting {
        let Some(old) = meta.path.as_deref() else { continue };
        let mut options: Vec<PathBuf> = vec![PathBuf::from(old)];
        if let Some(h) = home {
            if let Some(t) = translate_home(old, h) {
                if t != options[0] {
                    options.push(t);
                }
            }
        }
        let mut best: Option<(bool, PathBuf)> = None;
        for p in options {
            if !p.is_file() {
                continue;
            }
            let same_name = p
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(&meta.filename))
                .unwrap_or(false);
            if !same_name {
                continue;
            }
            let same_size = std::fs::metadata(&p).map(|m| m.len() as i64 == *size).unwrap_or(false);
            if same_size {
                best = Some((true, p));
                break;
            }
            if best.is_none() {
                best = Some((false, p));
            }
        }
        if let Some((_, p)) = best {
            let s = p.to_string_lossy().to_string();
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

/// Look for every waiting record's file where it was last seen and read
/// the ones that are there, with no one asked - like a video editor that
/// relinks media on open and asks only for what moved. The restore starts
/// this once its records are in; the library notice tries it again when
/// it shows, so a file put back later is picked up on the next visit.
#[tauri::command]
pub async fn corpus_relink(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
) -> Result<RereadReport, String> {
    // Started by the app itself after a restore: a busy library means
    // "not now", not an error to show.
    let Ok(_job) = begin_job("finding documents' files") else { return Ok(RereadReport::default()) };
    relink_inner(app, hc_state, llm_state).await
}

async fn relink_inner(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
) -> Result<RereadReport, String> {
    let key = data_key(&hc_state)?;
    let waiting = waiting_records(&open(&app)?, &key)?;
    if waiting.is_empty() {
        return Ok(RereadReport::default());
    }
    let home = app.path().home_dir().ok();
    let found = relink_candidates(&waiting, home.as_deref());
    log::info!("[corpus] relink: {} of {} waiting document(s) found where they were", found.len(), waiting.len());
    if found.is_empty() {
        return Ok(RereadReport { remaining: waiting.len(), ..Default::default() });
    }
    reread_paths(app, hc_state, llm_state, found).await
}

/// After a restore the records are back (name, card, flags, grants) with no
/// passages: the backup never carries them. The person points at the files
/// or the folder they live in; each file that matches a waiting record by
/// name (same size preferred) is read and embedded into that record,
/// keeping its id, its card, its Mine flag and every AI's grant.
#[tauri::command]
pub async fn corpus_reread(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
    paths: Vec<String>,
) -> Result<RereadReport, String> {
    reread_paths(app, hc_state, llm_state, paths).await
}

async fn reread_paths(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    llm_state: State<'_, crate::llm::LLMState>,
    paths: Vec<String>,
) -> Result<RereadReport, String> {
    let _job = begin_job("reading documents again")?;
    CANCEL.store(false, Ordering::SeqCst);
    let key = data_key(&hc_state)?;
    let mut conn = open(&app)?;
    let mut waiting = waiting_records(&conn, &key)?;
    let mut report = RereadReport::default();
    if waiting.is_empty() {
        return Ok(report);
    }
    let files = walk(&paths);
    let total = files.len();
    let embed_model = EMBEDDING_MODEL_FILE.to_string();
    for (n, path) in files.iter().enumerate() {
        if CANCEL.load(Ordering::SeqCst) {
            report.cancelled = true;
            break;
        }
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("document").to_string();
        let size = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(-1);
        let Some(i) = match_waiting(&waiting, &name, size) else {
            report.unmatched += 1;
            continue;
        };
        emit_progress(&app, &Progress { phase: "reading", file: name.clone(), done: n, total, added: report.restored, failed: report.failed.len(), pieces_done: 0, pieces_total: 0, ai_id: String::new() });
        let text = match extract_text_safe(path) {
            Ok(t) => t,
            Err(e) => {
                report.failed.push(ImportFailure { file: name, reason: e });
                continue;
            }
        };
        let passages = chunk_text(&text, PASSAGE_CHARS);
        if passages.is_empty() {
            report.failed.push(ImportFailure { file: name, reason: "no readable text".into() });
            continue;
        }
        emit_progress(&app, &Progress { phase: "embedding", file: name.clone(), done: n, total, added: report.restored, failed: report.failed.len(), pieces_done: 0, pieces_total: 0, ai_id: String::new() });
        let mut vectors: Vec<Vec<f32>> = Vec::with_capacity(passages.len());
        let mut failed = None;
        let embed_started = std::time::Instant::now();
        for batch in passages.chunks(EMBED_BATCH) {
            if CANCEL.load(Ordering::SeqCst) {
                break;
            }
            match crate::llm::embed_texts(app.clone(), llm_state.clone(), batch.iter().map(|t| format!("{}{}", crate::embedding_model::DOC_PREFIX, t)).collect(), embed_model.clone()).await {
                Ok(v) => vectors.extend(v),
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
            emit_progress(&app, &Progress { phase: "embedding", file: name.clone(), done: n, total, added: report.restored, failed: report.failed.len(), pieces_done: vectors.len(), pieces_total: passages.len(), ai_id: String::new() });
        }
        log::info!(
            "[corpus] {}: {} pieces embedded in {:.1} s{}",
            crate::report_scrub::nth("document", &name),
            vectors.len(),
            embed_started.elapsed().as_secs_f64(),
            if failed.is_some() { " (stopped on an error)" } else { "" }
        );
        if let Some(e) = failed {
            report.failed.push(ImportFailure { file: name, reason: format!("embedding: {e}") });
            continue;
        }
        if vectors.len() != passages.len() {
            report.cancelled = true;
            break;
        }
        let (doc_id, _, meta) = waiting.remove(i);
        let path_str = path.to_string_lossy().to_string();
        store_reread(&mut conn, &key, &doc_id, meta, &path_str, size.max(0), &passages, &vectors)?;
        report.restored += 1;
    }
    report.remaining = waiting.len();
    cache_invalidate();
    emit_progress(&app, &Progress { phase: "done", file: String::new(), done: total, total, added: report.restored, failed: report.failed.len(), pieces_done: 0, pieces_total: 0, ai_id: String::new() });
    log::info!(
        "[corpus] re-read: {} restored, {} unmatched, {} failed, {} still waiting, cancelled={}",
        report.restored, report.unmatched, report.failed.len(), report.remaining, report.cancelled
    );
    Ok(report)
}

#[tauri::command]
pub fn corpus_cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Bring a document in from the old per-AI store (text + vectors already
/// known) - the one-time migration, driven by the frontend.
#[tauri::command]
pub fn corpus_import_prepared(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    ai_id: String,
    filename: String,
    byte_size: i64,
    passages: Vec<String>,
    vectors: Vec<Vec<f32>>,
) -> Result<DocRecord, String> {
    if passages.is_empty() || passages.len() != vectors.len() {
        return Err("corpus: passages and vectors must match".into());
    }
    let key = data_key(&hc_state)?;
    let mut conn = open(&app)?;
    let meta = DocMeta { filename, ..Default::default() };
    let rec = insert_document(&mut conn, &key, &meta, byte_size, &passages, &vectors, &ai_id)?;
    cache_invalidate();
    Ok(rec)
}

// ---------------------------------------------------------------- records

fn read_records(conn: &Connection, key: &[u8; 32], ai_id: Option<&str>) -> Result<Vec<DocRecord>, String> {
    let mut stmt = conn
        .prepare("SELECT doc_id, added_at, byte_size, chunk_count, meta_enc, offline_since, online_only, reread_at, folder_id, held_on FROM documents ORDER BY added_at DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Vec<u8>>(4)?,
                DocLink {
                    offline_since: r.get::<_, Option<i64>>(5)?,
                    online_only: r.get::<_, Option<i64>>(6)?.unwrap_or(0) != 0,
                    reread_at: r.get::<_, Option<i64>>(7)?,
                    in_folder: r.get::<_, Option<String>>(8)?.is_some(),
                    // Only while the text is missing: once read here, the
                    // document is this machine's too.
                    held_on: if r.get::<_, i64>(3)? == 0 { r.get::<_, Option<String>>(9)? } else { None },
                },
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (doc_id, added_at, byte_size, chunk_count, meta_enc, link) = row.map_err(|e| e.to_string())?;
        let meta: DocMeta = serde_json::from_slice(&dec(key, &meta_enc)?).map_err(|e| e.to_string())?;
        let mut g = conn.prepare("SELECT ai_id FROM grants WHERE doc_id = ?1").map_err(|e| e.to_string())?;
        let ai_ids: Vec<String> = g
            .query_map(params![doc_id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        if let Some(want) = ai_id {
            if !ai_ids.iter().any(|a| a == want) {
                continue;
            }
        }
        out.push(DocRecord { doc_id, added_at, byte_size, chunk_count, meta, ai_ids, link });
    }
    Ok(out)
}

/// The library, or the part of it one AI may draw on.
#[tauri::command]
pub fn corpus_documents(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    ai_id: Option<String>,
) -> Result<Vec<DocRecord>, String> {
    let key = data_key(&hc_state)?;
    let conn = open(&app)?;
    read_records(&conn, &key, ai_id.as_deref())
}

pub(crate) fn delete_document(conn: &Connection, doc_id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM passages WHERE doc_id = ?1", params![doc_id]).map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM grants WHERE doc_id = ?1", params![doc_id]).map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM documents WHERE doc_id = ?1", params![doc_id]).map_err(|e| e.to_string())?;
    Ok(())
}

/// Every document `from_ai` may read, `to_ai` may read too (an AI and the
/// twin folded into it are one AI to the person). Returns how many grants
/// were added.
pub(crate) fn share_grants(app: &AppHandle, from_ai: &str, to_ai: &str) -> Result<usize, String> {
    let conn = open(app)?;
    let n = share_grants_in(&conn, from_ai, to_ai)?;
    if n > 0 {
        cache_invalidate();
    }
    Ok(n)
}

fn share_grants_in(conn: &Connection, from_ai: &str, to_ai: &str) -> Result<usize, String> {
    conn.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) SELECT doc_id, ?2 FROM grants WHERE ai_id = ?1", params![from_ai, to_ai])
        .map_err(|e| e.to_string())
}

/// Grant or withhold one document for one AI. Withholding the last grant
/// removes the document from the library (nothing could read it anyway).
#[tauri::command]
pub fn corpus_grant(
    app: AppHandle,
    doc_id: String,
    ai_id: String,
    on: bool,
) -> Result<(), String> {
    let conn = open(&app)?;
    if on {
        conn.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![doc_id, ai_id])
            .map_err(|e| e.to_string())?;
    } else {
        conn.execute("DELETE FROM grants WHERE doc_id = ?1 AND ai_id = ?2", params![doc_id, ai_id])
            .map_err(|e| e.to_string())?;
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM grants WHERE doc_id = ?1", params![doc_id], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if left == 0 {
            delete_document(&conn, &doc_id)?;
            cache_invalidate();
        }
    }
    Ok(())
}

/// Remove a document from the library for every AI.
#[tauri::command]
pub fn corpus_delete(app: AppHandle, doc_id: String) -> Result<(), String> {
    let conn = open(&app)?;
    delete_document(&conn, &doc_id)?;
    cache_invalidate();
    Ok(())
}

fn update_meta<F: FnOnce(&mut DocMeta)>(app: &AppHandle, key: &[u8; 32], doc_id: &str, f: F) -> Result<DocMeta, String> {
    let conn = open(app)?;
    let blob: Vec<u8> = conn
        .query_row("SELECT meta_enc FROM documents WHERE doc_id = ?1", params![doc_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let mut meta: DocMeta = serde_json::from_slice(&dec(key, &blob)?).map_err(|e| e.to_string())?;
    f(&mut meta);
    let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
    conn.execute("UPDATE documents SET meta_enc = ?1 WHERE doc_id = ?2", params![enc(key, &json)?, doc_id])
        .map_err(|e| e.to_string())?;
    Ok(meta)
}

/// Flip "written by me".
#[tauri::command]
pub fn corpus_set_mine(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    doc_id: String,
    mine: bool,
) -> Result<DocMeta, String> {
    let key = data_key(&hc_state)?;
    update_meta(&app, &key, &doc_id, |m| m.mine = mine)
}

/// Store a summary written on the device.
#[tauri::command]
pub fn corpus_set_summary(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    doc_id: String,
    summary: Option<String>,
) -> Result<DocMeta, String> {
    let key = data_key(&hc_state)?;
    update_meta(&app, &key, &doc_id, |m| m.summary = summary)
}

// ---------------------------------------------------------------- recall + whole document

/// The passages one AI may draw on that best match a question, scored by
/// meaning. Grouped so the caller can name the documents; no relative
/// margin, so a document's further passages are not dropped for scoring
/// below its best one.
#[tauri::command]
pub fn corpus_recall(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    ai_id: String,
    query: Vec<f32>,
    max_passages: usize,
) -> Result<Vec<RecallHit>, String> {
    if query.is_empty() || max_passages == 0 {
        return Ok(vec![]);
    }
    let key = data_key(&hc_state)?;
    let conn = open(&app)?;
    let mut g = conn.prepare("SELECT doc_id FROM grants WHERE ai_id = ?1").map_err(|e| e.to_string())?;
    let allowed: std::collections::HashSet<String> = g
        .query_map(params![ai_id], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();
    if allowed.is_empty() {
        return Ok(vec![]);
    }
    let cache = cache_load(&conn, &key)?;
    let mut scored: Vec<(f32, &CachedVec)> = cache
        .iter()
        .filter(|c| allowed.contains(&c.doc_id))
        .map(|c| (cosine(&query, &c.vec), c))
        .filter(|(s, _)| *s >= RECALL_THRESHOLD)
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let above = scored.len();
    // What the person chose not to have used (a line, a note, a folder)
    // is passed over, and the next best takes its place.
    let not_used: Vec<crate::memory_notes::DocUse> =
        crate::memory_notes::doc_uses(&crate::memory_rows::read_cache(&app, &key, crate::memory_items::SCOPE)).into_iter().map(|(_, u)| u).collect();
    if !not_used.is_empty() {
        let mut kept = Vec::with_capacity(max_passages);
        for (score, c) in scored {
            if kept.len() >= max_passages {
                break;
            }
            let Some(doc) = note_doc_in(&conn, &key, &c.doc_id)? else { continue };
            let text = note_passage_in(&conn, &key, &c.doc_id, c.idx)?.unwrap_or_default();
            if !crate::memory_notes::not_used(&not_used, &c.doc_id, doc.content_id.as_deref(), doc.path.as_deref(), &text) {
                kept.push((score, c));
            }
        }
        scored = kept;
    }
    scored.truncate(max_passages);
    // Counts and scores only - never a filename or a passage in the log.
    let docs: std::collections::HashSet<&str> = scored.iter().map(|(_, c)| c.doc_id.as_str()).collect();
    log::info!(
        "[corpus] recall for AI {}: {} passage(s) from {} document(s) (of {} above {:.2}; top {:.2}; {} granted, {} in cache)",
        &ai_id[..8.min(ai_id.len())],
        scored.len(),
        docs.len(),
        above,
        RECALL_THRESHOLD,
        scored.first().map(|s| s.0).unwrap_or(0.0),
        allowed.len(),
        cache.len()
    );
    let mut out = Vec::with_capacity(scored.len());
    for (score, c) in scored {
        let text_blob: Vec<u8> = conn
            .query_row(
                "SELECT text_enc FROM passages WHERE doc_id = ?1 AND idx = ?2",
                params![c.doc_id, c.idx as i64],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let (meta_blob, mtime, reread_at, added_at): (Vec<u8>, Option<i64>, Option<i64>, i64) = conn
            .query_row("SELECT meta_enc, mtime, reread_at, added_at FROM documents WHERE doc_id = ?1", params![c.doc_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(|e| e.to_string())?;
        let meta: DocMeta = serde_json::from_slice(&dec(&key, &meta_blob)?).map_err(|e| e.to_string())?;
        out.push(RecallHit {
            as_of: hit_date(mtime, reread_at, added_at),
            doc_id: c.doc_id.clone(),
            filename: meta.filename,
            idx: c.idx,
            // A passage is handed to a model: a password or key in the
            // document stays in the document.
            text: crate::secret_mask::hand_on(&String::from_utf8_lossy(&dec(&key, &text_blob)?)).text,
            score,
            mine: meta.mine,
        });
    }
    Ok(out)
}

/// A document as memory's notes follow it.
pub(crate) struct NoteDoc {
    pub name: String,
    pub path: Option<String>,
    pub content_id: Option<String>,
    /// When its file last changed (seconds).
    pub changed: i64,
    /// Its file cannot be found right now.
    pub offline: bool,
}

fn note_doc_in(conn: &Connection, key: &[u8; 32], doc_id: &str) -> Result<Option<NoteDoc>, String> {
    use rusqlite::OptionalExtension;
    let row: Option<(Vec<u8>, Option<i64>, Option<i64>, i64, Option<i64>)> = conn
        .query_row("SELECT meta_enc, mtime, reread_at, added_at, offline_since FROM documents WHERE doc_id = ?1", params![doc_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((meta_blob, mtime, reread_at, added_at, offline_since)) = row else { return Ok(None) };
    let meta: DocMeta = serde_json::from_slice(&dec(key, &meta_blob)?).map_err(|e| e.to_string())?;
    Ok(Some(NoteDoc { name: meta.filename, path: meta.path, content_id: meta.content_id, changed: hit_date(mtime, reread_at, added_at), offline: offline_since.is_some() }))
}

fn note_passage_in(conn: &Connection, key: &[u8; 32], doc_id: &str, idx: u32) -> Result<Option<String>, String> {
    use rusqlite::OptionalExtension;
    let blob: Option<Vec<u8>> = conn
        .query_row("SELECT text_enc FROM passages WHERE doc_id = ?1 AND idx = ?2", params![doc_id, idx as i64], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    blob.map(|b| dec(key, &b).map(|t| String::from_utf8_lossy(&t).into_owned())).transpose()
}

/// A document by its id, or `None` when the library no longer holds it.
pub(crate) fn note_doc(app: &AppHandle, key: &[u8; 32], doc_id: &str) -> Result<Option<NoteDoc>, String> {
    note_doc_in(&open(app)?, key, doc_id)
}

/// One passage of a document, as it reads in the library.
pub(crate) fn note_passage(app: &AppHandle, key: &[u8; 32], doc_id: &str, idx: u32) -> Result<Option<String>, String> {
    note_passage_in(&open(app)?, key, doc_id, idx)
}

/// Every passage of a document, in order.
pub(crate) fn note_text(app: &AppHandle, key: &[u8; 32], doc_id: &str) -> Result<String, String> {
    let conn = open(app)?;
    let mut stmt = conn.prepare("SELECT text_enc FROM passages WHERE doc_id = ?1 ORDER BY idx").map_err(|e| e.to_string())?;
    let mut passages: Vec<String> = Vec::new();
    for row in stmt.query_map(params![doc_id], |r| r.get::<_, Vec<u8>>(0)).map_err(|e| e.to_string())? {
        passages.push(String::from_utf8_lossy(&dec(key, &row.map_err(|e| e.to_string())?)?).into_owned());
    }
    Ok(passages.join("\n"))
}

#[derive(Serialize)]
pub struct DocumentText {
    pub doc_id: String,
    pub filename: String,
    pub text: String,
    pub truncated: bool,
    pub chunk_count: i64,
}

/// The whole document, reassembled from its passages in order with the
/// overlap removed, capped at `max_chars` (the caller sizes it to the
/// model's reading room).
#[tauri::command]
pub fn corpus_document_text(
    app: AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
    doc_id: String,
    max_chars: usize,
) -> Result<DocumentText, String> {
    let key = data_key(&hc_state)?;
    let conn = open(&app)?;
    let (meta_blob, chunk_count): (Vec<u8>, i64) = conn
        .query_row(
            "SELECT meta_enc, chunk_count FROM documents WHERE doc_id = ?1",
            params![doc_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    let meta: DocMeta = serde_json::from_slice(&dec(&key, &meta_blob)?).map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare("SELECT text_enc FROM passages WHERE doc_id = ?1 ORDER BY idx")
        .map_err(|e| e.to_string())?;
    let mut passages: Vec<String> = Vec::new();
    for row in stmt.query_map(params![doc_id], |r| r.get::<_, Vec<u8>>(0)).map_err(|e| e.to_string())? {
        let blob = row.map_err(|e| e.to_string())?;
        passages.push(String::from_utf8_lossy(&dec(&key, &blob)?).into_owned());
    }
    let mut text = join_passages(&passages);
    let mut truncated = false;
    if text.chars().count() > max_chars {
        text = text.chars().take(max_chars).collect();
        truncated = true;
    }
    Ok(DocumentText { doc_id, filename: meta.filename, text, truncated, chunk_count })
}

// ---------------------------------------------------------------- backup

/// What the Vault backup carries: the records and grants, never the
/// passages or vectors (re-derivable from the person's own files).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct CorpusRecords {
    pub version: u32,
    pub documents: Vec<DocRecord>,
    /// Folders kept in sync, so another machine (or this one after a
    /// restore) picks them up again. Each carries an anchor (well-known
    /// folder + relative path) beside its path: the path is this machine's,
    /// the anchor maps onto any. A backup from before this field has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<FolderBackup>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct FolderBackup {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<links::Anchor>,
    pub ai_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

pub(crate) fn records_for_backup(app: &AppHandle, key: &[u8; 32]) -> Result<CorpusRecords, String> {
    let conn = open(app)?;
    let mut records = records_from(&conn, key)?;
    let places = links::known_folders(app);
    records.folders = sync::folders_for_backup(&conn, key)?
        .into_iter()
        .map(|m| FolderBackup {
            anchor: links::anchor_among(Path::new(&m.path), &places),
            path: m.path,
            ai_ids: m.ai_ids,
            kind: m.kind,
        })
        .collect();
    Ok(records)
}

fn records_from(conn: &Connection, key: &[u8; 32]) -> Result<CorpusRecords, String> {
    // The path rides along: after a restore the file is looked for where
    // it was last seen (and under this machine's home folder when the old
    // one differs) before anyone is asked to point at it.
    // A record held on another device is that device's to back up, not
    // ours: carrying it would tell a third device it lives here.
    let documents: Vec<DocRecord> = read_records(conn, key, None)?.into_iter().filter(|d| d.link.held_on.is_none()).collect();
    Ok(CorpusRecords { version: 1, documents, folders: Vec::new() })
}

/// Restore records from a backup: documents that are not here yet come back
/// with their summary, flags and grants and no passages ("Re-read from
/// folder" brings those back). Existing documents keep what they have.
pub(crate) fn restore_records(app: &AppHandle, key: &[u8; 32], records: &CorpusRecords) -> Result<usize, String> {
    restore_records_into(&mut open(app)?, key, records)
}

fn restore_records_into(conn: &mut Connection, key: &[u8; 32], records: &CorpusRecords) -> Result<usize, String> {
    let mut restored = 0usize;
    for d in &records.documents {
        let exists: Option<String> = conn
            .query_row("SELECT doc_id FROM documents WHERE doc_id = ?1", params![d.doc_id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        if exists.is_none() {
            let meta_json = serde_json::to_vec(&d.meta).map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO documents (doc_id, added_at, byte_size, chunk_count, path_hash, meta_enc) VALUES (?1, ?2, ?3, 0, NULL, ?4)",
                params![d.doc_id, d.added_at, d.byte_size, enc(key, &meta_json)?],
            )
            .map_err(|e| e.to_string())?;
            restored += 1;
        }
        for ai in &d.ai_ids {
            tx.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![d.doc_id, ai])
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
    }
    Ok(restored)
}

/// Another device's document records, folded into this library so the
/// person sees every document their AIs were given and where it lives
/// (MULTI_DEVICE.md: the cards ride the manifest; files travel later).
/// A record already here by id, or the same file by content id, only
/// gains the grants; a new one is listed with `held_on` = the device and
/// no text, exactly like a record back from a backup - the relink paths
/// read it the moment the same file is on this machine. Returns how
/// many were newly listed.
pub(crate) fn fold_sibling_records(app: &AppHandle, key: &[u8; 32], records: &CorpusRecords, device: &str) -> Result<usize, String> {
    fold_sibling_records_into(&mut open(app)?, key, records, device)
}

fn fold_sibling_records_into(conn: &mut Connection, key: &[u8; 32], records: &CorpusRecords, device: &str) -> Result<usize, String> {
    let same_file = sync::by_content_id(conn, key)?;
    let mut listed = 0usize;
    for d in &records.documents {
        if d.ai_ids.is_empty() {
            continue;
        }
        let exists: Option<String> = conn
            .query_row("SELECT doc_id FROM documents WHERE doc_id = ?1", params![d.doc_id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        let target = exists.or_else(|| d.meta.content_id.as_ref().and_then(|c| same_file.get(c)).map(|(id, _)| id.clone()));
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let doc_id = match target {
            Some(id) => id,
            None => {
                let meta_json = serde_json::to_vec(&d.meta).map_err(|e| e.to_string())?;
                tx.execute(
                    "INSERT INTO documents (doc_id, added_at, byte_size, chunk_count, path_hash, meta_enc, held_on) VALUES (?1, ?2, ?3, 0, NULL, ?4, ?5)",
                    params![d.doc_id, d.added_at, d.byte_size, enc(key, &meta_json)?, device],
                )
                .map_err(|e| e.to_string())?;
                listed += 1;
                d.doc_id.clone()
            }
        };
        for ai in &d.ai_ids {
            tx.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![doc_id, ai])
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
    }
    Ok(listed)
}

/// The folders a backup kept in sync, brought back on THIS machine: by the
/// anchor when its well-known folder exists here (Documents › Research maps
/// onto another computer's Documents), else by the path when it exists
/// here, else left out - a folder that is nowhere on this machine is not
/// registered (the next sync would only report it unreachable). Folders
/// already kept are merged (their AIs added). Returns how many were kept.
pub(crate) fn restore_folders(app: &AppHandle, key: &[u8; 32], folders: &[FolderBackup]) -> Result<usize, String> {
    if folders.is_empty() {
        return Ok(0);
    }
    let places = links::known_folders(app);
    let conn = open(app)?;
    let mut kept = 0usize;
    for f in folders {
        let here = f
            .anchor
            .as_ref()
            .and_then(|a| links::resolve_among(a, &places))
            .filter(|p| p.is_dir())
            .or_else(|| Some(PathBuf::from(&f.path)).filter(|p| p.is_dir()));
        let Some(dir) = here else {
            log::info!("[corpus] a synced folder from the backup is not on this machine - left out: {}", crate::report_scrub::nth("folder", &f.path));
            continue;
        };
        let dir_s = dir.to_string_lossy().to_string();
        for ai in &f.ai_ids {
            sync::add_folder(&conn, key, &dir_s, ai, f.kind.clone())?;
        }
        kept += 1;
    }
    Ok(kept)
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod relink_tests {
    use super::*;

    #[test]
    fn home_paths_translate_across_machines() {
        let home = Path::new("/home/new");
        assert_eq!(translate_home("/home/old/Documents/a.pdf", home), Some(PathBuf::from("/home/new/Documents/a.pdf")));
        assert_eq!(translate_home("/Users/old/Documents/a.pdf", home), Some(PathBuf::from("/home/new/Documents/a.pdf")));
        assert_eq!(translate_home("C:\\Users\\old\\Documents\\a.pdf", home), Some(PathBuf::from("/home/new/Documents/a.pdf")));
        assert_eq!(translate_home("/srv/share/a.pdf", home), None);
        assert_eq!(translate_home("/home/old", home), None);
    }

    #[test]
    fn candidates_prefer_the_old_place_then_home_and_size() {
        let dir = std::env::temp_dir().join(format!("relink-{}", new_doc_id()));
        let old_home = dir.join("old-home");
        let new_home = dir.join("new-home");
        std::fs::create_dir_all(old_home.join("Documents")).unwrap();
        std::fs::create_dir_all(new_home.join("Documents")).unwrap();
        // "a.txt" only under the new home; "b.txt" still where it was; "c.txt" gone.
        std::fs::write(new_home.join("Documents/a.txt"), b"hello").unwrap();
        std::fs::write(old_home.join("Documents/b.txt"), b"hello world").unwrap();
        // The old paths are recorded as if the old home were /home/old.
        let w = vec![
            ("1".to_string(), 5, DocMeta { filename: "a.txt".into(), path: Some("/home/old/Documents/a.txt".into()), ..Default::default() }),
            ("2".to_string(), 11, DocMeta { filename: "b.txt".into(), path: Some(old_home.join("Documents/b.txt").to_string_lossy().into()), ..Default::default() }),
            ("3".to_string(), 3, DocMeta { filename: "c.txt".into(), path: Some("/home/old/Documents/c.txt".into()), ..Default::default() }),
            ("4".to_string(), 3, DocMeta { filename: "d.txt".into(), path: None, ..Default::default() }),
        ];
        let found = relink_candidates(&w, Some(&new_home));
        assert_eq!(found.len(), 2);
        assert!(found[0].ends_with("new-home/Documents/a.txt"));
        assert!(found[1].ends_with("old-home/Documents/b.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod strip_tests {
    use super::*;

    #[test]
    fn strip_tags_survives_multibyte_and_decodes_entities() {
        let html = "<html><head><style>p{x:1}</style><script>var a='<b>';</script></head>\
            <body><p>Caf\u{e9} \u{2014} \u{201c}quoted\u{201d} &amp; more&nbsp;text &#8217;s &hellip;</p></body></html>";
        let out = strip_tags(html);
        let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(out, "Caf\u{e9} \u{2014} \u{201c}quoted\u{201d} & more text \u{2019}s \u{2026}");
    }

    #[test]
    fn strip_tags_handles_a_multibyte_char_right_before_a_tag() {
        assert_eq!(strip_tags("<p>\u{e9}</p><p>\u{4e2d}\u{6587}</p>").split_whitespace().collect::<Vec<_>>(), vec!["\u{e9}", "\u{4e2d}\u{6587}"]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_hit_carries_the_files_date() {
        // The file's own modified time when it is known...
        assert_eq!(hit_date(Some(1_777_000_000), Some(1_778_000_000), 1_700_000_000), 1_777_000_000);
        // ...else when the document was last read again...
        assert_eq!(hit_date(None, Some(1_778_000_000), 1_700_000_000), 1_778_000_000);
        assert_eq!(hit_date(Some(0), Some(1_778_000_000), 1_700_000_000), 1_778_000_000);
        // ...else the day it was added.
        assert_eq!(hit_date(None, None, 1_700_000_000), 1_700_000_000);
    }

    #[test]
    fn xml_tag_text_reads_prefixed_tags() {
        let xml = r#"<?xml version="1.0"?><cp:coreProperties xmlns:dc="x"><dc:title>A &amp; B</dc:title><dc:creator>Ada Lovelace</dc:creator><dc:description/></cp:coreProperties>"#;
        assert_eq!(super::xml_tag_text(xml, "creator").as_deref(), Some("Ada Lovelace"));
        assert_eq!(super::xml_tag_text(xml, "title").as_deref(), Some("A & B"));
        assert_eq!(super::xml_tag_text(xml, "description"), None);
        assert_eq!(super::xml_tag_text(xml, "subject"), None);
    }

    #[test]
    fn looks_mine_matches_whole_words_only() {
        let names = vec!["Ada".to_string(), "adaflowsta".to_string(), "ab".to_string()];
        assert!(super::looks_mine("Ada Lovelace", &names));
        assert!(super::looks_mine("ada", &names));
        assert!(super::looks_mine("A. Lovelace, adaflowsta", &names));
        assert!(!super::looks_mine("Canada Jones", &names));
        assert!(!super::looks_mine("Hannah", &["ann".to_string()]));
        assert!(!super::looks_mine("Abner", &names));
        assert!(!super::looks_mine("", &names));
    }

    #[test]
    fn pdf_info_strings_decode() {
        let raw = b"%PDF-1.4\n1 0 obj << /Title (My \\(quoted\\) Book) /Author (Ada Lovelace) >> endobj";
        assert_eq!(super::pdf_info_string(raw, b"/Author").as_deref(), Some("Ada Lovelace"));
        assert_eq!(super::pdf_info_string(raw, b"/Title").as_deref(), Some("My (quoted) Book"));
        let utf16 = b"/Author (\xFE\xFF\x00A\x00d\x00a)";
        assert_eq!(super::pdf_info_string(utf16, b"/Author").as_deref(), Some("Ada"));
        assert_eq!(super::pdf_info_string(b"/Author <41>", b"/Author"), None);
    }

    #[test]
    fn epub_reads_spine_order_and_metadata() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("yoai-epub-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("book.epub");
        {
            let f = std::fs::File::create(&path).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            let mut put = |name: &str, body: &str| {
                zip.start_file(name, opts).unwrap();
                zip.write_all(body.as_bytes()).unwrap();
            };
            put("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#);
            put("OEBPS/content.opf", r#"<package xmlns:dc="http://purl.org/dc/elements/1.1/"><metadata><dc:title>Tides</dc:title><dc:creator opf:role="aut">Ada Lovelace</dc:creator></metadata><manifest><item id="two" href="ch2.xhtml" media-type="application/xhtml+xml"/><item id="one" href="ch1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="one"/><itemref idref="two"/></spine></package>"#);
            put("OEBPS/ch2.xhtml", "<html><body><p>Second chapter.</p></body></html>");
            put("OEBPS/ch1.xhtml", "<html><head><style>p{}</style></head><body><h1>First</h1><p>chapter one.</p></body></html>");
            zip.finish().unwrap();
        }
        let text = super::extract_epub_text(&path).unwrap();
        assert!(text.starts_with("First chapter one."), "{text}");
        assert!(text.contains("Second chapter."));
        let info = super::doc_info(&path);
        assert_eq!(info.author.as_deref(), Some("Ada Lovelace"));
        assert_eq!(info.title.as_deref(), Some("Tides"));
        std::fs::remove_dir_all(&dir).ok();
    }

    use super::*;

    #[test]
    fn chunks_keep_paragraphs_and_overlap() {
        let text = "First para sentence one. First para sentence two.\n\nSecond para is here and it runs quite a bit longer than the first one did. It has two sentences.";
        let c = chunk_text(text, 100);
        assert!(c.len() >= 2, "{c:?}");
        assert!(c[0].starts_with("First para"));
        // the second passage begins with the first's last sentence
        assert!(c[1].starts_with("First para sentence two."), "{}", c[1]);
        let joined = join_passages(&c);
        assert!(joined.contains("Second para is here and it runs"));
        assert_eq!(joined.matches("First para sentence two.").count(), 1);
    }

    #[test]
    fn long_sentence_is_hard_split_and_empty_is_empty() {
        let long = "a".repeat(2500);
        let c = chunk_text(&long, 900);
        assert_eq!(c.len(), 3);
        assert!(chunk_text("   \n\n  ", 900).is_empty());
    }

    #[test]
    fn walk_filters_and_recurses() {
        let dir = std::env::temp_dir().join(format!("corpus-walk-{}", new_doc_id()));
        std::fs::create_dir_all(dir.join("sub/node_modules")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(dir.join("a.md"), "x").unwrap();
        std::fs::write(dir.join("b.exe"), "x").unwrap();
        std::fs::write(dir.join("sub/c.pdf"), "x").unwrap();
        std::fs::write(dir.join("sub/node_modules/d.md"), "x").unwrap();
        std::fs::write(dir.join(".hidden/e.md"), "x").unwrap();
        let files = walk(&[dir.to_string_lossy().to_string()]);
        let names: Vec<String> = files.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(names, vec!["a.md", "c.pdf"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vectors_roundtrip_and_cosine() {
        let v = vec![0.5f32, -1.25, 3.0];
        assert_eq!(bytes_to_vec(&vec_to_bytes(&v)), v);
        assert!((cosine(&v, &v) - 1.0).abs() < 1e-6);
        assert_eq!(cosine(&v, &[1.0, 2.0]), 0.0);
    }

    #[test]
    /// The restore drill without the Vault transport: a library on machine
    /// A is exported as records only, restored into an empty store on
    /// machine B, and re-read from the person's files with a fake embedder.
    /// The exact code the app runs, minus the escrow payload that carries
    /// the JSON (proven daily by the facts and thumbnails it already holds).
    #[test]
    fn another_devices_cards_are_listed_once_with_the_device_and_stay_out_of_our_backup() {
        let key = [9u8; 32];
        let dir = std::env::temp_dir().join(format!("corpus-fold-{}", new_doc_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = "The harbour tides turn twice a day and the ferries follow them.".repeat(20);
        std::fs::write(dir.join("tides.txt"), &text).unwrap();
        let size = std::fs::metadata(dir.join("tides.txt")).unwrap().len() as i64;
        let fake_embed = |passages: &[String]| -> Vec<Vec<f32>> { passages.iter().map(|_| vec![1.0, 0.5, 0.25]).collect() };
        let pa = chunk_text(&text, PASSAGE_CHARS);

        // The Mac has two documents; one of them this machine also has (same bytes).
        let shared_cid = links::content_id_of(text.as_bytes());
        let mac = CorpusRecords {
            version: 1,
            documents: vec![
                DocRecord { doc_id: "mac-doc-1".into(), added_at: 1, byte_size: 10, chunk_count: 3, meta: DocMeta { filename: "paper.pdf".into(), path: Some("/Users/e/paper.pdf".into()), ..Default::default() }, ai_ids: vec!["lin-1".into()], link: DocLink::default() },
                DocRecord { doc_id: "mac-doc-2".into(), added_at: 2, byte_size: size, chunk_count: 3, meta: DocMeta { filename: "tides.txt".into(), path: Some("/Users/e/tides.txt".into()), content_id: Some(shared_cid.clone()), ..Default::default() }, ai_ids: vec!["lin-2".into()], link: DocLink::default() },
                DocRecord { doc_id: "mac-doc-3".into(), added_at: 3, byte_size: 5, chunk_count: 1, meta: DocMeta { filename: "unmapped.txt".into(), ..Default::default() }, ai_ids: vec![], link: DocLink::default() },
            ],
            folders: vec![],
        };
        let path_b = std::env::temp_dir().join(format!("corpus-{}.sqlite", new_doc_id()));
        let mut b = open_at(&path_b).unwrap();
        let meta = DocMeta { filename: "tides.txt".into(), path: Some(dir.join("tides.txt").to_string_lossy().into()), content_id: Some(shared_cid), ..Default::default() };
        let here = insert_document(&mut b, &key, &meta, size, &pa, &fake_embed(&pa), "lin-1").unwrap();

        assert_eq!(fold_sibling_records_into(&mut b, &key, &mac, "Alexs-MacBook-Air").unwrap(), 1, "one new card; the shared file only gains a grant; no AI here, no card");
        assert_eq!(fold_sibling_records_into(&mut b, &key, &mac, "Alexs-MacBook-Air").unwrap(), 0, "folding again lists nothing new");
        let all = read_records(&b, &key, None).unwrap();
        let listed = all.iter().find(|d| d.doc_id == "mac-doc-1").expect("the Mac's card is here");
        assert_eq!(listed.chunk_count, 0);
        assert_eq!(listed.link.held_on.as_deref(), Some("Alexs-MacBook-Air"));
        assert_eq!(listed.ai_ids, vec!["lin-1".to_string()]);
        let ours = all.iter().find(|d| d.doc_id == here.doc_id).unwrap();
        assert!(ours.link.held_on.is_none(), "a document read here is ours");
        assert!(ours.ai_ids.contains(&"lin-2".to_string()) && ours.ai_ids.contains(&"lin-1".to_string()), "the shared file gained the Mac's grant");
        assert!(all.iter().all(|d| d.doc_id != "mac-doc-3"));
        let backup = records_from(&b, &key).unwrap();
        assert!(backup.documents.iter().all(|d| d.doc_id != "mac-doc-1"), "a card held on the Mac is the Mac's to back up");
        assert!(backup.documents.iter().any(|d| d.doc_id == here.doc_id));
    }

    #[test]
    fn restore_drill_records_only_then_reread_from_folder() {
        let key = [3u8; 32];
        let dir = std::env::temp_dir().join(format!("yoai-drill-{}", new_doc_id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Distinct sentences: the overlap join removes a repeated tail by
        // content, so a text of identical sentences would not round-trip.
        let text_a: String = (1..=60).map(|i| format!("Sentence {i} of the harbour story, where Nell counts the moorings again. ")).collect();
        let text_b: String = (1..=40).map(|i| format!("Note {i} for the talk about private AI on a machine you own. ")).collect();
        std::fs::write(dir.join("tides.txt"), &text_a).unwrap();
        std::fs::write(dir.join("notes.md"), &text_b).unwrap();
        let size_a = std::fs::metadata(dir.join("tides.txt")).unwrap().len() as i64;
        let size_b = std::fs::metadata(dir.join("notes.md")).unwrap().len() as i64;
        let fake_embed = |passages: &[String]| -> Vec<Vec<f32>> {
            passages.iter().enumerate().map(|(i, _)| vec![1.0 / (i as f32 + 1.0), 0.5, 0.25]).collect()
        };

        // Machine A: two documents, one card, one Mine flag, two grants.
        let path_a = std::env::temp_dir().join(format!("corpus-{}.sqlite", new_doc_id()));
        let mut a = open_at(&path_a).unwrap();
        let pa = chunk_text(&text_a, PASSAGE_CHARS);
        let pb = chunk_text(&text_b, PASSAGE_CHARS);
        let meta_a = DocMeta { filename: "tides.txt".into(), path: Some(dir.join("tides.txt").to_string_lossy().into()), author: Some("Mara Ellison".into()), summary: Some("A harbour novel.".into()), ..Default::default() };
        let meta_b = DocMeta { filename: "notes.md".into(), path: Some(dir.join("notes.md").to_string_lossy().into()), mine: true, ..Default::default() };
        let rec_a = insert_document(&mut a, &key, &meta_a, size_a, &pa, &fake_embed(&pa), "ai-1").unwrap();
        let rec_b = insert_document(&mut a, &key, &meta_b, size_b, &pb, &fake_embed(&pb), "ai-1").unwrap();
        a.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![rec_b.doc_id, "ai-2"]).unwrap();

        // The backup carries records only: the path (for relinking), no passages.
        let backup = records_from(&a, &key).unwrap();
        assert_eq!(backup.documents.len(), 2);
        assert!(backup.documents.iter().all(|d| d.meta.path.is_some()));
        let json = serde_json::to_vec(&backup).unwrap();
        let backup: CorpusRecords = serde_json::from_slice(&json).unwrap();

        // Machine B: empty store, records restored, everything waits for its file.
        let path_b = std::env::temp_dir().join(format!("corpus-{}.sqlite", new_doc_id()));
        let mut b = open_at(&path_b).unwrap();
        assert_eq!(restore_records_into(&mut b, &key, &backup).unwrap(), 2);
        assert_eq!(restore_records_into(&mut b, &key, &backup).unwrap(), 0, "a second restore adds nothing");
        let mut waiting = waiting_records(&b, &key).unwrap();
        assert_eq!(waiting.len(), 2);
        let restored = read_records(&b, &key, None).unwrap();
        assert!(restored.iter().all(|d| d.chunk_count == 0));
        let rb = restored.iter().find(|d| d.doc_id == rec_b.doc_id).unwrap();
        assert!(rb.meta.mine && rb.ai_ids.contains(&"ai-2".to_string()) && rb.ai_ids.contains(&"ai-1".to_string()));
        let ra = restored.iter().find(|d| d.doc_id == rec_a.doc_id).unwrap();
        assert_eq!(ra.meta.summary.as_deref(), Some("A harbour novel."));
        assert_eq!(ra.meta.author.as_deref(), Some("Mara Ellison"));

        // Re-read from the folder: walk, match, extract, chunk, embed, store.
        std::fs::write(dir.join("stranger.txt"), "not in the library").unwrap();
        let files = walk(&[dir.to_string_lossy().to_string()]);
        let mut restored_n = 0;
        let mut unmatched = 0;
        for f in &files {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            let size = std::fs::metadata(f).unwrap().len() as i64;
            let Some(i) = match_waiting(&waiting, &name, size) else { unmatched += 1; continue };
            let text = extract_text(f).unwrap();
            let passages = chunk_text(&text, PASSAGE_CHARS);
            let vectors = fake_embed(&passages);
            let (doc_id, _, meta) = waiting.remove(i);
            store_reread(&mut b, &key, &doc_id, meta, &f.to_string_lossy(), size, &passages, &vectors).unwrap();
            restored_n += 1;
        }
        assert_eq!((restored_n, unmatched, waiting.len()), (2, 1, 0));

        // Same ids, same cards and flags and grants, text back in full.
        let after = read_records(&b, &key, None).unwrap();
        let ra2 = after.iter().find(|d| d.doc_id == rec_a.doc_id).unwrap();
        assert_eq!(ra2.chunk_count as usize, pa.len());
        assert_eq!(ra2.meta.summary.as_deref(), Some("A harbour novel."));
        assert!(ra2.meta.path.as_deref().unwrap().ends_with("tides.txt"));
        let rb2 = after.iter().find(|d| d.doc_id == rec_b.doc_id).unwrap();
        assert!(rb2.meta.mine && rb2.ai_ids.len() == 2 && rb2.chunk_count as usize == pb.len());
        assert_eq!(already_have(&b, &dir.join("notes.md").to_string_lossy()).unwrap().as_deref(), Some(rec_b.doc_id.as_str()));
        // The joined text is the document again (overlap removed by join_passages).
        let mut stmt = b.prepare("SELECT text_enc FROM passages WHERE doc_id = ?1 ORDER BY idx").unwrap();
        let texts: Vec<String> = stmt
            .query_map(params![rec_a.doc_id], |r| r.get::<_, Vec<u8>>(0))
            .unwrap()
            .map(|r| String::from_utf8_lossy(&dec(&key, &r.unwrap()).unwrap()).into_owned())
            .collect();
        // The join puts a paragraph break between passages; the words and
        // their order are what must survive.
        let norm = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(norm(&join_passages(&texts)), norm(&text_a));
        // Recall sees the re-read passages.
        cache_invalidate();
        let cache = cache_load(&b, &key).unwrap();
        assert_eq!(cache.len(), pa.len() + pb.len());
        // Matching rules: same name + different size loses to the exact-size twin.
        let twins = vec![
            ("x".to_string(), 10, DocMeta { filename: "Same.txt".into(), ..Default::default() }),
            ("y".to_string(), 20, DocMeta { filename: "same.txt".into(), ..Default::default() }),
        ];
        assert_eq!(match_waiting(&twins, "SAME.TXT", 20), Some(1));
        assert_eq!(match_waiting(&twins, "same.txt", 99), None, "two candidates, no size match: ambiguous");
        assert_eq!(match_waiting(&twins[..1], "same.txt", 99), Some(0), "one candidate: taken");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&path_a);
        let _ = std::fs::remove_file(&path_b);
        cache_invalidate();
    }

    #[test]
    fn a_leader_may_read_what_its_folded_twin_could() {
        let path = std::env::temp_dir().join(format!("yoai-corpus-share-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let conn = open_at(&path).expect("db");
        for (doc, ai) in [("d1", "twin"), ("d2", "twin"), ("d2", "leader"), ("d3", "other")] {
            conn.execute("INSERT INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![doc, ai]).unwrap();
        }
        assert_eq!(share_grants_in(&conn, "twin", "leader").unwrap(), 1, "d1 is new to the leader; d2 it had");
        let leaders: Vec<String> = conn.prepare("SELECT doc_id FROM grants WHERE ai_id = 'leader' ORDER BY doc_id").unwrap().query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(leaders, vec!["d1", "d2"]);
        let twins: i64 = conn.query_row("SELECT COUNT(*) FROM grants WHERE ai_id = 'twin'", [], |r| r.get(0)).unwrap();
        assert_eq!(twins, 2, "the twin keeps its own");
        assert_eq!(share_grants_in(&conn, "twin", "leader").unwrap(), 0, "a second time adds nothing");
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn store_roundtrip_recall_and_grants() {
        let path = std::env::temp_dir().join(format!("corpus-{}.sqlite", new_doc_id()));
        let mut conn = open_at(&path).unwrap();
        let key = [7u8; 32];
        let meta = DocMeta { filename: "book.txt".into(), path: Some("/tmp/book.txt".into()), ..Default::default() };
        let passages = vec!["the sky is blue because of scattering".to_string(), "the sea is salty from rivers".to_string()];
        let vectors = vec![vec![1.0f32, 0.0, 0.0], vec![0.0f32, 1.0, 0.0]];
        let rec = insert_document(&mut conn, &key, &meta, 42, &passages, &vectors, "ai-1").unwrap();
        assert_eq!(rec.chunk_count, 2);
        let recs = read_records(&conn, &key, Some("ai-1")).unwrap();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].meta.filename, "book.txt");
        assert!(read_records(&conn, &key, Some("ai-2")).unwrap().is_empty());
        assert_eq!(already_have(&conn, "/tmp/book.txt").unwrap().as_deref(), Some(rec.doc_id.as_str()));
        // recall through the cache: the sky question finds the sky passage first
        cache_invalidate();
        let cache = cache_load(&conn, &key).unwrap();
        assert_eq!(cache.len(), 2);
        let best = cache.iter().map(|c| (cosine(&[0.9, 0.1, 0.0], &c.vec), c.idx)).fold((0.0, 9), |a, b| if b.0 > a.0 { b } else { a });
        assert_eq!(best.1, 0);
        // records for backup carry no path; restore into a fresh store keeps grants
        let backup = CorpusRecords { version: 1, documents: recs.clone().into_iter().map(|mut d| { d.meta.path = None; d }).collect(), folders: Vec::new() };
        let path2 = std::env::temp_dir().join(format!("corpus-{}.sqlite", new_doc_id()));
        let conn2 = open_at(&path2).unwrap();
        drop(conn2);
        // restore_records needs an AppHandle in the real app; exercise the SQL directly here
        let mut c2 = open_at(&path2).unwrap();
        let d = &backup.documents[0];
        let meta_json = serde_json::to_vec(&d.meta).unwrap();
        let tx = c2.transaction().unwrap();
        tx.execute("INSERT INTO documents (doc_id, added_at, byte_size, chunk_count, path_hash, meta_enc) VALUES (?1, ?2, ?3, 0, NULL, ?4)", params![d.doc_id, d.added_at, d.byte_size, enc(&key, &meta_json).unwrap()]).unwrap();
        tx.execute("INSERT OR IGNORE INTO grants (doc_id, ai_id) VALUES (?1, ?2)", params![d.doc_id, "ai-1"]).unwrap();
        tx.commit().unwrap();
        let back = read_records(&c2, &key, Some("ai-1")).unwrap();
        assert_eq!(back[0].meta.filename, "book.txt");
        assert!(back[0].meta.path.is_none());
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&path2);
        cache_invalidate();
    }
}
