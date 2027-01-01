//! "Work on a copy": a project conversation works in a copy of a git
//! project, and the person's own files stay as they are until they bring
//! the changes in.
//!
//! The copy is a git worktree in the app's own folder, at the project's
//! commit, with what is not committed yet. In the project nothing shows: no
//! branch, no commit, no stash. The starting point (the base) is a tree
//! that only a hidden ref holds: a commit there would show in
//! `git log --all` and in every program that draws the history.
//!
//! Changes come in as whole files, byte for byte, and only when none of
//! them was changed in the project too. Nothing is ever committed for the
//! person. It is not a sandbox: a command can still reach any file.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};

/// The project's version in a file that holds both.
const THEIRS: &str = "changed in the project";
const BEFORE: &str = "before";
const OURS: &str = "changed in the copy";
/// Folders of installed packages: linked, since a check needs them and a
/// copy would take minutes and gigabytes.
const LINKED: [&str; 4] = ["node_modules", ".venv", "venv", "vendor"];
/// A file git ignores (`.env` and the like) comes along up to this size.
const IGNORED_FILE_AT_MOST: u64 = 1024 * 1024;
const IGNORED_FILES_AT_MOST: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WorkCopy {
    pub id: String,
    /// The top folder of the person's own git project.
    pub project: PathBuf,
    /// The folder that was opened, from the top folder on.
    pub inside: PathBuf,
    /// What is a link into the project, from the top folder on.
    links: Vec<String>,
    /// The conversation that works in it, once that has its record.
    #[serde(default)]
    pub conversation: Option<String>,
    /// Where the copy is kept, with what belongs to it.
    #[serde(skip)]
    place: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    New,
    Changed,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Change {
    pub path: String,
    pub kind: Kind,
    /// Lines added and taken out; `None` for what is not text.
    pub lines: Option<(u32, u32)>,
    /// The person changed this file in the project too.
    pub both: bool,
    /// And what they did was delete it.
    pub gone: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "lowercase")]
pub(crate) enum Brought {
    Done { files: usize },
    /// Nothing was written. These were changed in both places.
    Both { files: Vec<String>, ready: usize },
    /// Nothing was written. These still hold both versions, marked.
    Unfinished { files: Vec<String> },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Undone {
    pub files: usize,
    /// Changed since they were brought in, and left alone.
    pub left: Vec<String>,
}

/// A file as git knows it: mode and content.
type Entry = (String, String);
type Entries = BTreeMap<String, Option<Entry>>;

#[derive(Serialize, Deserialize)]
struct Before {
    /// The base before the changes were brought in.
    base: String,
    files: Vec<BeforeFile>,
}

#[derive(Serialize, Deserialize)]
struct BeforeFile {
    path: String,
    /// The file's place under `before/`, when it was there.
    kept: Option<String>,
    /// What was brought in.
    after: Option<Entry>,
}

/// The files that are still to be put back as they were, because that did
/// not work the first time.
const OWED: &str = "owed.json";
/// How many bare `=======` lines each file put together may hold.
const TOGETHER: &str = "together.json";

// ── git ────────────────────────────────────────────────────────────────────

struct Git<'a> {
    at: &'a Path,
    index: Option<&'a Path>,
    input: Option<Vec<u8>>,
}

impl<'a> Git<'a> {
    fn at(at: &'a Path) -> Self {
        Git { at, index: None, input: None }
    }
    fn index(mut self, index: &'a Path) -> Self {
        self.index = Some(index);
        self
    }
    fn input(mut self, input: Vec<u8>) -> Self {
        self.input = Some(input);
        self
    }

