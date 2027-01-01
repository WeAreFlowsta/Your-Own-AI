//! The change record of a project turn: which files differ after it, by
//! path and fingerprint, which instructions were given, for whom and by
//! which AI. It is kept in the reply's own signed record, beside its steps,
//! approvals and model. It says what the app saw, not why.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::project_look::{look, moved, Look, Moved};

/// A prompt waits this long for the look before it. A large project's first
/// look may take longer; that turn's record then says its start is not known.
const WAIT_AT_MOST: Duration = Duration::from_secs(2);
/// More files than this in one turn, and the record is not complete.
const FILES_IN_A_RECORD: usize = 2_000;

/// The look as the running turn began, and the newest there is.
struct Looks {
    folder: PathBuf,
    newest: Option<Arc<Look>>,
    start: Option<Arc<Look>>,
}
static LOOKS: Mutex<Option<Looks>> = Mutex::new(None);

fn looks() -> std::sync::MutexGuard<'static, Option<Looks>> {
    LOOKS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Look again, reading only what changed since the newest look.
fn look_again(folder: &Path) -> Arc<Look> {
    let known = looks().as_ref().filter(|l| l.folder == folder).and_then(|l| l.newest.clone());
    let now = Arc::new(look(folder, known.as_deref()));
    if let Some(l) = looks().as_mut().filter(|l| l.folder == folder) {
        l.newest = Some(now.clone());
    }
    now
}

/// A session opened in this folder (the copy, when it works in one).
/// `None`: one that is not a project's.
pub(crate) fn session_began(folder: Option<&Path>) {
    *looks() = folder.map(|f| Looks { folder: f.to_path_buf(), newest: None, start: None });
    if let Some(folder) = folder.map(Path::to_path_buf) {
        std::thread::spawn(move || {
            let began = std::time::Instant::now();
            let first = look_again(&folder);
            log::info!("[changes] the project was looked at in {} ms{}", began.elapsed().as_millis(), if first.complete { "" } else { ", not all of it" });
        });
    }
}

/// A prompt is about to go out: how the files are now.
pub(crate) async fn turn_began() {
    let Some(folder) = looks().as_mut().map(|l| {
        l.start = None;
        l.folder.clone()
    }) else {
        return;
    };
    let at = folder.clone();
    let look = tokio::task::spawn_blocking(move || look_again(&at));
    match tokio::time::timeout(WAIT_AT_MOST, look).await {
        Ok(Ok(now)) => {
            if let Some(l) = looks().as_mut().filter(|l| l.folder == folder) {
                l.start = Some(now);
            }
        }
        _ => log::info!("[changes] the look before this turn was not ready in time"),
    }
}

