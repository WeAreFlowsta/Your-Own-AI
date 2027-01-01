//! Memory rows (the design notes §3,
//! §11): one typed, dated, sealed record for everything an AI or the person
//! remembers - a rule, a command, a location, a decision, a fact, an
//! episode, a note - in a scope (the person, one AI, a project, a
//! conversation). Rows are records in the person's own transcript network
//! (coordinator 10: a `mem` link at a scope anchor), so they follow the
//! identity across devices by construction. A correction or a deletion is
//! a NEW row with the same `id`; readers reduce to the newest per id, the
//! same way on every device.

use crate::commands_holochain::HolochainState;
use holochain_types::prelude::{ActionHash, AgentPubKey, AnyLinkableHash, ExternIO, ExternalHash, Record};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{Manager, State};

/// What a row is. A `rule` is the person's words verbatim and may be
/// pinned; extraction may propose but never save one (decision 2).
pub const KINDS: &[&str] = &["rule", "command", "location", "decision", "fact", "episode", "note"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MemoryRow {
    /// Logical id - the same across revisions and devices.
    pub id: String,
    /// `person` | `ai:<founding key>` | `project:<folder identity>` | `conversation:<hash>`.
    pub scope: String,
    pub kind: String,
    /// The statement, Markdown.
    pub text: String,
    /// `fact {subject, predicate, value}`, `decision {decided_by, plan_ref}`, `command {cmd, cwd}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured: Option<serde_json::Value>,
    /// ms epoch the statement holds from (absolute).
    pub as_of: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<i64>,
    /// `person` | `ai:<founding key>`.
    pub saved_by: String,
    /// `authored` | `extracted:<action hash>` | `distilled:<conversation hash>` | `dream:<ids>` | `migrated:<store>`.
    pub provenance: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub topics: Vec<String>,
    /// Ids this revision merges or corrects.
    #[serde(default)]
    pub replaces: Vec<String>,
    /// A deletion is a record: the newest revision says so.
    #[serde(default)]
    pub deleted: bool,
    /// ms epoch of this revision.
    pub updated_at: i64,
    /// The record's action hash (hex) once read back; not part of the
    /// sealed payload's meaning, set by the reader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_hash: Option<String>,
}

/// Reduce every revision to the newest per `id`: newer `updated_at`, then a
/// deletion over a live version, then the larger action hash (the Vault's
/// rule - the same answer on every device). Deleted ids are dropped; rows
/// another row `replaces` are dropped too. Pinned rules first, then newest.
pub fn reduce(rows: Vec<MemoryRow>) -> Vec<MemoryRow> {
    reduce_at(rows, now_ms())
}

/// `reduce`, with this device's clock given (so it can be tested).
pub(crate) fn reduce_at(rows: Vec<MemoryRow>, now: i64) -> Vec<MemoryRow> {
    use std::collections::HashMap;
    let mut newest: HashMap<String, MemoryRow> = HashMap::new();
    for r in rows {
        match newest.get(&r.id) {
            Some(cur) if !wins(&r, cur, now) => {}
            _ => {
                newest.insert(r.id.clone(), r);
            }
        }
    }
    let replaced: std::collections::HashSet<String> = newest.values().flat_map(|r| r.replaces.iter().cloned()).collect();
    let mut live: Vec<MemoryRow> = newest
        .into_values()
        .filter(|r| !r.deleted && !replaced.contains(&r.id))
        .collect();
    live.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then(b.updated_at.cmp(&a.updated_at))
            .then(a.id.cmp(&b.id))
    });
    live
}

/// A stamp further ahead of this device's clock than this is a clock that
/// is wrong, not a revision from the future: it is ordered as "now".
const AHEAD_AT_MOST_MS: i64 = 24 * 60 * 60 * 1000;

/// Does revision `a` stand over revision `b` of the same row? The later
/// one does (`newer`), with two rules on top. A stamp more than a day
/// ahead of this device's clock counts as now, so a device with a wrong
/// clock cannot win every merge. And among revisions of one memory item,
/// what the person confirmed is not overridden by a later revision that
/// tidying made without knowing of it (on a device the confirmation had
/// not reached): the person's stands, and tidying's becomes a question.
fn wins(a: &MemoryRow, b: &MemoryRow, now: i64) -> bool {
    let clamp = |r: &MemoryRow| r.updated_at.min(now.saturating_add(AHEAD_AT_MOST_MS).max(now));
    let ahead = |r: &MemoryRow| r.updated_at > now.saturating_add(AHEAD_AT_MOST_MS);
    let later = if ahead(a) || ahead(b) {
        let stamp = |r: &MemoryRow| if ahead(r) { now } else { clamp(r) };
        (stamp(a), a.deleted, revision_print(a)) > (stamp(b), b.deleted, revision_print(b))
    } else {
        newer(a, b)
    };
    if a.scope == crate::memory_items::SCOPE && !a.deleted && !b.deleted {
        let (late, early) = if later { (a, b) } else { (b, a) };
        if let (Some(l), Some(e)) = (crate::memory_items::meta_of(late), crate::memory_items::meta_of(early)) {
            if l.state_by == "tidy" && e.confirmed.is_some() && l.confirmed != e.confirmed {
                // The earlier, confirmed one stands.
                return !later;
            }
        }
    }
    later
}

/// The later revision: by `updated_at`, a deletion over an edit at the same
/// moment, then by the revision's own content. Not by action hash: the same
/// revision has one hash on each line, so two revisions saved in the same
/// millisecond would resolve differently on the 0.6 and 0.7 lines.
fn newer(a: &MemoryRow, b: &MemoryRow) -> bool {
    (a.updated_at, a.deleted, revision_print(a)) > (b.updated_at, b.deleted, revision_print(b))
}

fn revision_print(r: &MemoryRow) -> [u8; 32] {
    let mut sealed = r.clone();
    sealed.action_hash = None;
    *blake3::hash(&serde_json::to_vec(&sealed).unwrap_or_default()).as_bytes()
}

/// The anchor a scope's rows hang from. An `ai:` scope hangs from the AI's
/// founding key (the same address its conversations list at); every other
/// scope from an external hash over the scope string under this network's
/// data key, so two people with the same folder path never share an anchor
/// and the anchor says nothing about the folder to a peer.
pub fn scope_anchor(scope: &str, data_key: &[u8; 32]) -> Result<AnyLinkableHash, String> {
    if let Some(founding_hex) = scope.strip_prefix("ai:") {
        let raw = hex::decode(founding_hex).map_err(|_| "bad founding key".to_string())?;
        if raw.len() != 39 {
            return Err("bad founding key length".into());
        }
        return Ok(AgentPubKey::from_raw_39(raw).into());
    }
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    h.update(b"yoai-memory-anchor-v1\0");
    h.update(data_key);
    h.update(scope.as_bytes());
    let digest = h.finalize();
    Ok(ExternalHash::from_raw_32(digest.to_vec()).into())
}

#[derive(Serialize, Debug)]
struct SaveInput {
    cipher: Vec<u8>,
    nonce: Vec<u8>,
    anchor: AnyLinkableHash,
}

#[derive(Serialize, Debug)]
struct RowsInput {
    anchor: AnyLinkableHash,
}

