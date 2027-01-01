//! The change record of a project turn: which files differ after it, by
//! path and fingerprint, which instructions were given, for whom and by
//! which AI. It is kept in the reply's own signed record, beside its steps,
//! approvals and model. It says what the app saw, not why.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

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
    /// When the turn began.
    began: SystemTime,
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
    *looks() = folder.map(|f| Looks { folder: f.to_path_buf(), newest: None, start: None, began: SystemTime::now() });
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
        (l.start, l.began) = (None, SystemTime::now());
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
    /// "edited": a step named it as the one it edits. "command": a command
    /// the AI ran names it. "during": it changed while the AI worked, and
    /// nothing says by whom.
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

/// The project's own check, run after the work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Checked {
    command: String,
    /// "passed", "failed", or "slow": stopped at its time limit.
    status: String,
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
    /// The folder the paths start from, as this computer has it.
    top: String,
    files: Vec<FileChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    check: Option<Checked>,
    instructions: Vec<Given>,
}

/// A path a step or a command has, as one from the project's top on.
/// `folder`: where the session works, which can be a folder inside the
/// project, or a link to it.
fn from_top(path: &Path, folder: &Path, top: &Path) -> Option<String> {
    let whole = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let (real_folder, real_top) = (whole(folder), whole(top));
    let below = |rest: &Path| real_folder.strip_prefix(&real_top).ok().map(|f| f.join(rest));
    let rest = if path.is_absolute() {
        match path.strip_prefix(folder).or_else(|_| path.strip_prefix(&real_folder)) {
            Ok(rest) => below(rest)?,
            Err(_) => path.strip_prefix(top).or_else(|_| path.strip_prefix(&real_top)).ok()?.to_path_buf(),
        }
    } else {
        below(path)?
    };
    let mut parts: Vec<String> = Vec::new();
    for part in rest.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => _ = parts.pop()?,
            part => parts.push(part.as_os_str().to_string_lossy().into_owned()),
        }
    }
    Some(parts.join("/"))
}

/// The files among `changed` that a command names. A bare name counts for a
/// file in a folder only when no other changed file has it.
fn named_by<'a>(command: &str, changed: &[&'a str], folder: &Path, top: &Path) -> Vec<&'a str> {
    let between = |c: char| c.is_whitespace() || "'\"`;|&<>()=,".contains(c);
    let mut out = Vec::new();
    for word in command.split(between).filter(|w| !w.is_empty() && !w.starts_with('-')) {
        let word = word.replace('\\', "/");
        let exact = from_top(Path::new(&word), folder, top);
        if let Some(path) = changed.iter().find(|c| exact.as_deref() == Some(**c)) {
            out.push(*path);
            continue;
        }
        let tail = format!("/{}", word.trim_start_matches("./"));
        let mut like = changed.iter().filter(|c| c.ends_with(&tail));
        if let (Some(path), None) = (like.next(), like.next()) {
            out.push(*path);
        }
    }
    out
}

fn record_files(start: Option<&Look>, now: &Look, folder: &Path, edited: &[Edited], commands: &[String]) -> (Vec<FileChange>, bool) {
    let inside = |path: &str| from_top(Path::new(path), folder, &now.top);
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
    let changed: Vec<String> = all.iter().map(|m| m.path.clone()).collect();
    let changed: Vec<&str> = changed.iter().map(String::as_str).collect();
    let by_commands: std::collections::HashSet<&str> = commands.iter().flat_map(|c| named_by(c, &changed, folder, &now.top)).collect();
    let mut files: Vec<FileChange> = all
        .into_iter()
        .map(|file| {
            let by_a_step = named.iter().any(|(p, _)| *p == file.path);
            FileChange { lines: lines_of(&file.path), how: if by_a_step { "edited" } else if by_commands.contains(file.path.as_str()) { "command" } else { "during" }, file }
        })
        .collect();
    // What a step named is kept first when not all of it is.
    if !whole {
        files.sort_by_key(|f| f.how != "edited");
        files.truncate(FILES_IN_A_RECORD);
    }
    (files, whole)
}