/// A file a step of the turn named as the one it edits.
#[derive(Debug, Clone, Deserialize)]
pub struct Edited {
    path: String,
    added: Option<u32>,
    removed: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChange {
    #[serde(flatten)]
    file: Moved,
    /// "edited": a step named it. "during": it changed while the AI worked.
    how: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    lines: Option<(u32, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Given {
    name: String,
    print: String,
    /// How many single instructions it holds.
    count: usize,
}

#[derive(Debug, Serialize)]
pub struct TurnRecord {
    /// The shape of this record. A newer one is shown as such, never dropped.
    v: u32,
    /// The person, by the identity their records belong to. None: this
    /// computer has never been connected to one.
    person: Option<String>,
    ai: Option<String>,
    ai_name: String,
    /// The copy of the project it was done in.
    #[serde(skip_serializing_if = "Option::is_none")]
    copy: Option<String>,
    /// False: how the files were before this turn is not known.
    start: bool,
    complete: bool,
    files: Vec<FileChange>,
    instructions: Vec<Given>,
}

fn record_files(start: Option<&Look>, now: &Look, edited: &[Edited]) -> (Vec<FileChange>, bool) {
    let inside = |path: &str| -> Option<String> {
        let at = Path::new(path);
        let rest = if at.is_absolute() { at.strip_prefix(&now.top).ok()? } else { at };
        Some(rest.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
    };
    let named: Vec<(String, &Edited)> = edited.iter().filter_map(|e| Some((inside(&e.path)?, e))).collect();
    let lines_of = |path: &str| {
        let mine = named.iter().filter(|(p, _)| p == path).map(|(_, e)| (e.added, e.removed));
        mine.fold(None, |sum: Option<(u32, u32)>, one| match (sum, one) {
            (sum, (Some(a), Some(r))) => Some(sum.map_or((a, r), |(x, y)| (x + a, y + r))),
            (sum, _) => sum,
        })
    };
    let all: Vec<Moved> = match start {
        Some(start) => moved(start, now),
        // Without a start only what a step named can be said to have changed.
        None => {
            let mut paths: Vec<&String> = named.iter().map(|(p, _)| p).collect();
            paths.sort();
            paths.dedup();
            paths.into_iter().map(|p| Moved { path: p.clone(), was: None, now: crate::project_look::print_now(&now.top, p) }).collect()
        }
    };
    let whole = all.len() <= FILES_IN_A_RECORD;
    let mut files: Vec<FileChange> = all
        .into_iter()
        .map(|file| {
            let by_a_step = named.iter().any(|(p, _)| *p == file.path);
            FileChange { lines: lines_of(&file.path), how: if by_a_step { "edited" } else { "during" }, file }
        })
        .collect();
    // What a step named is kept first when not all of it is.
    if !whole {
        files.sort_by_key(|f| f.how != "edited");
        files.truncate(FILES_IN_A_RECORD);
    }
    (files, whole)
}

/// The turn ended: what it changed, for its record. None: no project is open.
#[tauri::command]
pub async fn project_turn_changed(app: tauri::AppHandle, edited: Vec<Edited>, ai: Option<String>, ai_name: String) -> Result<Option<TurnRecord>, String> {
    use tauri::Manager;
    let copy = app.state::<crate::agent_bridge::AgentBridgeState>().copy_id().await;
    tokio::task::spawn_blocking(move || {
        let Some((folder, start)) = looks().as_mut().map(|l| (l.folder.clone(), l.start.take())) else { return Ok(None) };
        let began = std::time::Instant::now();
        let now = look_again(&folder);
        let (files, whole) = record_files(start.as_deref(), &now, &edited);
        log::info!("[changes] a turn: {} files, {} of them by a step; looked at in {} ms", files.len(), files.iter().filter(|f| f.how == "edited").count(), began.elapsed().as_millis());
        let instructions = crate::project_told::given().into_iter().map(|(name, text)| Given { print: crate::project_look::print_text(&text), count: crate::project_instructions::count_in(&text), name }).collect();
        Ok(Some(TurnRecord {
            v: 1,
            person: crate::profile::bound_identity(&app),
            ai,
            ai_name,
            copy,
            start: start.is_some(),
            complete: whole && now.complete && start.as_ref().is_none_or(|s| s.complete),
            files,
            instructions,
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(path: String, lines: Option<(u32, u32)>) -> Edited {
        Edited { path, added: lines.map(|l| l.0), removed: lines.map(|l| l.1) }
    }

    #[test]
    fn a_record_says_which_files_a_step_named_and_which_changed_beside_it() {
        let top = std::env::temp_dir().join(format!("yoai-turn-{}", rand::random::<u64>()));
        std::fs::create_dir_all(top.join("src")).unwrap();
        let top = top.canonicalize().unwrap();
        std::fs::write(top.join("src/home.txt"), "one").unwrap();
        std::fs::write(top.join("old.txt"), "old").unwrap();
        let start = look(&top, None);
        std::fs::write(top.join("src/home.txt"), "two").unwrap();
        std::fs::write(top.join("made-by-command.txt"), "x").unwrap();
        std::fs::remove_file(top.join("old.txt")).unwrap();
        let now = look(&top, Some(&start));
        let home = top.join("src/home.txt").to_string_lossy().into_owned();
        // Edited twice, and one that was named and not changed in the end.
        let edited = [edit(home.clone(), Some((3, 1))), edit("src/home.txt".into(), Some((1, 0))), edit("src/same.txt".into(), None), edit("/elsewhere/x.txt".into(), None)];
        let (files, whole) = record_files(Some(&start), &now, &edited);
        assert!(whole);
        let short: Vec<_> = files.iter().map(|f| (f.file.path.as_str(), f.how, f.lines, f.file.was.is_some(), f.file.now.is_some())).collect();
        assert_eq!(short, [
            ("made-by-command.txt", "during", None, false, true),
            ("old.txt", "during", None, true, false),
            ("src/home.txt", "edited", Some((4, 1)), true, true),
        ]);
        // The start is not known: only what a step named, as it is now.
        let (files, _) = record_files(None, &now, &[edit(home, Some((3, 1)))]);
        assert_eq!(files.len(), 1);
        assert!(files[0].file.was.is_none() && files[0].file.now.is_some());
        let kept = serde_json::to_value(&files[0]).unwrap();
        assert_eq!((kept["path"].as_str(), kept["how"].as_str()), (Some("src/home.txt"), Some("edited")));
        let _ = std::fs::remove_dir_all(&top);
    }
}
