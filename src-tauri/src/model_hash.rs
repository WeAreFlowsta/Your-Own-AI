//! Model artifact hashes - the incorruptible half of model provenance.
//!
//! A transcript entry records which model FILE answered (by filename);
//! the hash proves which exact artifact that was - nobody can swap
//! weights and inherit the name. Hashes live in a plain manifest
//! (model-hashes.json - hashes are not secrets) keyed by filename, with
//! size+mtime so a changed file is never vouched for by a stale hash.
//!
//! Hashing reads the whole file (GGUFs run to tens of GB), so it only
//! ever happens in a background task, one file at a time: after a
//! download completes, and as a startup backfill for files downloaded
//! before this existed.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use tauri::Manager;

#[derive(Serialize, Deserialize, Clone)]
struct HashEntry {
    sha256: String,
    size: u64,
    mtime: i64,
}

fn manifest_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|d| d.join("model-hashes.json"))
}

fn read_manifest(app: &tauri::AppHandle) -> HashMap<String, HashEntry> {
    let Some(p) = manifest_path(app) else {
        return HashMap::new();
    };
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_manifest(app: &tauri::AppHandle, m: &HashMap<String, HashEntry>) {
    let Some(p) = manifest_path(app) else { return };
    if let Ok(s) = serde_json::to_string_pretty(m) {
        let _ = std::fs::write(p, s);
    }
}

fn mtime_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The recorded hash for a model filename, if we have hashed that exact
/// file (size and mtime must still match). None for online model ids
/// and files not yet hashed - a record simply omits the field then.
pub(crate) fn get(app: &tauri::AppHandle, model: &str) -> Option<String> {
    if !model.to_lowercase().ends_with(".gguf") {
        return None;
    }
    let dir = crate::llm::get_models_dir(app).ok()?;
    let path = dir.join(model);
    let m = read_manifest(app);
    let current = |name: &str| -> Option<String> {
        let meta = std::fs::metadata(dir.join(name)).ok()?;
        let e = m.get(name)?;
        (e.size == meta.len() && e.mtime == mtime_secs(&meta)).then(|| e.sha256.clone())
    };
    // A sharded model answers as a set: the digest of its shards' hashes in
    // order - one value that changes if any part changes, absent until every
    // part has been hashed.
    if let Some((_, 1, n)) = crate::gguf::shard_name_parts(&path) {
        if n > 1 {
            let mut all = Sha256::new();
            for p in crate::gguf::shard_paths(&path, n) {
                let name = p.file_name()?.to_string_lossy().to_string();
                all.update(current(&name)?.as_bytes());
                all.update(b"\n");
            }
            return Some(hex::encode(all.finalize()));
        }
    }
    current(model)
}

/// Hash one file and store it. Blocking - call from a blocking task.
const HASH_JOB: &str = "model file checks";
/// Reads between two looks at the machine check: 64 x 8 MB.
const READS_PER_LOOK: usize = 64;

/// Wait while the computer is busy (machine.rs): a hash keeps its value, so
/// waiting costs nothing, and minutes of disk and a core are not taken from
/// what the person is doing.
fn wait_for_calm() {
    while !crate::machine::may_run(crate::machine::Work::Heavy, HASH_JOB) {
        std::thread::sleep(std::time::Duration::from_secs(30));
    }
}

/// The file's hash now: the one already known, or made on the spot for
/// work the person asked for and is waiting on (it does not wait for the
/// computer to be calm). None when the file cannot be read.
pub(crate) async fn ensure(app: &tauri::AppHandle, model: &str) -> Option<String> {
    if let Some(h) = get(app, model) {
        return Some(h);
    }
    if !model.to_lowercase().ends_with(".gguf") {
        return None;
    }
    // A model in several parts has one hash made of every part's: each part
    // not hashed yet is hashed here. Hashing the first alone left the whole
    // without a hash, so a graded model in parts was reported with none and
    // the result shipped for it could not be matched (Qwen4, 2026-12-09).
    let dir = crate::llm::get_models_dir(app).ok()?;
    let names = part_names(&dir.join(model), model);
    let a = app.clone();
    let made = tauri::async_runtime::spawn_blocking(move || {
        for name in &names {
            if !is_current(&a, name) {
                hash_file(&a, name, false)?;
            }
        }
        Ok::<(), String>(())
    })
    .await;
    if let Ok(Err(e)) = &made {
        log::warn!("[model-hash] {} failed: {}", model, e);
    }
    get(app, model)
}

/// The files a model's hash is made of: the file itself, or every part
/// when it is the first of several (pure).
fn part_names(path: &std::path::Path, model: &str) -> Vec<String> {
    if let Some((_, 1, n)) = crate::gguf::shard_name_parts(path) {
        if n > 1 {
            return crate::gguf::shard_paths(path, n).iter().filter_map(|p| p.file_name().map(|f| f.to_string_lossy().to_string())).collect();
        }
    }
    vec![model.to_string()]
}

/// Is this one file's recorded hash for the file as it is now?
fn is_current(app: &tauri::AppHandle, name: &str) -> bool {
    let Ok(dir) = crate::llm::get_models_dir(app) else { return false };
    let Ok(meta) = std::fs::metadata(dir.join(name)) else { return false };
    read_manifest(app).get(name).is_some_and(|e| e.size == meta.len() && e.mtime == mtime_secs(&meta))
}

fn note_file_blocking(app: &tauri::AppHandle, filename: &str) -> Result<(), String> {
    hash_file(app, filename, true)
}

fn hash_file(app: &tauri::AppHandle, filename: &str, patient: bool) -> Result<(), String> {
    let dir = crate::llm::get_models_dir(app)?;
    let path = dir.join(filename);
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    let mut f = std::fs::File::open(&path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 8 * 1024 * 1024];
    let mut reads = 0usize;
    loop {
        reads += 1;
        if patient && reads % READS_PER_LOOK == 0 {
            wait_for_calm();
        }
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let sha256 = hex::encode(hasher.finalize());
    let mut m = read_manifest(app);
    m.insert(
        filename.to_string(),
        HashEntry {
            sha256: sha256.clone(),
            size: meta.len(),
            mtime: mtime_secs(&meta),
        },
    );
    write_manifest(app, &m);
    log::info!("[model-hash] {} = sha256:{}...", filename, &sha256[..16]);
    Ok(())
}

/// Hash every model file that lacks a current manifest entry, one at a
/// time. Cheap when everything is already hashed (metadata reads only).
pub(crate) fn backfill_async(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Never race the engine for the disk: the most likely moment for
        // this to run is right after a download, exactly when the user's
        // first question is loading that same multi-GB file. Waiting out
        // the load window costs nothing - the hash's value is durable.
        tokio::time::sleep(std::time::Duration::from_secs(90)).await;
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let Ok(dir) = crate::llm::get_models_dir(&app) else {
                return;
            };
            let Ok(entries) = std::fs::read_dir(&dir) else {
                return;
            };
            let manifest = read_manifest(&app);
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.to_lowercase().ends_with(".gguf") {
                    continue;
                }
                let Ok(meta) = entry.metadata() else { continue };
                let current = manifest
                    .get(&name)
                    .map(|e| e.size == meta.len() && e.mtime == mtime_secs(&meta))
                    .unwrap_or(false);
                if current {
                    continue;
                }
                wait_for_calm();
                if let Err(e) = note_file_blocking(&app, &name) {
                    log::warn!("[model-hash] {} failed: {}", name, e);
                }
            }
            crate::machine::done(HASH_JOB);
        })
        .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_in_parts_is_hashed_part_by_part() {
        let first = "Qwen4-35B-A3B-Q4_K_M-00001-of-00003.gguf";
        let names = part_names(std::path::Path::new("/models").join(first).as_path(), first);
        assert_eq!(names, vec!["Qwen4-35B-A3B-Q4_K_M-00001-of-00003.gguf", "Qwen4-35B-A3B-Q4_K_M-00002-of-00003.gguf", "Qwen4-35B-A3B-Q4_K_M-00003-of-00003.gguf"]);
        // One file is itself; a later part asked for by name is itself too.
        assert_eq!(part_names(std::path::Path::new("/models/One.gguf"), "One.gguf"), vec!["One.gguf"]);
        let second = "Qwen4-35B-A3B-Q4_K_M-00002-of-00003.gguf";
        assert_eq!(part_names(std::path::Path::new("/models").join(second).as_path(), second), vec![second]);
    }
}