    fn output(self, args: &[&str]) -> Result<std::process::Output, String> {
        let git = crate::mcp::which_sync("git").ok_or("git is not installed on this computer.")?;
        let mut command = std::process::Command::new(git);
        crate::mcp::quiet(&mut command);
        // The project's own hooks are for the person's commits, not for this.
        let no_hooks = if cfg!(windows) { "core.hooksPath=NUL" } else { "core.hooksPath=/dev/null" };
        command.arg("-C").arg(self.at);
        for setting in [no_hooks, "core.quotePath=false", "core.safecrlf=false", "core.longpaths=true", "advice.addEmbeddedRepo=false", "gc.auto=0"] {
            command.args(["-c", setting]);
        }
        for inherited in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY"] {
            command.env_remove(inherited);
        }
        command.env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C").args(args);
        if let Some(index) = self.index {
            command.env("GIT_INDEX_FILE", index);
        }
        command.stdin(if self.input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|e| format!("git could not be started: {e}"))?;
        if let (Some(input), Some(mut pipe)) = (self.input, child.stdin.take()) {
            pipe.write_all(&input).map_err(|e| format!("git did not take its input: {e}"))?;
        }
        child.wait_with_output().map_err(|e| format!("git did not finish: {e}"))
    }

    fn run(self, args: &[&str]) -> Result<Vec<u8>, String> {
        let out = self.output(args)?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        let said = String::from_utf8_lossy(&out.stderr);
        Err(format!("git {}: {}", args.first().unwrap_or(&""), said.trim()))
    }

    fn line(self, args: &[&str]) -> Result<String, String> {
        Ok(String::from_utf8_lossy(&self.run(args)?).trim().to_string())
    }
}

fn names(bytes: &[u8]) -> Result<Vec<String>, String> {
    bytes
        .split(|b| *b == 0)
        .filter(|n| !n.is_empty())
        .map(|n| String::from_utf8(n.to_vec()).map_err(|_| "A file here has a name that cannot be read.".to_string()))
        .collect()
}

/// Everything in `top` as it is now, as a tree. The folder's own index is
/// read and never written.
fn snapshot(top: &Path, scratch: &Path, leave_out: &[String]) -> Result<String, String> {
    let index = scratch.join(format!("index-{}", rand::random::<u64>()));
    let own = PathBuf::from(Git::at(top).line(&["rev-parse", "--git-path", "index"])?);
    let own = if own.is_absolute() { own } else { top.join(own) };
    if std::fs::copy(&own, &index).is_err() {
        Git::at(top).index(&index).run(&["read-tree", "HEAD"])?;
    } else {
        // git reads a file again when it is as new as the index: one
        // changed within the second it was written in looks unchanged by
        // its time and size. A copy of the index with a time of its own would
        // put an end to that, and the change would be missed.
        let same_time = || -> std::io::Result<()> {
            let time = own.metadata()?.modified()?;
            std::fs::File::options().write(true).open(&index)?.set_modified(time)
        };
        same_time().map_err(|e| format!("The project's index could not be read: {e}"))?;
    }
    let left_out: Vec<String> = leave_out.iter().map(|l| format!(":(top,exclude,literal){l}")).collect();
    let mut add = vec!["add", "-A", "--", ":/"];
    add.extend(left_out.iter().map(String::as_str));
    let tree = Git::at(top).index(&index).run(&add).and_then(|_| Git::at(top).index(&index).line(&["write-tree"]));
    let _ = std::fs::remove_file(&index);
    tree
}

/// What differs between two trees: each path with its entry in the second.
fn differs(at: &Path, from: &str, to: &str) -> Result<Vec<(String, Option<Entry>, Option<Entry>)>, String> {
    let raw = Git::at(at).run(&["diff-tree", "-r", "-z", "--raw", "--no-renames", "--no-abbrev", from, to])?;
    let parts = names(&raw)?;
    let mut out = Vec::new();
    for pair in parts.chunks(2) {
        let [about, path] = pair else { continue };
        let about: Vec<&str> = about.trim_start_matches(':').split(' ').collect();
        let [was_mode, now_mode, was, now, _] = about.as_slice() else { continue };
        let entry = |mode: &str, blob: &str| (mode != "000000").then(|| (mode.to_string(), blob.to_string()));
        out.push((path.clone(), entry(was_mode, was), entry(now_mode, now)));
    }
    Ok(out)
}