/// Write one row (a new row, a revision, or a deletion) through this
/// device's agent for the AI (`agent_key`); any provisioned agent can
/// write a person- or project-scope row, since the anchor is the scope's.
#[tauri::command]
pub async fn save_memory_row(
    app: tauri::AppHandle,
    agent_key: Option<String>,
    row: MemoryRow,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<String, String> {
    if !KINDS.contains(&row.kind.as_str()) {
        return Err(format!("unknown memory kind {}", row.kind));
    }
    let manager = hc_state.get()?;
    let agent_key = match agent_key {
        Some(a) => a,
        None => any_agent(&manager).await.ok_or("no agent provisioned yet")?,
    };
    let key = manager.data_key()?;
    let mut sealed = row.clone();
    sealed.action_hash = None;
    let plain = serde_json::to_vec(&sealed).map_err(|e| e.to_string())?;
    let (nonce, cipher) = crate::transcript_crypto::encrypt(&key, &plain)?;
    let anchor = scope_anchor(&row.scope, &key)?;
    let hash = save_sealed(&manager, &agent_key, cipher, nonce.to_vec(), anchor).await?;
    // The scope's copy on this device holds the row at once: a rule saved
    // now is in the very next message, before any read of the records.
    let mut saved = row;
    saved.action_hash = Some(hash.clone());
    update_cache(&app, &key, &saved.scope, |have| {
        let mut after: Vec<MemoryRow> = have.into_iter().filter(|r| r.id != saved.id).collect();
        after.push(saved.clone());
        reduce(after)
    });
    Ok(hash)
}

/// Save one row through any provisioned agent and put it in the scope's
/// cache at once, without a live read of the scope: for a caller that
/// already holds the row it is changing. Returns the row as saved.
pub(crate) async fn save_and_cache(app: &tauri::AppHandle, mut row: MemoryRow) -> Result<MemoryRow, String> {
    if !KINDS.contains(&row.kind.as_str()) {
        return Err(format!("unknown memory kind {}", row.kind));
    }
    let hc = app.state::<Arc<HolochainState>>();
    let manager = hc.get()?;
    let agent = any_agent(&manager).await.ok_or("no agent provisioned yet")?;
    let key = manager.data_key()?;
    let mut sealed = row.clone();
    sealed.action_hash = None;
    let plain = serde_json::to_vec(&sealed).map_err(|e| e.to_string())?;
    let (nonce, cipher) = crate::transcript_crypto::encrypt(&key, &plain)?;
    let anchor = scope_anchor(&row.scope, &key)?;
    let hash = save_sealed(&manager, &agent, cipher, nonce.to_vec(), anchor).await?;
    row.action_hash = Some(hash);
    update_cache(app, &key, &row.scope, |have| {
        let mut after: Vec<MemoryRow> = have.into_iter().filter(|r| r.id != row.id).collect();
        after.push(row.clone());
        reduce(after)
    });
    Ok(row)
}

/// Save one sealed row: on the AI's 0.6 cell first while it has one (then
/// the 0.7 line in the background, the same bytes), else on the 0.7 line,
/// awaited, when the 0.6 line cannot take it. Returns the hash, hex.
async fn save_sealed(manager: &crate::holochain::HolochainManager, agent: &str, cipher: Vec<u8>, nonce: Vec<u8>, anchor: AnyLinkableHash) -> Result<String, String> {
    if manager.is_provisioned(agent).await {
        let payload = ExternIO::encode(SaveInput { cipher: cipher.clone(), nonce: nonce.clone(), anchor: anchor.clone() }).map_err(|e| e.to_string())?;
        let out = manager.call_zome(agent, "transcript", "save_memory_row", payload).await?;
        let hash: ActionHash = ExternIO::decode(&out).map_err(|e| e.to_string())?;
        crate::hc07::also_save_memory_row(agent, cipher, nonce, anchor);
        return Ok(hex::encode(hash.get_raw_39()));
    }
    crate::hc07::write_07_alone(agent).await?;
    crate::hc07::write_save_memory_row(agent, cipher, nonce, anchor).await
}

/// One revision as the history view wants it: the row, and whether a
/// newer revision (or a merge) has since replaced it.
#[derive(Serialize, Clone, Debug)]
pub struct MemoryRevision {
    #[serde(flatten)]
    pub row: MemoryRow,
    pub superseded: bool,
}

/// Every revision ever written in a scope, newest first, each marked as
/// live or superseded - the modal's history ("what dreaming changed", and
/// the chain back to the record a memory came from). A live read.
#[tauri::command]
pub async fn list_memory_revisions(
    agent_key: Option<String>,
    scope: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<Vec<MemoryRevision>, String> {
    let manager = hc_state.get()?;
    let agent_key = match agent_key {
        Some(a) => a,
        None => any_agent(&manager).await.ok_or("no agent provisioned yet")?,
    };
    let key = manager.data_key()?;
    let rows = raw_rows(&manager, &agent_key, scope_anchor(&scope, &key)?, &key).await?;
    let live: std::collections::HashSet<Option<String>> = reduce(rows.clone()).into_iter().map(|r| r.action_hash).collect();
    let mut out: Vec<MemoryRevision> = rows.into_iter().map(|row| MemoryRevision { superseded: !live.contains(&row.action_hash), row }).collect();
    out.sort_by(|a, b| b.row.updated_at.cmp(&a.row.updated_at).then(a.row.id.cmp(&b.row.id)));
    Ok(out)
}

/// Every live row in a scope, reduced, pinned rules first.
#[tauri::command]
pub async fn list_memory_rows(
    app: tauri::AppHandle,
    agent_key: Option<String>,
    scope: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<Vec<MemoryRow>, String> {
    let manager = hc_state.get()?;
    let agent_key = match agent_key {
        Some(a) => a,
        None => any_agent(&manager).await.ok_or("no agent provisioned yet")?,
    };
    rows_at(&app, &manager, &agent_key, &scope).await
}

// ───────────── the local cache per scope ─────────────

pub(crate) fn cache_path(app: &tauri::AppHandle, scope: &str) -> Option<std::path::PathBuf> {
    use sha2::Digest;
    let tag = hex::encode(sha2::Sha256::digest(scope.as_bytes()));
    crate::profile::root(app).ok().map(|r| r.join(format!("memory-rows-{}.enc", &tag[..16])))
}

/// Rows of a scope that came from another device's backup copy (its rows
/// cache rides its manifest) - kept apart from the live cache so a live
/// read, which cannot see an offline device's records, never drops them.
fn siblings_path(app: &tauri::AppHandle, scope: &str) -> Option<std::path::PathBuf> {
    cache_path(app, scope).map(|p| p.with_extension("siblings.enc"))
}

fn read_sealed_rows(path: Option<std::path::PathBuf>, key: &[u8; 32]) -> Vec<MemoryRow> {
    let Some(path) = path else { return Vec::new() };
    let Ok(raw) = std::fs::read(&path) else { return Vec::new() };
    decode_sealed_rows(&raw, key)
}

/// A sealed rows file (the cache's shape) as rows, or nothing.
pub(crate) fn decode_sealed_rows(raw: &[u8], key: &[u8; 32]) -> Vec<MemoryRow> {
    let Ok(file) = serde_json::from_slice::<SealedFile>(raw) else { return Vec::new() };
    let (Ok(nonce), Ok(cipher)) = (hex::decode(&file.nonce), hex::decode(&file.cipher)) else { return Vec::new() };
    let Ok(plain) = crate::transcript_crypto::decrypt(key, &nonce, &cipher) else { return Vec::new() };
    serde_json::from_slice(&plain).unwrap_or_default()
}

/// Rows as a sealed rows file's bytes (what a cache file and a backup hold).
pub(crate) fn seal_rows(key: &[u8; 32], rows: &[MemoryRow]) -> Option<Vec<u8>> {
    let plain = serde_json::to_vec(rows).ok()?;
    let (nonce, cipher) = crate::transcript_crypto::encrypt(key, &plain).ok()?;
    serde_json::to_vec(&SealedFile { version: 1, nonce: hex::encode(nonce), cipher: hex::encode(cipher) }).ok()
}

fn write_sealed_rows(path: Option<std::path::PathBuf>, key: &[u8; 32], rows: &[MemoryRow]) {
    let Some(path) = path else { return };
    if let Some(json) = seal_rows(key, rows) {
        let _ = std::fs::write(&path, json);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

/// The scopes a backup carries beside the person's and each AI's: memory's
/// own, and the scope of every project this device knows (a project a
/// kept item is for, and each folder that had a project memory).
pub(crate) fn backup_scopes(app: &tauri::AppHandle) -> Vec<String> {
    let folders: Vec<String> = crate::commands_holochain::project_memory_folders(app).iter().map(|f| crate::project_identity::project_identity(std::path::Path::new(f))).collect();
    let items = app
        .try_state::<Arc<HolochainState>>()
        .and_then(|hc| hc.get().and_then(|m| m.data_key()).ok())
        .map(|key| crate::memory_items::items(&read_cache(app, &key, crate::memory_items::SCOPE)))
        .unwrap_or_default();
    scopes_for_backup(folders, &items)
}

/// Memory's own scope and the one of what was chosen for each project, then
/// one scope for each project: the projects of this device's folders, and
/// every project a kept item is for or a subject was made from.
pub(crate) fn scopes_for_backup(folder_projects: Vec<String>, items: &[crate::memory_items::Item]) -> Vec<String> {
    let mut scopes = vec![crate::memory_items::SCOPE.to_string(), crate::project_setup::SCOPE.to_string()];
    let mut projects = folder_projects;
    for item in items {
        if let crate::memory_items::Audience::Project { project } = &item.meta.audience {
            projects.push(project.clone());
        }
    }
    projects.sort();
    projects.dedup();
    scopes.extend(projects.into_iter().filter(|p| !p.is_empty()).map(|p| format!("project:{p}")));
    scopes
}

/// Rows from a backup or another device's copy, folded into the rows this
/// device already holds from such copies: the newest revision of each row
/// stays. Returns the merged rows and how many of them were not held
/// before, so folding the same copy a second time adds nothing.
pub(crate) fn fold_rows(held: Vec<MemoryRow>, theirs: Vec<MemoryRow>) -> (Vec<MemoryRow>, usize) {
    let before: std::collections::HashSet<(String, i64)> = held.iter().map(|r| (r.id.clone(), r.updated_at)).collect();
    let mut all = held;
    all.extend(theirs);
    let merged = reduce(all);
    let adopted = merged.iter().filter(|r| !before.contains(&(r.id.clone(), r.updated_at))).count();
    (merged, adopted)
}

/// The rows a backup or another device's copy carries, scope by scope
/// (the person's, each AI's by founding key, memory's own, each
/// project's); an older copy carried the person's alone.
pub(crate) fn rows_in_backup(key: &[u8; 32], manifest: &serde_json::Value) -> Vec<(String, Vec<MemoryRow>)> {
    use base64::Engine;
    let mut scoped: Vec<(String, String)> = Vec::new();
    if let Some(obj) = manifest["memory_rows"]["scopes"].as_object() {
        for (scope, v) in obj {
            if let Some(b64) = v.as_str() {
                scoped.push((scope.clone(), b64.to_string()));
            }
        }
    } else if let Some(b64) = manifest["memory_rows"]["person_raw_b64"].as_str() {
        scoped.push(("person".to_string(), b64.to_string()));
    }
    scoped
        .into_iter()
        .filter_map(|(scope, b64)| {
            let bytes = base64::engine::general_purpose::STANDARD.decode(&b64).ok()?;
            let rows = decode_sealed_rows(&bytes, key);
            (!rows.is_empty()).then_some((scope, rows))
        })
        .collect()
}

/// What a backup's rows hold, counted for the person: kept items (all but
/// the forgotten) and rules (the person's, each AI's, each project's).
pub(crate) fn counts_in_backup(key: &[u8; 32], manifest: &serde_json::Value) -> (usize, usize) {
    rows_in_backup(key, manifest).into_iter().fold((0, 0), |(items, rules), (scope, rows)| {
        let (i, r) = counts_of(&scope, &reduce(rows));
        (items + i, rules + r)
    })
}

/// Kept items (all but the forgotten) and rules among one scope's rows.
pub(crate) fn counts_of(scope: &str, rows: &[MemoryRow]) -> (usize, usize) {
    if scope == crate::memory_items::SCOPE {
        let items = crate::memory_items::items(rows).iter().filter(|i| !matches!(i.meta.state, crate::memory_items::ItemState::Forgotten)).count();
        (items, 0)
    } else {
        (0, rows.iter().filter(|r| !r.deleted && crate::memory_prompt::is_live_rule(r) && !r.text.trim().is_empty()).count())
    }
}

/// Fold another device's memory (from its manifest copy) into this
/// device's: its facts file by id (newer wins, no vector when the words
/// changed), its person-scope rows into the siblings file and the cache.
/// Returns (facts adopted, rows adopted). The facts write does not mirror
/// (the other device already wrote those rows).
pub(crate) fn fold_sibling_person_memory(app: &tauri::AppHandle, key: &[u8; 32], manifest: &serde_json::Value) -> (usize, usize) {
    use base64::Engine;
    let mut facts_adopted = 0usize;
    if let Some(b64) = manifest["memory_facts"]["raw_b64"].as_str() {
        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
            if let Ok(file) = serde_json::from_slice::<SealedFile>(&bytes) {
                if let (Ok(nonce), Ok(cipher)) = (hex::decode(&file.nonce), hex::decode(&file.cipher)) {
                    if let Ok(plain) = crate::transcript_crypto::decrypt(key, &nonce, &cipher) {
                        if let Ok(theirs) = serde_json::from_slice::<Vec<crate::memory::MemoryFact>>(&plain) {
                            let mut mine = crate::memory::read_facts(app, key).unwrap_or_default();
                            facts_adopted = merge_facts(&mut mine, theirs);
                            if facts_adopted > 0 {
                                let _ = crate::memory::write_facts(app, key, &mine);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut rows_adopted = 0usize;
    for (scope, theirs) in rows_in_backup(key, manifest) {
        let (siblings, adopted) = fold_rows(read_sealed_rows(siblings_path(app, &scope), key), theirs);
        rows_adopted += adopted;
        write_sealed_rows(siblings_path(app, &scope), key, &siblings);
        update_cache(app, key, &scope, |mut all| {
            all.extend(siblings);
            reduce(all)
        });
    }
    (facts_adopted, rows_adopted)
}

/// Merge another device's facts into ours by id: a fact we lack is added, a
/// newer one replaces ours (its vector dropped when the words changed);
/// portraits (synthesis, library) stay this device's own. Returns how many
/// changed.
pub(crate) fn merge_facts(mine: &mut Vec<crate::memory::MemoryFact>, theirs: Vec<crate::memory::MemoryFact>) -> usize {
    let mut n = 0usize;
    for t in theirs {
        if t.entry_kind == "synthesis" || t.entry_kind == "library" {
            continue;
        }
        match mine.iter_mut().find(|m| m.id == t.id) {
            Some(m) if m.updated_at >= t.updated_at => {}
            Some(m) => {
                let keep_vec = m.value == t.value;
                let vec = m.embedding.take();
                *m = t;
                if keep_vec {
                    m.embedding = vec;
                } else {
                    m.embedding = None;
                }
                n += 1;
            }
            None => {
                let mut t = t;
                t.embedding = None;
                mine.push(t);
                n += 1;
            }
        }
    }
    n
}

#[derive(Serialize, Deserialize)]
struct SealedFile {
    version: u32,
    nonce: String,
    cipher: String,
}

pub(crate) fn write_cache(app: &tauri::AppHandle, key: &[u8; 32], scope: &str, rows: &[MemoryRow]) {
    let Some(path) = cache_path(app, scope) else { return };
    let Ok(plain) = serde_json::to_vec(rows) else { return };
    let Ok((nonce, cipher)) = crate::transcript_crypto::encrypt(key, &plain) else { return };
    let file = SealedFile { version: 1, nonce: hex::encode(nonce), cipher: hex::encode(cipher) };
    if let Ok(json) = serde_json::to_vec(&file) {
        // Whole or not at all: a reader never sees a half-written copy
        // (which reads as "no rows", and a save made then would write a
        // copy holding its own row alone).
        if let Err(e) = flowsta_hc_lines::files::write_atomic_private(&path, &json) {
            log::warn!("[memory] this device's copy of a scope could not be written: {e}");
        }
    }
}

/// One change at a time to this device's copy of a scope: read it, change
/// it, write it, with nothing else doing the same in between (two saves at
/// once would otherwise each write a copy without the other's row).
pub(crate) fn update_cache(app: &tauri::AppHandle, key: &[u8; 32], scope: &str, change: impl FnOnce(Vec<MemoryRow>) -> Vec<MemoryRow>) -> Vec<MemoryRow> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let after = change(read_cache(app, key, scope));
    write_cache(app, key, scope, &after);
    after
}

pub(crate) fn read_cache(app: &tauri::AppHandle, key: &[u8; 32], scope: &str) -> Vec<MemoryRow> {
    try_cache(app, key, scope).ok().flatten().unwrap_or_default()
}

/// The same, and which of the two it is when there is nothing: no copy on
/// this device yet (`None`), or one that cannot be read.
pub(crate) fn try_cache(app: &tauri::AppHandle, key: &[u8; 32], scope: &str) -> Result<Option<Vec<MemoryRow>>, String> {
    let path = cache_path(app, scope).ok_or("there is no place for this device's copy")?;
    opened(&path, key)
}

fn opened(path: &std::path::Path, key: &[u8; 32]) -> Result<Option<Vec<MemoryRow>>, String> {
    let bad = || "this device's copy cannot be read".to_string();
    let raw = match std::fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(bad()),
    };
    let file: SealedFile = serde_json::from_slice(&raw).map_err(|_| bad())?;
    let (nonce, cipher) = (hex::decode(&file.nonce).map_err(|_| bad())?, hex::decode(&file.cipher).map_err(|_| bad())?);
    let plain = crate::transcript_crypto::decrypt(key, &nonce, &cipher).map_err(|_| bad())?;
    serde_json::from_slice(&plain).map(Some).map_err(|_| bad())
}

/// A scope's rows read from the records now, through any agent here, and
/// kept as this device's copy.
pub(crate) async fn read_scope(app: &tauri::AppHandle, scope: &str) -> Result<Vec<MemoryRow>, String> {
    let hc = app.state::<Arc<HolochainState>>();
    let manager = hc.get()?;
    let agent = any_agent(&manager).await.ok_or("no agent provisioned yet")?;
    rows_at(app, &manager, &agent, scope).await
}

/// The scope's rows as of the last live read - instant, never waits on a
/// zome call (the list cache's rule for conversations).
#[tauri::command]
pub fn list_memory_rows_cached(
    app: tauri::AppHandle,
    scope: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<Vec<MemoryRow>, String> {
    let key = hc_state.get()?.data_key()?;
    Ok(read_cache(&app, &key, &scope))
}

/// Any agent this device has provisioned - the writer for rows whose anchor
/// is the scope's, not an AI's. A 0.6 cell first; without one, an AI with a
/// v2 app on the 0.7 line.
async fn any_agent(manager: &crate::holochain::HolochainManager) -> Option<String> {
    if let Some(k) = manager.agents.lock().await.keys().next().cloned() {
        return Some(k);
    }
    if crate::conductor::ports(flowsta_hc_lines::Line::V07).is_none() {
        return None;
    }
    let mut on_07: Vec<String> = crate::hc07::agents_with_apps().await.ok()?.into_iter().collect();
    on_07.sort();
    on_07.into_iter().next()
}

/// Every revision at `anchor`, read through `agent`'s cell: from its 0.6
/// cell while it has one (writes go there first, so it holds them all),
/// else from its v2 cell.
async fn raw_rows(manager: &crate::holochain::HolochainManager, agent: &str, anchor: AnyLinkableHash, key: &[u8; 32]) -> Result<Vec<MemoryRow>, String> {
    let mut rows = Vec::new();
    if manager.is_provisioned(agent).await {
        let payload = ExternIO::encode(RowsInput { anchor }).map_err(|e| e.to_string())?;
        let out = manager.call_zome(agent, "transcript", "get_memory_rows", payload).await?;
        let records: Vec<Record> = ExternIO::decode(&out).map_err(|e| e.to_string())?;
        for record in &records {
            let Some((plain, _)) = crate::vault_escrow::open_record(key, record) else { continue };
            let Ok(mut row) = serde_json::from_value::<MemoryRow>(plain) else { continue };
            row.action_hash = Some(hex::encode(record.action_address().get_raw_39()));
            rows.push(row);
        }
        return Ok(rows);
    }
    if crate::conductor::ports(flowsta_hc_lines::Line::V07).is_none() {
        return Err("this AI has no cell on a running line".into());
    }
    let views = tokio::time::timeout(std::time::Duration::from_secs(60), crate::hc07::app_cells().memory_rows(agent, anchor))
        .await
        .unwrap_or_else(|_| Err("no answer within 60 s".to_string()))?;
    for view in &views {
        let Ok(ee) = view.entry_as::<crate::commands_holochain::EncryptedEntryRaw>() else { continue };
        let Ok(plain) = crate::transcript_crypto::decrypt(key, &ee.nonce, &ee.cipher) else { continue };
        let Ok(mut row) = serde_json::from_slice::<MemoryRow>(&plain) else { continue };
        row.action_hash = Some(hex::encode(&view.action_hash));
        rows.push(row);
    }
    Ok(rows)
}

/// A read of the records takes a moment, and a row may be saved on this
/// device while it runs: the read's answer does not hold that row yet, and
/// writing it over this device's copy would lose the row until the next
/// read. So the rows the copy got since the read started are kept in.
pub(crate) fn with_written_since(read: Vec<MemoryRow>, copy: Vec<MemoryRow>, started_ms: i64) -> Vec<MemoryRow> {
    let mut all = read;
    all.extend(copy.into_iter().filter(|r| r.updated_at >= started_ms));
    all
}

/// The copies the record should no longer hold: for every id whose newest
/// copy is the mark of a delete, every other copy of it (their hashes). The
/// mark stays, so the delete reaches every device.
pub(crate) fn copies_to_remove(raw: &[MemoryRow]) -> Vec<String> {
    let mut newest: std::collections::HashMap<&str, &MemoryRow> = std::collections::HashMap::new();
    for r in raw {
        match newest.get(r.id.as_str()) {
            Some(n) if !newer(r, n) => {}
            _ => {
                newest.insert(r.id.as_str(), r);
            }
        }
    }
    let mut out: Vec<String> = raw
        .iter()
        .filter(|r| newest.get(r.id.as_str()).is_some_and(|n| n.deleted && n.action_hash != r.action_hash))
        .filter_map(|r| r.action_hash.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

#[derive(Serialize, Debug)]
struct RemoveInput {
    anchor: AnyLinkableHash,
    hashes: Vec<holochain_types::prelude::ActionHash>,
}

fn action_hashes(hex_hashes: &[String]) -> Vec<holochain_types::prelude::ActionHash> {
    hex_hashes.iter().filter_map(|h| hex::decode(h).ok().filter(|b| b.len() == 39).map(holochain_types::prelude::ActionHash::from_raw_39)).collect()
}

/// Hashes already asked for in this run of the app: a copy another device
/// wrote stays until that device removes it, and is not asked for again.
fn asked_to_remove() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static ASKED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    ASKED.get_or_init(Default::default)
}

/// Take the earlier copies of deleted rows out of the record, in the
/// background: each of this device's cells removes what it wrote, on the
/// line the copies were read from, and the same on the 0.7 line when the
/// read was of the 0.6 line (a copy there has its own hash). A cell that
/// cannot do it yet leaves the copies for the next run of the app.
fn remove_copies(app: &tauri::AppHandle, anchor: AnyLinkableHash, read_from: &str, raw: &[MemoryRow]) {
    let (fresh, first_look): (Vec<String>, bool) = {
        let mut asked = asked_to_remove().lock().unwrap_or_else(|p| p.into_inner());
        let fresh = copies_to_remove(raw).into_iter().filter(|h| asked.insert(h.clone())).collect();
        // Once a run, an anchor that holds a delete has its 0.7 copies looked at too.
        let first_look = raw.iter().any(|r| r.deleted) && asked.insert(format!("anchor:{}", hex::encode(anchor.get_raw_39())));
        (fresh, first_look)
    };
    if fresh.is_empty() && !first_look {
        return;
    }
    let app = app.clone();
    let read_from = read_from.to_string();
    tauri::async_runtime::spawn(async move {
        let hc = app.state::<Arc<HolochainState>>();
        let Ok(manager) = hc.get() else { return };
        let Ok(key) = manager.data_key() else { return };
        let on_06 = manager.is_provisioned(&read_from).await;
        let mut removed = 0u32;
        if on_06 && !fresh.is_empty() {
            let agents: Vec<String> = manager.agents.lock().await.keys().cloned().collect();
            for agent in agents {
                let Ok(payload) = ExternIO::encode(RemoveInput { anchor: anchor.clone(), hashes: action_hashes(&fresh) }) else { continue };
                match manager.call_zome(&agent, "transcript", "remove_memory_rows", payload).await {
                    Ok(out) => removed += ExternIO::decode::<u32>(&out).unwrap_or(0),
                    Err(e) => log::info!("[memory] earlier copies of deleted rows not removed by one cell yet ({e})"),
                }
            }
        }
        // The 0.7 line: its own read when the first was of the 0.6 line.
        if crate::conductor::ports(flowsta_hc_lines::Line::V07).is_some() {
            let Ok(on_07) = crate::hc07::agents_with_apps().await else { return };
            let mut on_07: Vec<String> = on_07.into_iter().collect();
            on_07.sort();
            let there: Vec<String> = if on_06 {
                let Some(reader) = on_07.first() else { return };
                // A row reaches the 0.7 line a moment after the 0.6 line: when
                // copies were just removed there, the mark is waited for here.
                let mut found: Vec<String> = Vec::new();
                for wait in [0u64, 5, 15, 30] {
                    tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                    let Ok(Ok(views)) = tokio::time::timeout(std::time::Duration::from_secs(60), crate::hc07::app_cells().memory_rows(reader, anchor.clone())).await else { break };
                    let rows: Vec<MemoryRow> = views
                        .iter()
                        .filter_map(|view| {
                            let ee = view.entry_as::<crate::commands_holochain::EncryptedEntryRaw>().ok()?;
                            let plain = crate::transcript_crypto::decrypt(&key, &ee.nonce, &ee.cipher).ok()?;
                            let mut row = serde_json::from_slice::<MemoryRow>(&plain).ok()?;
                            row.action_hash = Some(hex::encode(&view.action_hash));
                            Some(row)
                        })
                        .collect();
                    let mut asked = asked_to_remove().lock().unwrap_or_else(|p| p.into_inner());
                    found = copies_to_remove(&rows).into_iter().filter(|h| asked.insert(h.clone())).collect();
                    if !found.is_empty() || fresh.is_empty() {
                        break;
                    }
                }
                found
            } else {
                fresh.clone()
            };
            if !there.is_empty() {
                for agent in &on_07 {
                    match crate::hc07::app_cells().write::<_, u32>(agent, "remove_memory_rows", &crate::hc07::RemoveMemoryRows { anchor: anchor.clone(), hashes: action_hashes(&there) }).await {
                        Ok(n) => removed += n,
                        Err(e) => log::info!("[memory] earlier copies of deleted rows not removed on the 0.7 line by one cell yet ({e})"),
                    }
                }
            }
        }
        if removed > 0 {
            log::info!("[memory] {removed} earlier copies of deleted rows removed from the record");
        }
    });
}

async fn rows_at(app: &tauri::AppHandle, manager: &crate::holochain::HolochainManager, agent: &str, scope: &str) -> Result<Vec<MemoryRow>, String> {
    let key = manager.data_key()?;
    // A little before now: a row stamped by the page a moment ago counts.
    let started = now_ms() - 3_000;
    let anchor = scope_anchor(scope, &key)?;
    let mut rows = raw_rows(manager, agent, anchor.clone(), &key).await?;
    // A deleted row's earlier copies leave the record too.
    remove_copies(app, anchor, agent, &rows);
    // What an offline device's backup copy brought stays in the list.
    rows.extend(read_sealed_rows(siblings_path(app, scope), &key));
    // One memory for an AI and the twins folded into it (two starters that
    // are one AI to the person): the twin's rows are this AI's too. Each
    // row keeps its own scope, so a revision of it is written where it is.
    if let Some(founding) = scope.strip_prefix("ai:") {
        for twin in crate::commands_holochain::folded_foundings(app, founding) {
            let twin_scope = format!("ai:{twin}");
            match scope_anchor(&twin_scope, &key) {
                Ok(twin_anchor) => match raw_rows(manager, agent, twin_anchor, &key).await {
                    Ok(more) => rows.extend(more),
                    Err(e) => log::warn!("[memory] the rows of a folded twin could not be read ({e}); the rest is listed"),
                },
                Err(e) => log::warn!("[memory] a folded twin's scope has no anchor ({e})"),
            }
            rows.extend(read_sealed_rows(siblings_path(app, &twin_scope), &key));
        }
    }
    Ok(update_cache(app, &key, scope, |have| reduce(with_written_since(rows, have, started))))
}

async fn write_row(manager: &crate::holochain::HolochainManager, agent: &str, row: &MemoryRow) -> Result<(), String> {
    let key = manager.data_key()?;
    let mut sealed = row.clone();
    sealed.action_hash = None;
    let plain = serde_json::to_vec(&sealed).map_err(|e| e.to_string())?;
    let (nonce, cipher) = crate::transcript_crypto::encrypt(&key, &plain)?;
    let anchor = scope_anchor(&row.scope, &key)?;
    save_sealed(manager, agent, cipher, nonce.to_vec(), anchor).await?;
    Ok(())
}

/// `YYYY-MM-DD` (UTC) for a ms epoch; empty for a time before 1970.
pub(crate) fn ymd(ms: i64) -> String {
    if ms < 0 {
        return String::new();
    }
    // Days to civil (Howard Hinnant), no calendar crate needed.
    let z = ms / 86_400_000 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// The rows of several scopes as text for a tool answer: pinned rules first
/// within each kind, grouped by kind, filtered by a topic (a case-insensitive
/// match over the text and the topics). From the per-scope cache, so the
/// answer is instant; the loader keeps the caches fresh during a chat.
pub(crate) fn rows_text_for(app: &tauri::AppHandle, key: &[u8; 32], scopes: &[String], topic: Option<&str>) -> String {
    let needle = topic.map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty());
    let mut rows: Vec<MemoryRow> = scopes.iter().flat_map(|sc| read_cache(app, key, sc)).collect();
    if let Some(n) = &needle {
        rows.retain(|r| r.text.to_lowercase().contains(n.as_str()) || r.topics.iter().any(|t| t.to_lowercase().contains(n.as_str())));
    }
    if rows.is_empty() {
        return String::new();
    }
    let mut out: Vec<String> = Vec::new();
    for (kind, heading) in [
        ("rule", "Rules (follow exactly)"),
        ("command", "Commands"),
        ("location", "Locations"),
        ("decision", "Decisions"),
        ("fact", "Facts"),
        ("note", "Notes"),
        ("episode", "Episodes"),
    ] {
        let mut of_kind: Vec<&MemoryRow> = rows.iter().filter(|r| r.kind == kind).collect();
        if of_kind.is_empty() {
            continue;
        }
        of_kind.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.updated_at.cmp(&a.updated_at)));
        out.push(format!("{heading}:"));
        for r in of_kind.iter().take(40) {
            let when = ymd(r.as_of);
            out.push(format!("- {}{}", r.text, if when.is_empty() { String::new() } else { format!(" ({when})") }));
        }
    }
    out.join("\n")
}

// ───────────── the tool's self-edit ─────────────

fn words(text: &str) -> std::collections::HashSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 2)
        .map(String::from)
        .collect()
}

/// Two rows say the same thing when one's words are mostly the other's:
/// Jaccard ≥ 0.6, or one is a sub-statement of the other. The reason the
/// old append-only project memory filled with near-duplicates.
pub(crate) fn says_the_same(a: &str, b: &str) -> bool {
    let (wa, wb) = (words(a), words(b));
    if wa.is_empty() || wb.is_empty() {
        return a.trim().eq_ignore_ascii_case(b.trim());
    }
    let inter = wa.intersection(&wb).count() as f32;
    let union = wa.union(&wb).count() as f32;
    inter / union >= 0.6 || inter >= wa.len().min(wb.len()) as f32 && wa.len().min(wb.len()) >= 3
}

/// Which live row of the scope a new statement revises, if any: one that
/// says the same thing, whatever kind it was filed under. The AI picks a
/// kind per call ("command" one time, "fact" the next), and a correction
/// filed under another kind left the old note standing beside the new one
/// (2026-10-19). Same kind first, so a rule and a note that happen to
/// agree still prefer their own; `rule` rows are the person's and are
/// never revised by an AI's note.
pub(crate) fn find_revised<'a>(live: &'a [MemoryRow], kind: &str, text: &str) -> Option<&'a MemoryRow> {
    live.iter()
        .filter(|r| r.kind == kind)
        .chain(live.iter().filter(|r| r.kind != kind && r.kind != "rule" && kind != "rule"))
        .find(|r| says_the_same(&r.text, text))
}

/// Write a row, revising a row that says the same thing instead of adding
/// a twin: the new row carries `replaces: [old id]` and the old id, so the
/// reducer shows one. Returns (action hash hex, the replaced text if any).
pub(crate) async fn upsert_row(app: &tauri::AppHandle, manager: &crate::holochain::HolochainManager, agent: &str, mut row: MemoryRow) -> Result<(String, Option<String>), String> {
    let live = rows_at(app, manager, agent, &row.scope).await.unwrap_or_default();
    let mut replaced = None;
    if let Some(old) = find_revised(&live, &row.kind, &row.text) {
        row.id = old.id.clone();
        row.pinned = row.pinned || old.pinned;
        if old.text != row.text {
            replaced = Some(old.text.clone());
        }
    }
    let key = manager.data_key()?;
    let mut sealed = row.clone();
    sealed.action_hash = None;
    let plain = serde_json::to_vec(&sealed).map_err(|e| e.to_string())?;
    let (nonce, cipher) = crate::transcript_crypto::encrypt(&key, &plain)?;
    let anchor = scope_anchor(&row.scope, &key)?;
    let hash = save_sealed(manager, agent, cipher, nonce.to_vec(), anchor).await?;
    // The cache sees the change at once.
    row.action_hash = Some(hash.clone());
    update_cache(app, &key, &row.scope, |have| {
        let mut after: Vec<MemoryRow> = have.into_iter().filter(|r| r.id != row.id).collect();
        after.push(row.clone());
        reduce(after)
    });
    Ok((hash, replaced))
}

/// After a delete: read the scope's records in the background, which takes
/// the deleted rows' earlier copies out of the record.
pub(crate) fn removal_after_delete(app: &tauri::AppHandle, scope: &str) {
    let app = app.clone();
    let scope = scope.to_string();
    tauri::async_runtime::spawn(async move {
        let hc = app.state::<Arc<HolochainState>>();
        let Ok(manager) = hc.get() else { return };
        let Some(agent) = any_agent(&manager).await else { return };
        if let Err(e) = rows_at(&app, &manager, &agent, &scope).await {
            log::info!("[memory] the records were not read after a delete ({e}); the earlier copies go at the next read");
        }
    });
}

/// Live rows of a scope through `agent` (refreshes the cache).
pub(crate) async fn rows_live(app: &tauri::AppHandle, manager: &crate::holochain::HolochainManager, agent: &str, scope: &str) -> Result<Vec<MemoryRow>, String> {
    rows_at(app, manager, agent, scope).await
}

/// For the permission card, before a `remember` runs: the text of the live
/// row (same scope and kind) the new line would revise, from the cache -
/// so the card can say "replaces: <old>" and the person approves knowing.
#[tauri::command]
pub fn memory_would_replace(
    app: tauri::AppHandle,
    scope_word: String,
    kind: String,
    text: String,
    agent_key: Option<String>,
    folder: Option<String>,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Option<String> {
    let key = hc_state.get().ok()?.data_key().ok()?;
    let scope = match scope_word.as_str() {
        "ai" | "me" | "self" => format!("ai:{}", crate::commands_holochain::founding_key_for(&app, agent_key.as_deref()?)),
        "project" => format!("project:{}", crate::project_identity::project_identity(std::path::Path::new(folder.as_deref()?))),
        _ => "person".to_string(),
    };
    let kind = match kind.as_str() {
        "command" | "location" | "decision" | "fact" | "note" => kind,
        _ => "note".to_string(),
    };
    let live = read_cache(&app, &key, &scope);
    find_revised(&live, &kind, text.trim()).filter(|r| r.text != text.trim()).map(|r| r.text.clone())
}

/// The `remember` tool: a row the AI saves for the person (`person`) or
/// for itself (`ai:<founding>`), kinds limited to what an AI may save - a
/// `rule` is the person's to save (decision 2), so a rule-shaped request
/// becomes a `note` with the words kept.
pub(crate) async fn remember_tool(app: &tauri::AppHandle, agent_key: &str, scope_word: &str, kind: &str, text: &str, project_id: Option<&str>) -> Result<String, String> {
    let hc = app.try_state::<Arc<HolochainState>>().ok_or("memory is not available yet")?;
    let manager = hc.get()?;
    let writer = if !agent_key.is_empty() && manager.is_provisioned(agent_key).await { agent_key.to_string() } else { any_agent(&manager).await.ok_or("no agent provisioned yet")? };
    let scope = match (scope_word, project_id) {
        ("ai" | "me" | "self", _) if !agent_key.is_empty() => format!("ai:{}", crate::commands_holochain::founding_key_for(app, agent_key)),
        ("project", Some(pid)) => format!("project:{pid}"),
        ("project", None) => return Err("no project is open".into()),
        _ => "person".to_string(),
    };
    let kind = match kind {
        "command" | "location" | "decision" | "fact" | "note" => kind.to_string(),
        _ => "note".to_string(),
    };
    let text = text.trim();
    if text.is_empty() {
        return Err("nothing to remember - the text was empty".into());
    }
    let row = MemoryRow {
        id: { use rand::RngCore; let mut b = [0u8; 16]; rand::thread_rng().fill_bytes(&mut b); hex::encode(b) },
        scope: scope.clone(),
        kind: kind.clone(),
        text: text.to_string(),
        structured: None,
        as_of: now_ms(),
        valid_to: None,
        saved_by: if agent_key.is_empty() { "person".into() } else { format!("ai:{}", crate::commands_holochain::founding_key_for(app, agent_key)) },
        provenance: "authored".into(),
        pinned: false,
        topics: vec![],
        replaces: vec![],
        deleted: false,
        updated_at: now_ms(),
        action_hash: None,
    };
    let (_, replaced) = upsert_row(app, &manager, &writer, row).await?;
    Ok(match replaced {
        Some(old) => format!("Updated what was remembered (replaces: \"{old}\")."),
        None => format!("Remembered as a {kind} for {}.", if scope == "person" { "them" } else if scope.starts_with("project:") { "this project" } else { "you" }),
    })
}

// ───────────── the person's facts file ↔ person-scope rows ─────────────

/// A `MemoryFact` (the facts file's record) as a person-scope row: facts
/// keep their triple in `structured`, notes are `note` rows; the fact's id
/// is the row's id, so every later edit of the fact is a revision.
pub(crate) fn fact_to_row(f: &crate::memory::MemoryFact) -> Option<MemoryRow> {
    if f.entry_kind == "synthesis" || f.entry_kind == "library" {
        return None; // derived portraits, rewritten on each device
    }
    let kind = if f.entry_kind == "note" { "note" } else { "fact" };
    let text = if kind == "fact" { format!("{} {}: {}", f.subject, f.predicate.replace('_', " "), f.value) } else { f.value.clone() };
    let provenance = match (f.provenance.as_str(), f.source_action_hash.as_deref()) {
        ("authored", _) => "authored".to_string(),
        (_, Some(h)) => format!("extracted:{h}"),
        _ => "extracted".to_string(),
    };
    let saved_by = match f.source_ai_id.as_deref() {
        Some(ai) if f.provenance != "authored" => format!("ai:{ai}"),
        _ => "person".to_string(),
    };
    Some(MemoryRow {
        id: f.id.clone(),
        scope: "person".into(),
        kind: kind.into(),
        text,
        structured: Some(serde_json::json!({
            "subject": f.subject, "predicate": f.predicate, "value": f.value,
            "confidence": f.confidence, "entry_kind": f.entry_kind, "provenance": f.provenance,
            "source_action_hash": f.source_action_hash, "source_ai_id": f.source_ai_id,
            "group_id": f.group_id, "author_identity": f.author_identity,
        })),
        as_of: f.valid_from / 1000,
        valid_to: f.valid_to.map(|t| t / 1000),
        saved_by,
        provenance,
        pinned: false,
        topics: vec![],
        replaces: vec![],
        deleted: false,
        updated_at: f.updated_at.max(1),
        action_hash: None,
    })
}

/// The reverse, for a row made on another device: the fact as the file
/// wants it (no embedding - the front end embeds notes it finds bare).
pub(crate) fn row_to_fact(r: &MemoryRow) -> Option<crate::memory::MemoryFact> {
    if r.scope != "person" || !(r.kind == "fact" || r.kind == "note") {
        return None;
    }
    let st = r.structured.clone().unwrap_or_default();
    let s = |k: &str| st[k].as_str().map(String::from);
    Some(crate::memory::MemoryFact {
        id: r.id.clone(),
        subject: s("subject").unwrap_or_else(|| "user".into()),
        predicate: s("predicate").unwrap_or_else(|| if r.kind == "note" { "note".into() } else { "fact".into() }),
        value: s("value").unwrap_or_else(|| r.text.clone()),
        confidence: st["confidence"].as_f64().unwrap_or(1.0) as f32,
        valid_from: r.as_of * 1000,
        valid_to: r.valid_to.map(|t| t * 1000),
        source_action_hash: s("source_action_hash"),
        source_ai_id: s("source_ai_id"),
        owner_scope: "personal".into(),
        key_scope: "personal".into(),
        entry_kind: s("entry_kind").unwrap_or_else(|| r.kind.clone()),
        provenance: s("provenance").unwrap_or_else(|| if r.provenance == "authored" { "authored".into() } else { "extracted".into() }),
        author_identity: s("author_identity"),
        embedding: None,
        group_id: s("group_id"),
        created_at: r.as_of * 1000,
        updated_at: r.updated_at,
    })
}

/// What a facts-file save changed, as rows: a changed or new fact is a
/// revision, a removed fact a deletion. Pure; the caller writes them.
pub(crate) fn facts_delta(before: &[crate::memory::MemoryFact], after: &[crate::memory::MemoryFact]) -> Vec<MemoryRow> {
    use std::collections::HashMap;
    let was: HashMap<&str, &crate::memory::MemoryFact> = before.iter().map(|f| (f.id.as_str(), f)).collect();
    let now_ids: std::collections::HashSet<&str> = after.iter().map(|f| f.id.as_str()).collect();
    let mut out = Vec::new();
    for f in after {
        let changed = match was.get(f.id.as_str()) {
            None => true,
            Some(b) => b.value != f.value || b.valid_to != f.valid_to || b.predicate != f.predicate || b.subject != f.subject,
        };
        if changed {
            if let Some(mut r) = fact_to_row(f) {
                r.updated_at = r.updated_at.max(now_ms());
                out.push(r);
            }
        }
    }
    for f in before {
        if !now_ids.contains(f.id.as_str()) {
            if let Some(mut r) = fact_to_row(f) {
                r.deleted = true;
                r.updated_at = now_ms();
                out.push(r);
            }
        }
    }
    out
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Called by every facts-file save: the delta goes to the network in the
/// background through any provisioned agent. Nothing waits on it.
pub(crate) fn mirror_person_facts(app: &tauri::AppHandle, before: Vec<crate::memory::MemoryFact>, after: Vec<crate::memory::MemoryFact>) {
    let rows = facts_delta(&before, &after);
    if rows.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(hc) = app.try_state::<Arc<HolochainState>>() else { return };
        let Ok(manager) = hc.get() else { return };
        let Some(agent) = any_agent(&manager).await else { return };
        let mut written = 0usize;
        for r in &rows {
            match write_row(&manager, &agent, r).await {
                Ok(()) => written += 1,
                Err(e) => log::warn!("[memory-rows] mirror of fact {} failed: {}", &r.id[..r.id.len().min(8)], e),
            }
        }
        log::info!("[memory-rows] {} of {} fact change(s) mirrored to the person's rows", written, rows.len());
    });
}

// ───────────── an AI's authored knowledge ↔ ai-scope rows ─────────────

/// Knowledge the person gave the AI by hand: authored, not from a document
/// (document chunks are the library's; the episodic index is derived).
fn is_authored_note(e: &crate::transcript_memory::TranscriptEmbedding) -> bool {
    e.kind == "authored" && e.source.is_none()
}

pub(crate) fn knowledge_to_row(e: &crate::transcript_memory::TranscriptEmbedding, founding: &str) -> MemoryRow {
    MemoryRow {
        id: e.id.clone(),
        scope: format!("ai:{founding}"),
        kind: "note".into(),
        text: e.text.clone(),
        structured: None,
        as_of: e.created_at,
        valid_to: None,
        saved_by: "person".into(),
        provenance: "authored".into(),
        pinned: false,
        topics: vec![],
        replaces: vec![],
        deleted: false,
        updated_at: e.created_at.max(1),
        action_hash: None,
    }
}

/// The reverse: a note from another device as the index wants it - no
/// vector (the front end embeds bare authored items it finds).
pub(crate) fn row_to_knowledge(r: &MemoryRow) -> Option<crate::transcript_memory::TranscriptEmbedding> {
    if r.kind != "note" || !r.scope.starts_with("ai:") {
        return None;
    }
    Some(crate::transcript_memory::TranscriptEmbedding {
        id: r.id.clone(),
        conversation_hash: "authored".into(),
        role: "authored".into(),
        text: r.text.clone(),
        vector: vec![],
        kind: "authored".into(),
        created_at: r.as_of,
        source: None,
    })
}

/// What a knowledge save changed, as rows (new or changed text = revision,
/// removed = deletion). Pure.
pub(crate) fn knowledge_delta(before: &[crate::transcript_memory::TranscriptEmbedding], after: &[crate::transcript_memory::TranscriptEmbedding], founding: &str) -> Vec<MemoryRow> {
    use std::collections::HashMap;
    let was: HashMap<&str, &crate::transcript_memory::TranscriptEmbedding> = before.iter().filter(|e| is_authored_note(e)).map(|e| (e.id.as_str(), e)).collect();
    let now: HashMap<&str, &crate::transcript_memory::TranscriptEmbedding> = after.iter().filter(|e| is_authored_note(e)).map(|e| (e.id.as_str(), e)).collect();
    let mut out = Vec::new();
    for (id, e) in &now {
        if was.get(id).map(|b| b.text != e.text).unwrap_or(true) {
            let mut r = knowledge_to_row(e, founding);
            r.updated_at = r.updated_at.max(now_ms());
            out.push(r);
        }
    }
    for (id, e) in &was {
        if !now.contains_key(id) {
            let mut r = knowledge_to_row(e, founding);
            r.deleted = true;
            r.updated_at = now_ms();
            out.push(r);
        }
    }
    out
}

/// Called by every knowledge-index save for an AI (`ai_id` = its agent on
/// this device): the authored notes' delta goes to the AI's rows in the
/// background, through the AI's own agent.
pub(crate) fn mirror_ai_knowledge(app: &tauri::AppHandle, ai_id: &str, before: Vec<crate::transcript_memory::TranscriptEmbedding>, after: Vec<crate::transcript_memory::TranscriptEmbedding>) {
    let founding = crate::commands_holochain::founding_key_for(app, ai_id);
    let rows = knowledge_delta(&before, &after, &founding);
    if rows.is_empty() {
        return;
    }
    let (app, agent) = (app.clone(), ai_id.to_string());
    tauri::async_runtime::spawn(async move {
        let Some(hc) = app.try_state::<Arc<HolochainState>>() else { return };
        let Ok(manager) = hc.get() else { return };
        let writer = if manager.is_provisioned(&agent).await { agent } else { match any_agent(&manager).await { Some(a) => a, None => return } };
        let mut written = 0usize;
        for r in &rows {
            match write_row(&manager, &writer, r).await {
                Ok(()) => written += 1,
                Err(e) => log::warn!("[memory-rows] mirror of knowledge {} failed: {}", &r.id[..r.id.len().min(8)], e),
            }
        }
        log::info!("[memory-rows] {} of {} knowledge change(s) mirrored to the AI's rows", written, rows.len());
    });
}

/// Once per AI per profile: its authored notes become `ai:` rows; then
/// every round, notes from the other devices join its index here (bare,
/// embedded by the front end).
async fn migrate_and_reconcile_ai_knowledge(app: &tauri::AppHandle, manager: &crate::holochain::HolochainManager, agent: &str) -> Result<(usize, usize), String> {
    let key = manager.data_key()?;
    let founding = crate::commands_holochain::founding_key_for(app, agent);
    let scope = format!("ai:{founding}");
    let root = crate::profile::root(app)?;
    let marker = root.join(format!("memory-rows-migrated-{}", &founding[..founding.len().min(16)]));
    let items = crate::transcript_memory::read_for(app, &key, agent)?;
    let mut live = rows_at(app, manager, agent, &scope).await?;
    let mut migrated = 0usize;
    if !marker.exists() {
        let have: std::collections::HashSet<&str> = live.iter().map(|r| r.id.as_str()).collect();
        for e in items.iter().filter(|e| is_authored_note(e)) {
            if have.contains(e.id.as_str()) {
                continue;
            }
            let mut r = knowledge_to_row(e, &founding);
            r.provenance = "migrated:ai-knowledge;authored".into();
            write_row(manager, agent, &r).await?;
            migrated += 1;
        }
        let _ = std::fs::write(&marker, now_ms().to_string());
        if migrated > 0 {
            live = rows_at(app, manager, agent, &scope).await?;
        }
    }
    let mut merged = items.clone();
    let mut adopted = 0usize;
    for r in &live {
        let Some(incoming) = row_to_knowledge(r) else { continue };
        match merged.iter_mut().find(|e| e.id == incoming.id) {
            Some(cur) if cur.text == incoming.text => {}
            Some(cur) => {
                cur.text = incoming.text;
                cur.vector.clear(); // the words changed: embed again here
                adopted += 1;
            }
            None => {
                merged.push(incoming);
                adopted += 1;
            }
        }
    }
    let live_ids: std::collections::HashSet<&str> = live.iter().map(|r| r.id.as_str()).collect();
    let before_len = merged.len();
    merged.retain(|e| !is_authored_note(e) || live_ids.contains(e.id.as_str()) || e.created_at > now_ms() - 120_000);
    if adopted > 0 || merged.len() != before_len {
        crate::transcript_memory::write_for(app, &key, agent, &merged)?;
        log::info!("[memory-rows] {}: knowledge index updated from the AI's rows: {} adopted, {} removed", &agent[..agent.len().min(8)], adopted, before_len - merged.len());
    }
    Ok((migrated, adopted))
}

const MIGRATED_MARKER: &str = "memory-rows-migrated";

/// Once per profile: every fact in the file becomes a person-scope row
/// (provenance kept), so the person's memory joins their network. Then
/// `reconcile_person_rows` keeps the file current with rows written on
/// the other devices. Runs after the conductor is up; silent until then.
pub async fn migrate_and_reconcile_person_memory(app: &tauri::AppHandle) -> Result<(usize, usize), String> {
    let hc = app.try_state::<Arc<HolochainState>>().ok_or("holochain state missing")?;
    let manager = hc.get()?;
    let key = manager.data_key()?;
    let agent = any_agent(&manager).await.ok_or("no agent provisioned yet")?;
    let root = crate::profile::root(app)?;
    let marker = root.join(MIGRATED_MARKER);
    let facts = crate::memory::read_facts(app, &key)?;
    let mut live = rows_at(app, &manager, &agent, "person").await?;
    let mut migrated = 0usize;
    if !marker.exists() {
        let have: std::collections::HashSet<&str> = live.iter().map(|r| r.id.as_str()).collect();
        for f in &facts {
            if have.contains(f.id.as_str()) {
                continue;
            }
            if let Some(mut r) = fact_to_row(f) {
                r.provenance = format!("migrated:memory-facts;{}", r.provenance);
                write_row(&manager, &agent, &r).await?;
                migrated += 1;
            }
        }
        let _ = std::fs::write(&marker, now_ms().to_string());
        if migrated > 0 {
            log::info!("[memory-rows] {} fact(s) migrated to the person's rows", migrated);
            live = rows_at(app, &manager, &agent, "person").await?;
        }
    }
    // Rows from the other devices (or edits made there) into this file.
    let mut merged = facts.clone();
    let mut adopted = 0usize;
    for r in &live {
        let Some(incoming) = row_to_fact(r) else { continue };
        match merged.iter_mut().find(|f| f.id == incoming.id) {
            Some(cur) if cur.updated_at >= incoming.updated_at => {}
            Some(cur) => {
                let embedding = cur.embedding.take();
                *cur = incoming;
                if cur.value == r.structured.as_ref().and_then(|s| s["value"].as_str()).unwrap_or("") {
                    cur.embedding = embedding; // same words, same vector
                }
                adopted += 1;
            }
            None => {
                merged.push(incoming);
                adopted += 1;
            }
        }
    }
    // Deletions made elsewhere: a fact whose row is gone (reduced away).
    let live_ids: std::collections::HashSet<&str> = live.iter().map(|r| r.id.as_str()).collect();
    let before_len = merged.len();
    if marker.exists() {
        let deleted_elsewhere: std::collections::HashSet<String> = facts
            .iter()
            .filter(|f| f.entry_kind != "synthesis" && f.entry_kind != "library" && !live_ids.contains(f.id.as_str()) && f.updated_at < now_ms() - 120_000)
            .map(|f| f.id.clone())
            .collect();
        merged.retain(|f| !deleted_elsewhere.contains(&f.id));
    }
    if adopted > 0 || merged.len() != before_len {
        crate::memory::write_facts(app, &key, &merged)?;
        log::info!("[memory-rows] facts file updated from the person's rows: {} adopted, {} removed", adopted, before_len - merged.len());
    }
    Ok((migrated, adopted))
}

/// Startup: one migration + reconcile after the conductor settles, then a
/// reconcile every five minutes while the app is open.
pub fn start_person_memory_sync(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut wait = std::time::Duration::from_secs(75);
        loop {
            tokio::time::sleep(wait).await;
            wait = std::time::Duration::from_secs(300);
            match migrate_and_reconcile_person_memory(&app).await {
                Ok((0, 0)) => {}
                Ok((m, a)) => log::info!("[memory-rows] round: {} migrated, {} adopted", m, a),
                Err(e) => log::debug!("[memory-rows] round skipped: {}", e),
            }
            // Every AI this device has provisioned: its authored knowledge.
            if let Some(hc) = app.try_state::<Arc<HolochainState>>() {
                if let Ok(manager) = hc.get() {
                    let agents: Vec<String> = manager.ai_agents().await;
                    for agent in agents {
                        match migrate_and_reconcile_ai_knowledge(&app, &manager, &agent).await {
                            Ok((0, 0)) => {}
                            Ok((m, a)) => log::info!("[memory-rows] {}: knowledge round: {} migrated, {} adopted", &agent[..agent.len().min(8)], m, a),
                            Err(e) => log::debug!("[memory-rows] {}: knowledge round skipped: {}", &agent[..agent.len().min(8)], e),
                        }
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deleted_rows_earlier_copies_are_the_ones_to_remove() {
        let at = |id: &str, text: &str, t: i64, deleted: bool, hash: &str| {
            let mut r = row(id, text, t);
            r.deleted = deleted;
            r.action_hash = Some(hash.to_string());
            r
        };
        let raw = vec![at("a", "first", 10, false, "h1"), at("a", "second", 20, false, "h2"), at("a", "", 30, true, "h3"), at("b", "kept", 10, false, "h4"), at("b", "kept, changed", 20, false, "h5")];
        assert_eq!(copies_to_remove(&raw), vec!["h1".to_string(), "h2".to_string()], "every copy of the deleted row but its mark; a live row keeps its history");
        // Brought back after the delete (a newer live copy): nothing is removed.
        let mut back = raw.clone();
        back.push(at("a", "again", 40, false, "h6"));
        assert!(copies_to_remove(&back).is_empty());
    }

    #[test]
    fn a_row_saved_while_the_records_were_being_read_is_not_lost_from_this_devices_copy() {
        let row = |id: &str, text: &str, at: i64| -> MemoryRow {
            serde_json::from_value(serde_json::json!({ "id": id, "scope": "memory", "kind": "note", "text": text, "as_of": at, "saved_by": "person", "provenance": "authored", "pinned": false, "deleted": false, "updated_at": at })).expect("a row")
        };
        // The read started at 1,000 and answers with what the records held then.
        let read = vec![row("a", "old", 100), row("b", "from another device", 900)];
        // Meanwhile this device saved a new row, and a newer revision of an old one.
        let copy = vec![row("a", "old", 100), row("c", "saved during the read", 1_200), row("a2", "older, not in the records' answer", 50)];
        let merged = reduce(with_written_since(read, copy, 1_000));
        let ids: Vec<&str> = merged.iter().map(|r| r.id.as_str()).collect();
        assert!(ids.contains(&"c"), "the row saved during the read stays: {ids:?}");
        assert!(ids.contains(&"a") && ids.contains(&"b"), "what the records answered is all there: {ids:?}");
        assert!(!ids.contains(&"a2"), "a row the copy held from before the read, which the records no longer answer with, is not kept alive: {ids:?}");
    }


    #[test]
    fn a_backup_carries_memorys_scope_and_each_projects() {
        use crate::memory_block::Ptr;
        use crate::memory_items::{keep, meta_of, Audience, Item, ItemType, Keep};
        let item = |id: &str, audience: Audience| {
            let (row, _) = keep(&[], Keep { id: id.into(), text: "Deploy with make ship.", item_type: ItemType::Detail, ptr: Ptr { c: 1, s: 1, t: 1, a: 0, b: 0 }, as_of: 1, by: "person", audience: Some(audience), kind: "exchange", why: "pressed", quote: None, subject: None, now: 1 }).ok().unwrap();
            Item { meta: meta_of(&row).unwrap(), row }
        };
        let items = vec![item("it-1", Audience::Project { project: "p-items".into() }), item("it-2", Audience::All), item("it-3", Audience::Project { project: "p-folder".into() })];
        let scopes = scopes_for_backup(vec!["p-folder".into(), String::new()], &items);
        assert_eq!(scopes, vec!["memory".to_string(), "projects".to_string(), "project:p-folder".to_string(), "project:p-items".to_string()], "memory's rows first; a project once, whether a folder or an item names it");
        assert_eq!(scopes_for_backup(Vec::new(), &[]), vec!["memory".to_string(), "projects".to_string()], "what was kept is in the backup before any project exists");
    }


    /// A backup of a made-up memory: every kind of thing that must come
    /// back, sealed scope by scope the way a backup holds it.
    fn made_up_backup(key: &[u8; 32]) -> (serde_json::Value, Vec<MemoryRow>) {
        use crate::memory_block::Ptr;
        use crate::memory_items::{confirm, forget, keep, meta_of, replace, Audience, Item, ItemType, Keep};
        use base64::Engine;
        let item = |id: &str, text: &str, seq: u32, audience: Audience| {
            let (row, _) = keep(&[], Keep { id: id.into(), text, item_type: ItemType::Detail, ptr: Ptr { c: 100, s: seq, t: 100, a: 0, b: 0 }, as_of: 10, by: "person", audience: Some(audience), kind: "exchange", why: "pressed", quote: None, subject: Some("sub-1".into()), now: 10 }).ok().unwrap();
            Item { meta: meta_of(&row).unwrap(), row }
        };
        let older = item("it-old", "Free delivery starts at $40.", 1, Audience::All);
        let newer = item("it-new", "Free delivery starts at $60.", 2, Audience::All);
        let confirmed = item("it-sure", "The oven is serviced on Mondays.", 3, Audience::Ai { ai: "uhCAkAtlas".into() });
        let gone = item("it-gone", "The old supplier's phone number.", 4, Audience::All);
        let memory = vec![
            replace(&older, "it-new", Some("Free delivery starts at $60."), "tidy", 20).0,
            newer.row.clone(),
            confirm(&confirmed, 30).0,
            forget(&gone, 40).0,
            crate::memory_subjects::subject_row(&crate::memory_subjects::Subject { id: "sub-1".into(), name: "Suppliers".into(), name_accepted: true, from: crate::memory_subjects::MadeFrom::ByHand, merged_into: None }, 50),
            crate::memory_use::conv_row(&crate::memory_use::ConvUse { started_at: 700, audience: None, private: true, excluded: Vec::new() }, 60),
            crate::memory_use::conv_row(&crate::memory_use::ConvUse { started_at: 800, audience: Some(Audience::Ai { ai: "uhCAkAtlas".into() }), private: false, excluded: vec![3] }, 61),
            crate::memory_notes::doc_row(&crate::memory_notes::DocUse { reach: "note".into(), doc_id: Some("doc-1".into()), content_id: None, line: None, folder: None, name: "prices.md".into(), at: 70 }, 70, false),
            crate::memory_tidy::tidy_off_row(true, 80),
        ];
        let rule = |id: &str, scope: &str, text: &str| MemoryRow { scope: scope.into(), kind: "rule".into(), ..row(id, text, 90) };
        let person = vec![rule("r-1", "person", "Answer in short sentences."), row("n-1", "A note, not a rule.", 91)];
        let project = vec![rule("r-2", "project:p-shop", "Deploy with make ship."), rule("r-3", "project:p-shop", "Never push on Fridays.")];
        let sealed = |rows: &[MemoryRow]| base64::engine::general_purpose::STANDARD.encode(seal_rows(key, rows).unwrap());
        let backup = serde_json::json!({ "memory_rows": { "scopes": { "memory": sealed(&memory), "person": sealed(&person), "project:p-shop": sealed(&project) } } });
        (backup, memory)
    }

    #[test]
    fn everything_in_memory_comes_back_from_a_backup() {
        use crate::memory_items::{items, ItemState};
        let key = [9u8; 32];
        let (backup, memory) = made_up_backup(&key);
        let back = rows_in_backup(&key, &backup);
        assert_eq!(back.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(), vec!["memory", "person", "project:p-shop"]);
        // Onto a device that holds nothing: every row, exactly as it was.
        let (rows, adopted) = fold_rows(Vec::new(), back[0].1.clone());
        assert_eq!(adopted, memory.len());
        for was in &memory {
            assert_eq!(rows.iter().find(|r| r.id == was.id), Some(was), "{} comes back as it was", was.id);
        }
        let kept = items(&rows);
        let of = |id: &str| kept.iter().find(|i| i.row.id == id).unwrap();
        assert_eq!((of("it-old").meta.state, of("it-old").meta.replaced_by.as_deref(), of("it-old").meta.now.as_deref(), of("it-old").meta.state_by.as_str(), of("it-old").meta.state_at), (ItemState::Replaced, Some("it-new"), Some("Free delivery starts at $60."), "tidy", 20), "what replaced what, by what, and when");
        assert_eq!(of("it-sure").meta.confirmed.as_ref().map(|c| (c.at, c.how.as_str())), Some((30, "pressed")), "what the person confirmed");
        assert_eq!(of("it-sure").meta.audience, crate::memory_items::Audience::Ai { ai: "uhCAkAtlas".into() }, "who can use it");
        assert_eq!(of("it-gone").meta.state, ItemState::Forgotten, "a forgotten item is still forgotten");
        assert_eq!(of("it-new").meta.subject.as_deref(), Some("sub-1"));
        let subjects = crate::memory_subjects::subjects(&rows);
        assert_eq!(subjects.iter().map(|s| (s.name.as_str(), s.name_accepted)).collect::<Vec<_>>(), vec![("Suppliers", true)], "a subject and its accepted name");
        let uses = crate::memory_use::conv_uses(&rows);
        assert!(crate::memory_use::is_private(&uses, 700), "a private conversation is private again");
        assert_eq!(uses.iter().find(|u| u.started_at == 800).map(|u| (u.audience.clone(), u.excluded.clone())), Some((Some(crate::memory_items::Audience::Ai { ai: "uhCAkAtlas".into() }), vec![3])), "a conversation for one AI, and a message not to be used");
        assert_eq!(crate::memory_notes::doc_uses(&rows).iter().map(|(_, u)| u.name.as_str()).collect::<Vec<_>>(), vec!["prices.md"], "a note on the Not used list");
        assert!(crate::memory_tidy::tidy_is_off(&rows), "tidying turned off stays off");
        // What the person is told came back.
        assert_eq!(counts_in_backup(&key, &backup), (3, 3), "three kept items (the forgotten one is not counted) and three rules, the project's among them");
        assert_eq!(counts_of("person", &back[1].1), (0, 1), "a note in the person's scope is not a rule");
    }

    #[test]
    fn a_second_restore_adds_nothing_and_a_row_that_already_arrived_is_not_doubled() {
        let key = [9u8; 32];
        let (backup, memory) = made_up_backup(&key);
        let theirs = rows_in_backup(&key, &backup).remove(0).1;
        let (once, first) = fold_rows(Vec::new(), theirs.clone());
        let (twice, second) = fold_rows(once.clone(), theirs.clone());
        assert_eq!((first, second), (memory.len(), 0));
        assert_eq!(once.len(), twice.len(), "nothing is doubled");
        // The same item confirmed on another device after the backup: its
        // newer revision is the one that stays.
        let later = MemoryRow { updated_at: 5_000, text: "Free delivery starts at $65.".into(), ..memory[1].clone() };
        let (merged, adopted) = fold_rows(vec![later.clone()], theirs);
        assert_eq!(merged.iter().filter(|r| r.id == "it-new").collect::<Vec<_>>(), vec![&later], "one row, the newer");
        assert_eq!(adopted, memory.len() - 1, "the backup's older revision of it is not counted as restored");
        // A backup read with another key gives nothing, and nothing is lost.
        assert!(rows_in_backup(&[1u8; 32], &backup).is_empty());
    }

    fn row(id: &str, text: &str, at: i64) -> MemoryRow {
        MemoryRow {
            id: id.into(), scope: "person".into(), kind: "note".into(), text: text.into(), structured: None,
            as_of: at, valid_to: None, saved_by: "person".into(), provenance: "authored".into(), pinned: false,
            topics: vec![], replaces: vec![], deleted: false, updated_at: at, action_hash: Some(format!("h{at}")),
        }
    }

    #[test]
    fn the_newest_revision_per_id_wins_a_deletion_is_a_record_and_pinned_rules_come_first() {
        let mut deleted = row("b", "gone", 30);
        deleted.deleted = true;
        let mut rule = row("r", "always ask before sending", 5);
        rule.kind = "rule".into();
        rule.pinned = true;
        let rows = vec![row("a", "old", 10), row("a", "new", 20), row("b", "live", 20), deleted, rule, row("c", "c", 15)];
        let out = reduce(rows);
        let ids: Vec<&str> = out.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["r", "a", "c"], "pinned first, then newest; b is deleted");
        assert_eq!(out[1].text, "new");
    }

    #[test]
    fn a_same_time_tie_prefers_the_deletion_then_the_same_revision_on_every_device_and_line() {
        let mut d = row("a", "x", 10);
        d.deleted = true;
        d.action_hash = Some("h1".into());
        let mut l = row("a", "y", 10);
        l.action_hash = Some("h9".into());
        assert!(reduce(vec![l.clone(), d.clone()]).is_empty());
        assert!(reduce(vec![d, l]).is_empty(), "order of arrival does not matter");
        // Two revisions at the same moment: the winner follows their content,
        // so the 0.6 and 0.7 copies (each line gives its own action hash)
        // pick the same one.
        let p = row("a", "p", 10);
        let q = row("a", "q", 10);
        let winner = reduce(vec![p.clone(), q.clone()])[0].text.clone();
        assert_eq!(reduce(vec![q.clone(), p.clone()])[0].text, winner, "order of arrival does not matter");
        let on_line = |r: &MemoryRow, h: &str| MemoryRow { action_hash: Some(h.into()), ..r.clone() };
        assert_eq!(reduce(vec![on_line(&p, "h1"), on_line(&q, "h9")])[0].text, winner, "0.6 hashes");
        assert_eq!(reduce(vec![on_line(&p, "h9"), on_line(&q, "h1")])[0].text, winner, "0.7 hashes, the other way round");
    }

    fn fact(id: &str, kind: &str, value: &str, at: i64) -> crate::memory::MemoryFact {
        crate::memory::MemoryFact {
            id: id.into(), subject: "user".into(), predicate: if kind == "note" { "note".into() } else { "likes".into() }, value: value.into(),
            confidence: 0.9, valid_from: at * 1000, valid_to: None, source_action_hash: Some("abc".into()), source_ai_id: Some("ai1".into()),
            owner_scope: "personal".into(), key_scope: "personal".into(), entry_kind: kind.into(), provenance: "extracted".into(),
            author_identity: None, embedding: Some(vec![0.1, 0.2]), group_id: None, created_at: at * 1000, updated_at: at,
        }
    }

    #[test]
    fn a_fact_round_trips_through_a_row_and_portraits_never_travel() {
        let f = fact("f1", "fact", "cycling", 1_700_000_000_000);
        let r = fact_to_row(&f).unwrap();
        assert_eq!((r.kind.as_str(), r.scope.as_str(), r.id.as_str()), ("fact", "person", "f1"));
        assert_eq!(r.text, "user likes: cycling");
        assert_eq!(r.saved_by, "ai:ai1");
        assert_eq!(r.provenance, "extracted:abc");
        let back = row_to_fact(&r).unwrap();
        assert_eq!((back.predicate.as_str(), back.value.as_str(), back.entry_kind.as_str()), ("likes", "cycling", "fact"));
        assert_eq!(back.valid_from, f.valid_from);
        assert!(back.embedding.is_none(), "vectors are per device");
        let mut portrait = fact("s", "synthesis", "…", 1);
        portrait.entry_kind = "synthesis".into();
        assert!(fact_to_row(&portrait).is_none());
        let n = fact("n1", "note", "I prefer short answers", 5);
        assert_eq!(fact_to_row(&n).unwrap().kind, "note");
    }

    #[test]
    fn a_save_mirrors_only_what_changed_and_a_removal_is_a_deletion() {
        let before = vec![fact("a", "fact", "tea", 10), fact("b", "fact", "dogs", 10), fact("c", "note", "gone", 10)];
        let mut b2 = fact("b", "fact", "cats", 20);
        b2.updated_at = 20;
        let after = vec![fact("a", "fact", "tea", 10), b2, fact("d", "note", "new", 30)];
        let delta = facts_delta(&before, &after);
        let mut ids: Vec<(String, bool)> = delta.iter().map(|r| (r.id.clone(), r.deleted)).collect();
        ids.sort();
        assert_eq!(ids, vec![("b".to_string(), false), ("c".to_string(), true), ("d".to_string(), false)]);
    }

    fn knowledge(id: &str, text: &str, kind: &str, doc: bool) -> crate::transcript_memory::TranscriptEmbedding {
        crate::transcript_memory::TranscriptEmbedding {
            id: id.into(), conversation_hash: "authored".into(), role: "authored".into(), text: text.into(), vector: vec![0.5],
            kind: kind.into(), created_at: 100,
            source: if doc { Some(crate::transcript_memory::KnowledgeSource { doc_id: "d".into(), filename: "f.pdf".into(), size_bytes: 1 }) } else { None },
        }
    }

    #[test]
    fn only_hand_given_knowledge_travels_never_document_chunks_or_the_episodic_index() {
        let before = vec![knowledge("k1", "The office opens at nine", "authored", false)];
        let after = vec![
            knowledge("k1", "The office opens at nine", "authored", false),
            knowledge("k2", "Call the supplier on Mondays", "authored", false),
            knowledge("doc", "chunk of a pdf", "authored", true),
            knowledge("ep", "a turn", "episodic", false),
        ];
        let rows = knowledge_delta(&before, &after, "found-1");
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id.as_str(), rows[0].scope.as_str(), rows[0].kind.as_str()), ("k2", "ai:found-1", "note"));
        let gone = knowledge_delta(&after, &before, "found-1");
        assert_eq!(gone.iter().filter(|r| r.deleted).map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["k2"]);
        let back = row_to_knowledge(&rows[0]).unwrap();
        assert!(back.vector.is_empty(), "a vector is per device");
        assert_eq!(back.kind, "authored");
    }

    #[test]
    fn ymd_reads_a_millisecond_epoch_as_a_utc_date() {
        assert_eq!(ymd(0), "1970-01-01");
        assert_eq!(ymd(951_782_400_000), "2000-02-29");
        assert_eq!(ymd(1_791_686_974_094), "2026-10-11");
        assert_eq!(ymd(-5), "");
    }

    #[test]
    fn a_statement_that_says_the_same_revises_the_old_row_instead_of_adding_a_twin() {
        let live = vec![row("c1", "Run npm test before every commit", 10), row("l1", "The API lives in src/api", 10)];
        let mut live = live;
        live[0].kind = "command".into();
        live[1].kind = "location".into();
        assert_eq!(find_revised(&live, "command", "Always run npm test before each commit").map(|r| r.id.as_str()), Some("c1"));
        assert!(find_revised(&live, "command", "Deploy with firebase deploy").is_none());
        // Another kind is NOT another row: the AI picks a kind per call, and a
        // correction filed under a new kind must still replace the old note (10-19).
        assert_eq!(find_revised(&live, "location", "Run npm test before every commit").map(|r| r.id.as_str()), Some("c1"));
        assert!(says_the_same("use short answers", "Use short answers."));
        assert!(!says_the_same("the office opens at nine", "call the supplier on mondays"));
    }

    #[test]
    fn another_devices_facts_fold_in_by_id_newer_wins_vectors_stay_per_device() {
        let mut mine = vec![fact("a", "fact", "tea", 10), fact("b", "note", "old words", 10)];
        let mut b2 = fact("b", "note", "new words", 20);
        b2.embedding = Some(vec![9.0]);
        let mut portrait = fact("s", "synthesis", "…", 99);
        portrait.entry_kind = "synthesis".into();
        let n = merge_facts(&mut mine, vec![fact("a", "fact", "tea", 5), b2, fact("c", "fact", "dogs", 30), portrait]);
        assert_eq!(n, 2, "b updated, c added; a older, the portrait never");
        assert_eq!(mine.len(), 3);
        let b = mine.iter().find(|f| f.id == "b").unwrap();
        assert_eq!(b.value, "new words");
        assert!(b.embedding.is_none(), "the words changed: embed here");
        assert!(mine.iter().find(|f| f.id == "c").unwrap().embedding.is_none());
    }

    #[test]
    fn a_person_revision_outranks_a_later_tidying_revision() {
        use crate::memory_block::Ptr;
        use crate::memory_items::{confirm, keep, meta_of, replace, Item, ItemState, ItemType, Keep};
        let now = 1_772_000_000_000i64;
        let (kept, _) = keep(&[], Keep { id: "it-1".into(), text: "Use the small plan.", item_type: ItemType::Decision, ptr: Ptr { c: 1, s: 0, t: 1, a: 0, b: 5 }, as_of: now - 9000, by: "ai:juno", audience: None, kind: "exchange", why: "settled", quote: None, subject: None, now: now - 5000 }).ok().unwrap();
        let item = |row: &MemoryRow| Item { row: row.clone(), meta: meta_of(row).unwrap() };
        // On the laptop the person confirms it; on the desktop, which has
        // not seen that yet, tidying replaces it a moment later.
        let (confirmed, _) = confirm(&item(&kept), now - 3000);
        let (tidied, _) = replace(&item(&kept), "it-2", None, "tidy", now - 1000);
        for order in [vec![kept.clone(), confirmed.clone(), tidied.clone()], vec![tidied.clone(), kept.clone(), confirmed.clone()], vec![confirmed.clone(), tidied.clone(), kept.clone()]] {
            let reduced = reduce_at(order, now);
            let m = meta_of(&reduced[0]).unwrap();
            assert_eq!((reduced.len(), m.state, m.confirmed.is_some()), (1, ItemState::Current, true), "what the person confirmed stands");
        }
        // Tidying that knew of the confirmation (its revision carries it) is an ordinary later revision.
        let (knowing, _) = replace(&item(&confirmed), "it-2", None, "tidy", now - 500);
        assert_eq!(meta_of(&reduce_at(vec![confirmed.clone(), knowing], now)[0]).unwrap().state, ItemState::Replaced);
        // An unconfirmed item is replaced by tidying as usual.
        assert_eq!(meta_of(&reduce_at(vec![kept.clone(), tidied.clone()], now)[0]).unwrap().state, ItemState::Replaced);
        // And the person's own later change always stands.
        let (replaced_by_hand, _) = replace(&item(&confirmed), "it-2", None, "person", now - 100);
        assert_eq!(meta_of(&reduce_at(vec![tidied, confirmed, replaced_by_hand], now)[0]).unwrap().state, ItemState::Replaced);
        // Rows that are not items are untouched by the rule.
        let (a, b) = (row("x", "old", now - 10), row("x", "new", now - 5));
        assert_eq!(reduce_at(vec![a, b], now)[0].text, "new");
    }

    #[test]
    fn a_future_stamp_does_not_win() {
        let now = 1_772_000_000_000i64;
        let day = 24 * 60 * 60 * 1000i64;
        // A device whose clock is a year ahead wrote "wrong clock" last week
        // (stamped next year); this device writes "right" today.
        let ahead = row("x", "from the wrong clock", now + 365 * day);
        let today = row("x", "right", now);
        // The far stamp is ordered as this device's "now": anything written
        // after now stands over it, in either order of arrival.
        let later = row("x", "written after it", now + 2);
        assert_eq!(reduce_at(vec![ahead.clone(), later.clone()], now + 1)[0].text, "written after it");
        assert_eq!(reduce_at(vec![later, ahead.clone()], now + 1)[0].text, "written after it");
        // Without the rule it would have won for a year.
        assert_eq!(reduce_at(vec![ahead.clone(), today.clone()], now + 366 * day)[0].text, "from the wrong clock");
        // Within a day ahead (ordinary clock drift) the stamp is believed.
        let drift = row("x", "an hour ahead", now + 3_600_000);
        assert_eq!(reduce_at(vec![today.clone(), drift], now)[0].text, "an hour ahead");
        let _ = today;
    }

    #[test]
    fn the_row_is_group_ready_the_only_per_person_field_is_saved_by() {
        // the memory design §3 / §13.6: a group cell adds membership and an
        // agreement; nothing in the row changes. Guard the shape: no owner,
        // user, identity or device field may creep in beside `saved_by`.
        let r = row("x", "hello", 1);
        let v = serde_json::to_value(&r).unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        let allowed = ["id", "scope", "kind", "text", "structured", "as_of", "valid_to", "saved_by", "provenance", "pinned", "topics", "replaces", "deleted", "updated_at", "action_hash"];
        for k in &keys {
            assert!(allowed.contains(k), "unexpected field on MemoryRow: {k}");
        }
        for k in &keys {
            let lk = k.to_lowercase();
            assert!(!(lk.contains("owner") || lk.contains("user") || lk.contains("identity") || lk.contains("device")), "per-person field outside saved_by: {k}");
        }
    }

    #[test]
    fn a_merge_replaces_its_sources() {
        let mut merged = row("m", "one row for both", 50);
        merged.replaces = vec!["a".into(), "b".into()];
        let out = reduce(vec![row("a", "a", 10), row("b", "b", 20), merged]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "m");
    }

    #[test]
    fn scope_anchors_are_stable_per_key_and_distinct_per_scope_and_an_ai_scope_is_its_founding_key() {
        let k1 = [1u8; 32];
        let k2 = [2u8; 32];
        let a = scope_anchor("person", &k1).unwrap();
        assert_eq!(a, scope_anchor("person", &k1).unwrap());
        assert_ne!(a, scope_anchor("person", &k2).unwrap(), "another network, another anchor");
        assert_ne!(a, scope_anchor("project:abc", &k1).unwrap());
        let founding = hex::encode([0x84u8, 0x20, 0x24].iter().chain([7u8; 36].iter()).copied().collect::<Vec<u8>>());
        let ai = scope_anchor(&format!("ai:{founding}"), &k1).unwrap();
        assert_eq!(ai, AnyLinkableHash::from(AgentPubKey::from_raw_39(hex::decode(&founding).unwrap())));
        assert!(scope_anchor("ai:zz", &k1).is_err());
    }
}

#[cfg(test)]
mod revision_tests {
    use super::{find_revised, MemoryRow};

    fn row(id: &str, kind: &str, text: &str) -> MemoryRow {
        MemoryRow {
            id: id.into(), scope: "project:p".into(), kind: kind.into(), text: text.into(), structured: None, as_of: 1, valid_to: None,
            saved_by: "ai:x".into(), provenance: "authored".into(), pinned: false, topics: vec![], replaces: vec![], deleted: false, updated_at: 1, action_hash: None,
        }
    }

    #[test]
    fn a_correction_replaces_the_note_whatever_kind_the_ai_filed_it_under() {
        let live = vec![row("cmd", "command", "The project's build command is `make all`."), row("loc", "location", "Tests live in tests/.")];
        let hit = find_revised(&live, "fact", "The project's build command is `make build` (corrected from `make all`).").expect("the command is revised");
        assert_eq!(hit.id, "cmd");
        assert!(find_revised(&live, "note", "The deploy target is staging.").is_none(), "a new statement is new");
    }

    #[test]
    fn the_same_kind_is_preferred_and_a_rule_is_never_revised_by_a_note() {
        let live = vec![row("n", "note", "Run the linter before every commit."), row("c", "command", "Run the linter before every commit.")];
        assert_eq!(find_revised(&live, "command", "Run the linter before every commit.").unwrap().id, "c");
        let rules = vec![row("r", "rule", "Always end every reply with the word Pineapple.")];
        assert!(find_revised(&rules, "note", "Always end every reply with the word Pineapple.").is_none(), "the person's rule stands");
    }
}