/// The check counts for this turn when it ran in it, and after the last
/// change to what the turn changed.
fn check_after(last: crate::checks::ChecksResult, began: SystemTime, top: &Path, files: &[FileChange]) -> Option<Checked> {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(last.at);
    // Its time has whole seconds.
    let ends = at + Duration::from_secs(1);
    if !matches!(last.status.as_str(), "passed" | "failed" | "slow") || ends < began {
        return None;
    }
    let changed_later = files.iter().filter_map(|f| top.join(&f.file.path).symlink_metadata().ok()?.modified().ok()).any(|t| t > ends);
    (!changed_later).then_some(Checked { command: last.command, status: last.status })
}

/// The turn ended: what it changed, for its record. None: no project is
/// open. `commands`: those the AI ran that can change a file.
#[tauri::command]
pub async fn project_turn_changed(app: tauri::AppHandle, edited: Vec<Edited>, commands: Vec<String>, ai: Option<String>, ai_name: String) -> Result<Option<TurnRecord>, String> {
    use tauri::Manager;
    let copy = app.state::<crate::agent_bridge::AgentBridgeState>().copy_id().await;
    let at = looks().as_ref().map(|l| l.folder.to_string_lossy().into_owned());
    let last = match at {
        Some(folder) => crate::checks::project_checks_last(app.clone(), folder).await.ok().flatten(),
        None => None,
    };
    tokio::task::spawn_blocking(move || {
        let Some((folder, start, turn_began)) = looks().as_mut().map(|l| (l.folder.clone(), l.start.take(), l.began)) else { return Ok(None) };
        let began = std::time::Instant::now();
        let now = look_again(&folder);
        // A message sent while the AI works ends this record and not the
        // work: what follows is compared with how the files are here.
        if let Some(l) = looks().as_mut().filter(|l| l.folder == folder) {
            (l.start, l.began) = (Some(now.clone()), SystemTime::now());
        }
        let (files, whole) = record_files(start.as_deref(), &now, &folder, &edited, &commands);
        let check = last.and_then(|c| check_after(c, turn_began, &now.top, &files));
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
            top: now.top.to_string_lossy().into_owned(),
            files,
            check,
            instructions,
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A file of a turn's record.
#[derive(Debug, Clone, Deserialize)]
pub struct Was {
    path: String,
    was: Option<String>,
    now: Option<String>,
}

/// Files that are not as they were before the turn, after it was undone.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct AfterUndo {
    /// Changed after the turn by somebody, and left alone.
    left: Vec<String>,
    /// Still as the turn left them: no step that can be taken back did it.
    stays: Vec<String>,
}

fn after_undo(top: &Path, files: Vec<Was>) -> AfterUndo {
    let mut out = AfterUndo::default();
    for f in files {
        let now = crate::project_look::print_now(top, &f.path);
        if now == f.was {
            continue;
        }
        if now == f.now { out.stays.push(f.path) } else { out.left.push(f.path) }
    }
    out
}

/// The turn was undone: which of its files are not as they were. The
/// session hears of the others with the next message.
#[tauri::command]
pub async fn project_turn_undone(top: String, files: Vec<Was>) -> Result<AfterUndo, String> {
    tokio::task::spawn_blocking(move || {
        let mut back: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
        let after = after_undo(Path::new(&top), files);
        back.retain(|p| !after.left.contains(p) && !after.stays.contains(p));
        if !back.is_empty() {
            crate::project_told::undone(back);
        }
        after
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_an_undo_it_is_known_what_is_not_as_it_was() {
        let top = tempfile::tempdir().unwrap();
        let print = |text: &str| Some(crate::project_look::print_text(text));
        let of = |path: &str, was: Option<String>, now: Option<String>| Was { path: path.into(), was, now };
        for (name, text) in [("back.txt", "one"), ("since.txt", "mine"), ("built.txt", "two")] {
            std::fs::write(top.path().join(name), text).unwrap();
        }
        let files = vec![
            of("back.txt", print("one"), print("two")),
            of("made.txt", None, print("two")),
            of("since.txt", print("one"), print("two")),
            of("built.txt", print("one"), print("two")),
            of("deleted.txt", print("one"), None),
        ];
        assert_eq!(after_undo(top.path(), files), AfterUndo { left: vec!["since.txt".into()], stays: vec!["built.txt".into(), "deleted.txt".into()] });
    }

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
        let (files, whole) = record_files(Some(&start), &now, &top, &edited, &["rm old.txt".into()]);
        assert!(whole);
        let short: Vec<_> = files.iter().map(|f| (f.file.path.as_str(), f.how, f.lines, f.file.was.is_some(), f.file.now.is_some())).collect();
        assert_eq!(short, [
            ("made-by-command.txt", "during", None, false, true),
            ("old.txt", "command", None, true, false),
            ("src/home.txt", "edited", Some((4, 1)), true, true),
        ]);
        // The start is not known: only what a step named, as it is now.
        let (files, _) = record_files(None, &now, &top, &[edit(home, Some((3, 1)))], &[]);
        assert_eq!(files.len(), 1);
        assert!(files[0].file.was.is_none() && files[0].file.now.is_some());
        let kept = serde_json::to_value(&files[0]).unwrap();
        assert_eq!((kept["path"].as_str(), kept["how"].as_str()), (Some("src/home.txt"), Some("edited")));
        // Opened in a folder inside the project, a step's own short path
        // starts there, and the record's from the top.
        let (files, _) = record_files(Some(&start), &now, &top.join("src"), &[edit("home.txt".into(), None)], &[]);
        assert!(files.iter().any(|f| f.file.path == "src/home.txt" && f.how == "edited"));
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_command_is_named_for_a_file_only_when_it_names_that_file() {
        let (top, folder) = (Path::new("/p"), Path::new("/p"));
        let changed = ["README.md", "docs/README.md", "src/app.css", "src/a.ts", "lib/a.ts"];
        let by = |command: &str| named_by(command, &changed, folder, top);
        assert_eq!(by("cp docs/README.md README.md"), ["docs/README.md", "README.md"]);
        assert_eq!(by("sed -i 's/a/b/' ./README.md"), ["README.md"]);
        assert_eq!(by("rm '/p/src/app.css'"), ["src/app.css"]);
        assert_eq!(by("cd src && touch app.css"), ["src/app.css"]);
        assert_eq!(by("echo hi >README.md"), ["README.md"]);
        // Two files have that name: nothing says which.
        assert_eq!(by("cd src && touch a.ts"), Vec::<&str>::new());
        assert_eq!(by("npm run format"), Vec::<&str>::new());
        assert_eq!(by("rm /elsewhere/README.md.bak ../README.md"), Vec::<&str>::new());
        assert_eq!(named_by("touch app.css", &changed, Path::new("/p/src"), top), ["src/app.css"]);
    }

    #[test]
    fn a_check_counts_only_when_it_ran_in_the_turn_and_after_its_last_change() {
        let top = std::env::temp_dir().join(format!("yoai-check-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&top).unwrap();
        std::fs::write(top.join("a.txt"), "x").unwrap();
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        let ran = |status: &str, at: u64| crate::checks::ChecksResult { folder: String::new(), status: status.into(), command: "npm test".into(), summary: String::new(), at };
        let files = [FileChange { file: Moved { path: "a.txt".into(), was: None, now: Some("x".into()) }, how: "edited", lines: None }];
        let began = SystemTime::now() - Duration::from_secs(60);
        let says = |r| check_after(r, began, &top, &files).map(|c| c.status);
        assert_eq!(says(ran("passed", now + 1)).as_deref(), Some("passed"));
        assert_eq!(says(ran("slow", now + 1)).as_deref(), Some("slow"));
        assert_eq!(says(ran("passed", now - 30)), None, "a file was changed after it");
        assert_eq!(says(ran("passed", now - 300)), None, "an earlier turn's");
        assert_eq!(says(ran("running", now + 1)), None);
        let _ = std::fs::remove_dir_all(&top);
    }
}