// ── a copy ─────────────────────────────────────────────────────────────────

/// Why a folder cannot be worked on in a copy; `None` when it can.
pub(crate) fn why_not(folder: &Path) -> Option<&'static str> {
    if crate::mcp::which_sync("git").is_none() {
        return Some("git is not installed on this computer.");
    }
    let Ok(top) = top_of(folder) else { return Some("This project does not use git.") };
    if Git::at(&top).run(&["rev-parse", "--verify", "-q", "HEAD"]).is_err() {
        return Some("This project has no commit yet.");
    }
    if top.join(".gitmodules").exists() {
        return Some("This project has other git projects inside it.");
    }
    let half_done = ["MERGE_HEAD", "rebase-merge", "rebase-apply", "CHERRY_PICK_HEAD", "REVERT_HEAD"];
    if half_done.iter().any(|f| Git::at(&top).line(&["rev-parse", "--git-path", f]).is_ok_and(|p| top.join(p).exists())) {
        return Some("A merge or rebase is not finished in this project.");
    }
    None
}

fn top_of(folder: &Path) -> Result<PathBuf, String> {
    let top = Git::at(folder).line(&["rev-parse", "--show-toplevel"])?;
    if top.is_empty() {
        return Err("This project does not use git.".into());
    }
    Ok(PathBuf::from(top))
}

impl WorkCopy {
    /// The top folder of the copy.
    pub fn files(&self) -> PathBuf {
        self.place.join("files")
    }
    /// The folder to work in: the one that was opened, in the copy.
    pub fn folder(&self) -> PathBuf {
        self.files().join(&self.inside)
    }
    fn holds(&self) -> String {
        format!("refs/your-own-ai/copies/{}", self.id)
    }
    fn base(&self) -> Result<String, String> {
        Git::at(&self.project).line(&["rev-parse", "--verify", &format!("{}^{{tree}}", self.holds())])
    }
    fn set_base(&self, tree: &str) -> Result<(), String> {
        Git::at(&self.project).run(&["update-ref", &self.holds(), tree]).map(|_| ())
    }
    /// The base with some entries changed.
    fn base_with(&self, entries: &Entries) -> Result<String, String> {
        let base = self.base()?;
        let index = self.place.join(format!("index-{}", rand::random::<u64>()));
        let none = "0".repeat(base.len());
        let mut lines = Vec::new();
        for (path, entry) in entries {
            let (mode, blob) = entry.as_ref().map_or(("0", none.as_str()), |(m, b)| (m.as_str(), b.as_str()));
            lines.extend_from_slice(format!("{mode} {blob}\t{path}\0").as_bytes());
        }
        let made = Git::at(&self.project)
            .index(&index)
            .run(&["read-tree", &base])
            .and_then(|_| Git::at(&self.project).index(&index).input(lines).run(&["update-index", "-z", "--index-info"]))
            .and_then(|_| Git::at(&self.project).index(&index).line(&["write-tree"]));
        let _ = std::fs::remove_file(&index);
        made
    }
    pub fn save(&self) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(self.place.join("copy.json"), text).map_err(|e| e.to_string())
    }

    pub fn open(place: &Path) -> Option<WorkCopy> {
        let mut copy: WorkCopy = serde_json::from_slice(&std::fs::read(place.join("copy.json")).ok()?).ok()?;
        copy.place = place.to_path_buf();
        Some(copy)
    }

    /// A copy of the git project that `folder` is in, under `copies`.
    pub fn make(folder: &Path, copies: &Path, id: &str) -> Result<WorkCopy, String> {
        if let Some(why) = why_not(folder) {
            return Err(why.into());
        }
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("not an id for a copy".into());
        }
        let project = top_of(folder)?;
        let inside = Git::at(folder).line(&["rev-parse", "--show-prefix"])?;
        let place = copies.join(id);
        if place.exists() {
            return Err("There is a copy with this id already.".into());
        }
        std::fs::create_dir_all(&place).map_err(|e| format!("The copy could not be made: {e}"))?;
        let mut copy = WorkCopy { id: id.into(), project, inside: PathBuf::from(inside.trim_end_matches('/')), links: Vec::new(), conversation: None, place };
        match copy.fill() {
            Ok(()) => Ok(copy),
            Err(why) => {
                let _ = copy.discard();
                Err(why)
            }
        }
    }

    fn fill(&mut self) -> Result<(), String> {
        let head = Git::at(&self.project).line(&["rev-parse", "HEAD"])?;
        let tree = snapshot(&self.project, &self.place, &[])?;
        self.set_base(&tree)?;
        self.save()?;
        let files = self.files();
        let at = files.to_str().ok_or("This computer's app folder has a name git cannot take.")?;
        Git::at(&self.project).run(&["worktree", "add", "-q", "--detach", "--no-checkout", at, &head])?;
        Git::at(&files).run(&["read-tree", "--reset", "-u", &tree])?;
        // At the person's own commit, with the same work not yet committed.
        Git::at(&files).run(&["reset", "-q", "--mixed", &head])?;
        self.bring_ignored(&files)?;
        self.save()
    }

    fn bring_ignored(&mut self, files: &Path) -> Result<(), String> {
        let ignored = names(&Git::at(&self.project).run(&["ls-files", "-o", "-i", "--exclude-standard", "--directory", "-z"])?)?;
        let mut brought = 0;
        for path in ignored {
            let folder = path.ends_with('/');
            let path = path.trim_end_matches('/');
            let (from, to) = (self.project.join(path), files.join(path));
            let name = path.rsplit('/').next().unwrap_or(path);
            if to.symlink_metadata().is_ok() || (folder && !LINKED.contains(&name)) {
                continue;
            }
            if let Some(above) = to.parent() {
                let _ = std::fs::create_dir_all(above);
            }
            if folder || from.is_dir() {
                match link_folder(&from, &to) {
                    Ok(()) => self.links.push(path.to_string()),
                    Err(e) => log::warn!("[copy] a packages folder could not be linked: {e}"),
                }
            } else if brought < IGNORED_FILES_AT_MOST && from.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= IGNORED_FILE_AT_MOST) {
                brought += 1;
                let _ = std::fs::copy(&from, &to);
            }
        }
        Ok(())
    }

    /// Every difference from the base: path, entry in the base, entry now.
    fn work(&self) -> Result<Vec<(String, Option<Entry>, Option<Entry>)>, String> {
        let now = snapshot(&self.files(), &self.place, &self.links)?;
        differs(&self.project, &self.base()?, &now)
    }

    /// What the project itself holds now for what differs from the base.
    fn theirs(&self) -> Result<Entries, String> {
        let now = snapshot(&self.project, &self.place, &[])?;
        Ok(differs(&self.project, &self.base()?, &now)?.into_iter().map(|(path, _, now)| (path, now)).collect())
    }

    pub fn changes(&self) -> Result<Vec<Change>, String> {
        let theirs = self.theirs()?;
        let now = snapshot(&self.files(), &self.place, &self.links)?;
        let base = self.base()?;
        let counted = names(&Git::at(&self.project).run(&["diff-tree", "-r", "-z", "--numstat", "--no-renames", &base, &now])?)?;
        let lines: BTreeMap<&str, Option<(u32, u32)>> = counted
            .iter()
            .filter_map(|l| {
                let mut parts = l.splitn(3, '\t');
                let (added, removed, path) = (parts.next()?, parts.next()?, parts.next()?);
                Some((path, added.parse().ok().zip(removed.parse().ok())))
            })
            .collect();
        Ok(differs(&self.project, &base, &now)?
            .into_iter()
            .filter(|(path, _, now)| theirs.get(path) != Some(now))
            .map(|(path, was, now)| Change {
                kind: match (was.is_some(), now.is_some()) {
                    (false, _) => Kind::New,
                    (_, false) => Kind::Deleted,
                    _ => Kind::Changed,
                },
                lines: lines.get(path.as_str()).copied().flatten(),
                both: theirs.contains_key(&path),
                gone: theirs.get(&path) == Some(&None),
                path,
            })
            .collect())
    }

    /// Put the changes into the project: all of them, or nothing.
    pub fn bring_in(&self) -> Result<Brought, String> {
        self.mend()?;
        // Changes in different places of one text go together by themselves.
        for change in self.changes()?.iter().filter(|c| c.both) {
            if let Some(text) = self.merged(&change.path, false)? {
                self.settle(&change.path, Some(&text))?;
            }
        }
        let changes = self.changes()?;
        let both: Vec<String> = changes.iter().filter(|c| c.both).map(|c| c.path.clone()).collect();
        if !both.is_empty() {
            return Ok(Brought::Both { ready: changes.len() - both.len(), files: both });
        }
        let unfinished: Vec<String> = changes.iter().filter(|c| self.has_marks(&c.path)).map(|c| c.path.clone()).collect();
        if !unfinished.is_empty() {
            return Ok(Brought::Unfinished { files: unfinished });
        }
        let now: Entries = self.work()?.into_iter().map(|(path, _, now)| (path, now)).collect();
        let mut wanted: Vec<(&Change, Option<Entry>)> = changes.iter().filter_map(|c| Some((c, now.get(&c.path)?.clone()))).collect();
        // A file can have taken the place of a folder: what goes, goes first.
        wanted.sort_by_key(|(_, entry)| entry.is_some());

        if wanted.is_empty() {
            // What came in before this can still be undone.
            return Ok(Brought::Done { files: 0 });
        }
        // The new starting point, before anything is written.
        let next = self.base_with(&now)?;
        let kept = self.place.join("before");
        let _ = std::fs::remove_dir_all(&kept);
        std::fs::create_dir_all(&kept).map_err(|e| format!("The changes could not be brought in: {e}"))?;
        let mut before = Before { base: self.base()?, files: Vec::new() };
        let inside = self.project.canonicalize().map_err(|e| format!("The project's folder cannot be read: {e}"))?;
        for (n, (change, entry)) in wanted.iter().enumerate() {
            let to = self.project.join(&change.path);
            let was = to.symlink_metadata().is_ok().then(|| n.to_string());
            let step = || -> std::io::Result<()> {
                if let Some(was) = &was {
                    put(&to, &kept.join(was))?;
                }
                if entry.is_some() {
                    let above = to.parent().unwrap_or(&self.project);
                    std::fs::create_dir_all(above)?;
                    if !above.canonicalize()?.starts_with(&inside) {
                        return Err(std::io::Error::other("it leads outside the project"));
                    }
                    put(&self.files().join(&change.path), &to)
                } else {
                    take_away(&to, &self.project)
                }
            };
            let done = step();
            before.files.push(BeforeFile { path: change.path.clone(), kept: was, after: entry.clone() });
            if let Err(e) = done {
                before.files.reverse();
                self.put_all_back(before.files).map_err(|left| format!("{} could not be written ({e}). {left}", change.path))?;
                return Err(format!("{} could not be written ({e}), so nothing was brought in.", change.path));
            }
        }
        let noted = serde_json::to_vec(&before).map_err(|e| e.to_string()).and_then(|text| std::fs::write(kept.join("before.json"), text).map_err(|e| e.to_string()));
        if let Err(e) = noted.and_then(|()| self.set_base(&next)) {
            before.files.reverse();
            self.put_all_back(before.files).map_err(|left| format!("{e} {left}"))?;
            return Err(format!("The changes could not be brought in: {e}"));
        }
        let _ = std::fs::remove_file(self.place.join(TOGETHER));
        Ok(Brought::Done { files: wanted.len() })
    }

    /// These files as they were. What cannot be written now stays kept, and
    /// is the first thing done the next time.
    fn put_all_back(&self, files: Vec<BeforeFile>) -> Result<(), String> {
        let kept = self.place.join("before");
        let left: Vec<BeforeFile> = files.into_iter().filter(|f| self.put_back(f).is_err()).collect();
        if left.is_empty() {
            let _ = std::fs::remove_dir_all(&kept);
            return Ok(());
        }
        let names = left.iter().map(|f| f.path.as_str()).collect::<Vec<_>>().join(", ");
        let noted = serde_json::to_vec(&left).map_err(|e| e.to_string()).and_then(|t| std::fs::write(kept.join(OWED), t).map_err(|e| e.to_string()));
        let _ = std::fs::remove_file(kept.join("before.json"));
        if let Err(e) = noted {
            log::error!("[copy] what is still to be put back could not be noted: {e}");
        }
        Err(format!("Your own version of this could not be put back either: {names}. It is kept in {}, and goes back when you try again.", kept.display()))
    }

    /// Finish putting back what could not be written the last time.
    fn mend(&self) -> Result<(), String> {
        let Ok(owed) = std::fs::read(self.place.join("before").join(OWED)) else { return Ok(()) };
        self.put_all_back(serde_json::from_slice(&owed).map_err(|e| e.to_string())?)
    }

    fn put_back(&self, file: &BeforeFile) -> std::io::Result<()> {
        let to = self.project.join(&file.path);
        match &file.kept {
            Some(kept) => {
                let from = self.place.join("before").join(kept);
                // Not kept means it was never touched.
                if from.symlink_metadata().is_err() || same(&from, &to) { Ok(()) } else { to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| put(&from, &to)) }
            }
            None => take_away(&to, &self.project),
        }
    }

    /// Is there something that was brought in this lately and can be put
    /// back, or something that still has to be?
    pub fn can_undo(&self, lately: std::time::Duration) -> bool {
        let before = self.place.join("before");
        let fresh = |t: std::time::SystemTime| t.elapsed().unwrap_or_default() < lately;
        before.join(OWED).exists() || before.join("before.json").metadata().and_then(|m| m.modified()).is_ok_and(fresh)
    }

    /// How many files came in last, while that can be undone.
    pub fn came_in(&self) -> Option<usize> {
        let before: Before = serde_json::from_slice(&std::fs::read(self.place.join("before/before.json")).ok()?).ok()?;
        Some(before.files.len())
    }

    /// The files that came in last, each with its fingerprint in the project.
    pub fn prints_in_project(&self) -> Vec<(String, Option<String>)> {
        let before: Option<Before> = std::fs::read(self.place.join("before/before.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        before.into_iter().flat_map(|b| b.files).map(|f| (f.path.clone(), crate::project_look::print_now(&self.project, &f.path))).collect()
    }

    /// The project's files as they were before the changes came in.
    pub fn undo(&self) -> Result<Undone, String> {
        self.mend()?;
        let kept = self.place.join("before");
        let before: Before = std::fs::read(kept.join("before.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or("There is nothing to undo.")?;
        // The base holds what was brought in, so what differs from it in
        // the project was changed by the person since.
        let since = self.theirs()?;
        let (mut mine, left): (Vec<BeforeFile>, Vec<BeforeFile>) = before.files.into_iter().partition(|f| since.get(&f.path).is_none_or(|now| *now == f.after));
        // New files first: one may stand where a folder has to come back.
        mine.sort_by_key(|f| f.kept.is_some());
        let undone = Undone { files: mine.len(), left: left.into_iter().map(|f| f.path).collect() };
        self.set_base(&before.base)?;
        self.put_all_back(mine)?;
        Ok(undone)
    }

    /// The two versions of a text put together. `None`: not both of them
    /// are texts, or (without `marked`) they change the same place.
    fn merged(&self, path: &str, marked: bool) -> Result<Option<Vec<u8>>, String> {
        let (here, there) = (self.files().join(path), self.project.join(path));
        let text = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_file());
        if !text(&here) || !text(&there) {
            return Ok(None);
        }
        // New in both has no beginning to compare with.
        let was = self.place.join(format!("was-{}", rand::random::<u64>()));
        let base = Git::at(&self.files()).run(&["cat-file", "--filters", &format!("{}:{path}", self.holds())]).unwrap_or_default();
        std::fs::write(&was, base).map_err(|e| e.to_string())?;
        let out = Git::at(&self.project).output(&[
            "merge-file", "-p", "-L", THEIRS, "-L", BEFORE, "-L", OURS,
            &there.to_string_lossy(), &was.to_string_lossy(), &here.to_string_lossy(),
        ]);
        let _ = std::fs::remove_file(&was);
        let out = out?;
        Ok(match out.status.code() {
            Some(0) => Some(out.stdout),
            Some(1..=127) if marked => Some(out.stdout),
            _ => None,
        })
    }

    /// Does the copy's file still hold both versions, as `put_together`
    /// left them? Looked for by our own words, not by any `<<<<<<<`. The
    /// line between the two has no words: it counts in a file that was put
    /// together, when there are more of it than its two versions have.
    fn has_marks(&self, path: &str) -> bool {
        let ours = [format!("<<<<<<< {THEIRS}"), format!("||||||| {BEFORE}"), format!(">>>>>>> {OURS}")];
        let Ok(text) = std::fs::read(self.files().join(path)) else { return false };
        let worded = lines_of(&text).any(|line| ours.iter().any(|m| line.starts_with(m.as_bytes())));
        worded || self.together().get(path).is_some_and(|had| bare_lines(&text) > *had)
    }

    fn together(&self) -> BTreeMap<String, usize> {
        std::fs::read(self.place.join(TOGETHER)).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default()
    }

    /// The project's version of a file is taken note of: it is the new
    /// starting point, and the copy's file is what should come in. `text`:
    /// what the copy's file becomes, when it changes.
    fn settle(&self, path: &str, text: Option<&[u8]>) -> Result<(), String> {
        let theirs = self.theirs()?.remove(path).ok_or("This file was not changed in the project.")?;
        if let Some(text) = text {
            std::fs::write(self.files().join(path), text).map_err(|e| e.to_string())?;
        }
        self.set_base(&self.base_with(&BTreeMap::from([(path.to_string(), theirs)]))?)
    }

    /// "Put them together": texts changed in the same place get both
    /// versions, marked, in the copy, for the AI to make one of. Returns
    /// those, and the files that are not text, which the person chooses.
    pub fn put_together(&self) -> Result<(Vec<String>, Vec<String>), String> {
        let (mut marked, mut choose) = (Vec::new(), Vec::new());
        for change in self.changes()?.into_iter().filter(|c| c.both) {
            match self.merged(&change.path, true)? {
                Some(text) => {
                    // What is there beside the line of each place in two versions.
                    let first = format!("<<<<<<< {THEIRS}");
                    let places = lines_of(&text).filter(|l| *l == first.as_bytes()).count();
                    let mut together = self.together();
                    together.insert(change.path.clone(), bare_lines(&text).saturating_sub(places));
                    let noted = serde_json::to_vec(&together).map_err(|e| e.to_string())?;
                    std::fs::write(self.place.join(TOGETHER), noted).map_err(|e| e.to_string())?;
                    self.settle(&change.path, Some(&text))?;
                    marked.push(change.path);
                }
                None => choose.push(change.path),
            }
        }
        Ok((marked, choose))
    }

    /// For a file changed in both that cannot be put together: keep the
    /// project's version, or let the copy's come in.
    pub fn choose(&self, path: &str, the_projects: bool) -> Result<(), String> {
        if !self.changes()?.iter().any(|c| c.both && c.path == path) {
            return Err("This file was not changed in both places.".into());
        }
        if the_projects {
            let (from, to) = (self.project.join(path), self.files().join(path));
            let done = if from.symlink_metadata().is_ok() {
                to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| put(&from, &to))
            } else {
                take_away(&to, &self.files())
            };
            done.map_err(|e| format!("{path} could not be written: {e}"))?;
        }
        self.settle(path, None)
    }

    /// The copy and its starting point are gone; the project is not touched.
    pub fn discard(&self) -> Result<(), String> {
        let files = self.files();
        // The links first, by themselves, so nothing follows one of them
        // into the project's own folders.
        for link in &self.links {
            unlink_folder(&files.join(link));
        }
        if self.project.is_dir() {
            let _ = Git::at(&self.project).run(&["worktree", "remove", "--force", "--force", &files.to_string_lossy()]);
        }
        if self.place.exists() {
            // On Windows a program that just ended can hold the folder a moment longer.
            let mut tries = 0;
            while let Err(e) = std::fs::remove_dir_all(&self.place) {
                tries += 1;
                if tries == 10 || !self.place.exists() {
                    return Err(format!("The copy could not be removed: {e}"));
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
        if self.project.is_dir() {
            let _ = Git::at(&self.project).run(&["worktree", "prune"]);
            let _ = Git::at(&self.project).run(&["update-ref", "-d", &self.holds()]);
        }
        Ok(())
    }
}

fn lines_of(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(|b| *b == b'\n').map(|l| l.strip_suffix(b"\r").unwrap_or(l))
}

fn bare_lines(text: &[u8]) -> usize {
    lines_of(text).filter(|l| *l == b"=======").count()
}

/// One file, or one link, as it is.
fn put(from: &Path, to: &Path) -> std::io::Result<()> {
    let is_link = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
    if is_link(to) || is_link(from) {
        let _ = std::fs::remove_file(to);
    }
    #[cfg(unix)]
    if is_link(from) {
        return std::os::unix::fs::symlink(std::fs::read_link(from)?, to);
    }
    std::fs::copy(from, to).map(|_| ())
}

/// Is this the same file, or a link to the same place?
fn same(one: &Path, other: &Path) -> bool {
    match (one.symlink_metadata(), other.symlink_metadata()) {
        (Ok(a), Ok(b)) if a.file_type() == b.file_type() && a.file_type().is_symlink() => std::fs::read_link(one).ok() == std::fs::read_link(other).ok(),
        (Ok(a), Ok(b)) if a.is_file() && b.is_file() && a.len() == b.len() => std::fs::read(one).is_ok_and(|bytes| std::fs::read(other).is_ok_and(|others| bytes == others)),
        _ => false,
    }
}

/// A file goes, and the folders it leaves empty with it, as git does.
fn take_away(file: &Path, top: &Path) -> std::io::Result<()> {
    if file.symlink_metadata().is_ok() {
        std::fs::remove_file(file)?;
    }
    let mut above = file.parent();
    while let Some(dir) = above.filter(|d| *d != top && d.starts_with(top)) {
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        above = dir.parent();
    }
    Ok(())
}

#[cfg(unix)]
fn link_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}

/// A junction: a link to a folder that needs no special rights on Windows.
#[cfg(windows)]
fn link_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    let back = |p: &Path| p.to_string_lossy().replace('/', "\\");
    let mut command = std::process::Command::new("cmd");
    crate::mcp::quiet(&mut command);
    command.args(["/C", "mklink", "/J"]).arg(back(to)).arg(back(from)).stdout(Stdio::null()).stderr(Stdio::null());
    if command.status()?.success() { Ok(()) } else { Err(std::io::Error::other("mklink said no")) }
}

fn unlink_folder(link: &Path) {
    // A real folder in its place (packages installed in the copy) stays for
    // the ordinary removal.
    #[cfg(unix)]
    let _ = std::fs::remove_file(link);
    // Takes a junction away and never what it leads to; fails on a folder
    // that holds something.
    #[cfg(windows)]
    let _ = std::fs::remove_dir(link);
}

#[cfg(test)]
#[path = "project_copy_tests.rs"]
mod tests;
