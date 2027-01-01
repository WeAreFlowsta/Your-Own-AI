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
/// What tools leave behind in a folder git ignores: nobody asked for it.
const LEFTOVERS: [&str; 22] = [
    "node_modules", ".venv", "venv", "vendor", "target", "dist", "build", "coverage", ".next", ".nuxt", ".svelte-kit", ".turbo", ".parcel-cache", ".cache", "__pycache__", ".pytest_cache",
    ".mypy_cache", ".ruff_cache", ".tox", ".gradle", ".DS_Store", "Thumbs.db",
];
const LEFTOVER_KINDS: [&str; 9] = [".pyc", ".pyo", ".log", ".tmp", ".swp", ".tsbuildinfo", ".o", ".class", ".pid"];
/// So many of the files that stay behind are named.
const NAMED_AT_MOST: usize = 50;
/// A text up to this size keeps the line endings of the file it replaces.
const ENDINGS_AT_MOST: u64 = 16 * 1024 * 1024;
/// A file on its way in, beside the one it becomes.
const PART: &str = ".yoai-part";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WorkCopy {
    pub id: String,
    /// The top folder of the person's own git project.
    pub project: PathBuf,
    /// The folder that was opened, from the top folder on.
    pub inside: PathBuf,
    /// What is a link into the project, from the top folder on.
    links: Vec<String>,
    /// What git ignores and came along, each with its fingerprint then.
    #[serde(default)]
    brought: BTreeMap<String, String>,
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
/// A file that should come in: its entry in the base, and in the copy.
type Wanted<'a> = (&'a str, &'a (Option<Entry>, Option<Entry>));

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
    /// The fingerprint of what came in; `None`: the file was deleted.
    /// Anything else in its place is the person's, and stays.
    print: Option<String>,
}

/// What is to be put back as it was. It is there from before the first file
/// is written until the last one is, so a crash in between is mended too.
const OWED: &str = "owed.json";
/// The same list, once all of it came in: what "Undo" goes by.
const CAME_IN: &str = "before.json";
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
        let mut command = crate::mcp::git_in(self.at).ok_or("git is not installed on this computer.")?;
        // The project's own hooks are for the person's commits, not for this.
        let no_hooks = if cfg!(windows) { "core.hooksPath=NUL" } else { "core.hooksPath=/dev/null" };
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
/// read and never written. `also`: files to look at whatever git is told to
/// do with them (ignore them, or take them for unchanged).
fn snapshot(top: &Path, scratch: &Path, leave_out: &[String], also: &[String]) -> Result<String, String> {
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
    let tree = Git::at(top)
        .index(&index)
        .run(&add)
        .and_then(|_| look_at(top, &index, also))
        .and_then(|_| Git::at(top).index(&index).line(&["write-tree"]));
    let _ = std::fs::remove_file(&index);
    tree
}

fn look_at(top: &Path, index: &Path, also: &[String]) -> Result<(), String> {
    // A folder in a file's place is in the tree by its files, and what is
    // behind a link is not in this project.
    let behind_a_link = |path: &str| Path::new(path).ancestors().skip(1).any(|a| !a.as_os_str().is_empty() && top.join(a).symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()));
    let here: Vec<&str> = also.iter().map(String::as_str).filter(|p| !top.join(p).symlink_metadata().is_ok_and(|m| m.is_dir()) && !behind_a_link(p)).collect();
    if here.is_empty() {
        return Ok(());
    }
    let list = |paths: &[&str]| paths.iter().flat_map(|p| p.bytes().chain([0])).collect::<Vec<u8>>();
    let marked = names(&Git::at(top).index(index).run(&["ls-files", "-z", "-v"])?)?;
    let marked: std::collections::HashSet<&str> = marked.iter().filter(|l| l.starts_with(|c: char| c == 'S' || c.is_ascii_lowercase())).filter_map(|l| l.get(2..)).collect();
    let marked: Vec<&str> = here.iter().copied().filter(|p| marked.contains(p)).collect();
    if !marked.is_empty() {
        for mark in ["--no-skip-worktree", "--no-assume-unchanged"] {
            Git::at(top).index(index).input(list(&marked)).run(&["update-index", mark, "-z", "--stdin"])?;
        }
    }
    Git::at(top).index(index).input(list(&here)).run(&["update-index", "--add", "--remove", "--replace", "-z", "--stdin"]).map(|_| ())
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
    if top.join(".gitmodules").exists() || holds_another(&top) {
        return Some("This project has other git projects inside it.");
    }
    if Git::at(&top).line(&["config", "--bool", "core.sparseCheckout"]).is_ok_and(|on| on == "true") {
        return Some("Only a part of this project is in its folder.");
    }
    let half_done = ["MERGE_HEAD", "rebase-merge", "rebase-apply", "CHERRY_PICK_HEAD", "REVERT_HEAD"];
    if half_done.iter().any(|f| Git::at(&top).line(&["rev-parse", "--git-path", f]).is_ok_and(|p| top.join(p).exists())) {
        return Some("A merge or rebase is not finished in this project.");
    }
    None
}

/// A git project inside this one that it does not say it has: git keeps
/// only a pointer to it, so a copy would have an empty folder there.
fn holds_another(top: &Path) -> bool {
    let pointer = || Git::at(top).run(&["ls-files", "-s", "-z"]).is_ok_and(|out| out.split(|b| *b == 0).any(|l| l.starts_with(b"160000 ")));
    let found = || names(&Git::at(top).run(&["ls-files", "-o", "--exclude-standard", "--directory", "-z"]).unwrap_or_default()).unwrap_or_default();
    pointer() || found().iter().any(|p| p.ends_with('/') && top.join(p).join(".git").exists())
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
        flowsta_hc_lines::files::write_atomic_private(&self.place.join("copy.json"), &text).map_err(|e| e.to_string())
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
        let mut copy = WorkCopy { id: id.into(), project, inside: PathBuf::from(inside.trim_end_matches('/')), links: Vec::new(), brought: BTreeMap::new(), conversation: None, place };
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
        let tree = snapshot(&self.project, &self.place, &[], &[])?;
        // One in a folder that is all new is only seen here.
        if Git::at(&self.project).run(&["ls-tree", "-r", "-z", &tree])?.split(|b| *b == 0).any(|l| l.starts_with(b"160000 ")) {
            return Err("This project has other git projects inside it.".into());
        }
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
                if std::fs::copy(&from, &to).is_ok() {
                    if let Some(print) = crate::project_look::print_now(files, path) {
                        self.brought.insert(path.to_string(), print);
                    }
                }
            }
        }
        Ok(())
    }

    /// The copy as it is now, as a tree. A file the copy's own `.gitignore`
    /// covers since is still one of its files, not a deleted one.
    fn mine(&self) -> Result<String, String> {
        let now = snapshot(&self.files(), &self.place, &self.links, &[])?;
        let hidden: Vec<String> = differs(&self.project, &self.base()?, &now)?
            .into_iter()
            .filter(|(path, _, now)| now.is_none() && self.files().join(path).symlink_metadata().is_ok_and(|m| !m.is_dir()))
            .map(|(path, _, _)| path)
            .collect();
        if hidden.is_empty() { Ok(now) } else { snapshot(&self.files(), &self.place, &self.links, &hidden) }
    }

    /// Every difference from the base: path, entry in the base, entry now.
    fn work(&self) -> Result<Vec<(String, Option<Entry>, Option<Entry>)>, String> {
        differs(&self.project, &self.base()?, &self.mine()?)
    }

    /// What the project itself holds now for what differs from the base.
    /// `also`: files that are looked at there even when git does not.
    fn theirs(&self, also: &[String]) -> Result<Entries, String> {
        let now = snapshot(&self.project, &self.place, &[], also)?;
        Ok(differs(&self.project, &self.base()?, &now)?.into_iter().map(|(path, _, now)| (path, now)).collect())
    }

    /// What is in the copy and never comes in, because git ignores it: new
    /// since, or changed. Packages and what tools leave behind are not named.
    pub fn stays_behind(&self) -> Result<Vec<String>, String> {
        let files = self.files();
        let ignored = names(&Git::at(&files).run(&["ls-files", "-o", "-i", "--exclude-standard", "--directory", "-z"])?)?;
        let known = names(&Git::at(&self.project).run(&["ls-tree", "-r", "-z", "--name-only", &self.base()?])?)?;
        let known: std::collections::HashSet<&str> = known.iter().map(String::as_str).collect();
        let leftover = |path: &str| path.split('/').any(|part| LEFTOVERS.contains(&part)) || LEFTOVER_KINDS.iter().any(|kind| path.ends_with(kind));
        Ok(ignored
            .into_iter()
            .filter(|path| {
                let bare = path.trim_end_matches('/');
                let same = || self.brought.get(bare).is_some_and(|print| crate::project_look::print_now(&files, bare).as_ref() == Some(print));
                !leftover(bare) && !self.links.iter().any(|l| l == bare) && !known.contains(bare) && !same()
            })
            .take(NAMED_AT_MOST)
            .collect())
    }

    pub fn changes(&self) -> Result<Vec<Change>, String> {
        let (base, now) = (self.base()?, self.mine()?);
        let differing = differs(&self.project, &base, &now)?;
        let theirs = self.theirs(&differing.iter().map(|(path, _, _)| path.clone()).collect::<Vec<_>>())?;
        let counted = names(&Git::at(&self.project).run(&["diff-tree", "-r", "-z", "--numstat", "--no-renames", &base, &now])?)?;
        let lines: BTreeMap<&str, Option<(u32, u32)>> = counted
            .iter()
            .filter_map(|l| {
                let mut parts = l.splitn(3, '\t');
                let (added, removed, path) = (parts.next()?, parts.next()?, parts.next()?);
                Some((path, added.parse().ok().zip(removed.parse().ok())))
            })
            .collect();
        Ok(differing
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
        let work: BTreeMap<String, (Option<Entry>, Option<Entry>)> = self.work()?.into_iter().map(|(path, was, now)| (path, (was, now))).collect();
        let mut wanted: Vec<Wanted> = changes.iter().filter_map(|c| Some((c.path.as_str(), work.get(&c.path)?))).collect();
        // A file can have taken the place of a folder: what goes, goes first.
        wanted.sort_by_key(|(_, (_, now))| now.is_some());

        if wanted.is_empty() {
            // What came in before this can still be undone.
            return Ok(Brought::Done { files: 0 });
        }
        // The new starting point, before anything is written.
        let next = self.base_with(&work.iter().map(|(path, (_, now))| (path.clone(), now.clone())).collect())?;
        let inside = self.project.canonicalize().map_err(|e| format!("The project's folder cannot be read: {e}"))?;
        let before = self.keep_first(&wanted)?;
        for (path, (was, now)) in &wanted {
            let (from, to) = (self.files().join(path), self.project.join(path));
            let step = || -> std::io::Result<()> {
                let Some((mode, _)) = now else { return take_away(&to, &self.project) };
                let above = to.parent().unwrap_or(&self.project);
                std::fs::create_dir_all(above)?;
                if !above.canonicalize()?.starts_with(&inside) {
                    return Err(std::io::Error::other("it leads outside the project"));
                }
                // Only a change of it in the copy changes who may run it.
                let runs = was.as_ref().is_none_or(|(had, _)| had != mode).then(|| mode == "100755");
                put_whole(&from, self.with_its_endings(path).as_deref(), &to, runs)
            };
            if let Err(e) = step() {
                self.put_all_back(before).map_err(|left| format!("{path} could not be written ({e}). {left}"))?;
                return Err(format!("{path} could not be written ({e}), so nothing was brought in."));
            }
        }
        // From here on it came in: one name for the list, in one step.
        let kept = self.place.join("before");
        if let Err(e) = self.set_base(&next).and_then(|()| std::fs::rename(kept.join(OWED), kept.join(CAME_IN)).map_err(|e| e.to_string())) {
            self.put_all_back(before).map_err(|left| format!("{e} {left}"))?;
            return Err(format!("The changes could not be brought in: {e}"));
        }
        let _ = std::fs::remove_file(self.place.join(TOGETHER));
        Ok(Brought::Done { files: wanted.len() })
    }

    /// The project's own version of every file that is about to change, and
    /// the list to put them back by, whole and on the disk before the first
    /// of them is touched.
    fn keep_first(&self, wanted: &[Wanted]) -> Result<Before, String> {
        let (kept, fresh) = (self.place.join("before"), self.place.join("before-new"));
        let not = |what: &str, e: &dyn std::fmt::Display| format!("{what} could not be kept safe first ({e}), so nothing was brought in.");
        let all = || -> Result<Before, String> {
            let _ = std::fs::remove_dir_all(&fresh);
            std::fs::create_dir_all(&fresh).map_err(|e| not("Your own version", &e))?;
            let mut before = Before { base: self.base()?, files: Vec::new() };
            for (n, (path, (_, after))) in wanted.iter().enumerate() {
                let at = self.project.join(path);
                let there = at.symlink_metadata().is_ok_and(|m| !m.is_dir());
                if there {
                    let safe = fresh.join(n.to_string());
                    put(&at, &safe).and_then(|()| on_the_disk(&safe)).map_err(|e| not(path, &e))?;
                }
                let print = match (after, self.with_its_endings(path)) {
                    (None, _) => None,
                    (_, Some(text)) => Some(crate::project_look::print_bytes(&text)),
                    _ => Some(crate::project_look::print_now(&self.files(), path).ok_or_else(|| not(path, &"it cannot be read in the copy"))?),
                };
                before.files.push(BeforeFile { path: path.to_string(), kept: there.then(|| n.to_string()), print });
            }
            let list = serde_json::to_vec(&before).map_err(|e| e.to_string())?;
            flowsta_hc_lines::files::write_atomic_private(&fresh.join(OWED), &list).map_err(|e| not("Your own version", &e))?;
            let _ = std::fs::remove_dir_all(&kept);
            std::fs::rename(&fresh, &kept).map_err(|e| not("Your own version", &e))?;
            Ok(before)
        };
        all().inspect_err(|_| _ = std::fs::remove_dir_all(&fresh))
    }

    /// The copy's text with the line endings of the project's own file, when
    /// git gave the copy others and the AI did not change them. `None`: as it is.
    fn with_its_endings(&self, path: &str) -> Option<Vec<u8>> {
        let text = |at: PathBuf| at.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= ENDINGS_AT_MOST).then(|| std::fs::read(at).ok()).flatten();
        let (here, there) = (text(self.files().join(path))?, text(self.project.join(path))?);
        let (ours, theirs) = (endings(&here)?, endings(&there)?);
        if ours == theirs {
            return None;
        }
        let given = Git::at(&self.files()).run(&["cat-file", "--filters", &format!("{}:{path}", self.holds())]).ok()?;
        (endings(&given)? == ours).then(|| with_endings(&here, theirs))
    }

    /// These files as they were. What cannot be written now stays kept, and
    /// is the first thing done the next time. Returns those left alone,
    /// because something newer is in their place.
    fn put_all_back(&self, mut before: Before) -> Result<Vec<String>, String> {
        self.set_base(&before.base)?;
        // New files first: one may stand where a folder has to come back.
        before.files.sort_by_key(|f| f.kept.is_some());
        let (mut alone, mut left) = (Vec::new(), Vec::new());
        for file in before.files {
            match self.put_back(&file) {
                Ok(true) => {}
                Ok(false) => alone.push(file.path),
                Err(_) => left.push(file),
            }
        }
        let kept = self.place.join("before");
        if left.is_empty() {
            let _ = std::fs::remove_dir_all(&kept);
            return Ok(alone);
        }
        let names = left.iter().map(|f| f.path.as_str()).collect::<Vec<_>>().join(", ");
        // Without the new list the one from before stands, which does no harm twice.
        if let Err(e) = self.note_owed(&Before { base: before.base, files: left }) {
            log::error!("[copy] what is still to be put back could not be noted: {e}");
        }
        Err(format!("Your own version of this could not be put back either: {names}. It is kept in {}, and goes back when you try again.", kept.display()))
    }

    fn note_owed(&self, before: &Before) -> Result<(), String> {
        let kept = self.place.join("before");
        let list = serde_json::to_vec(before).map_err(|e| e.to_string())?;
        flowsta_hc_lines::files::write_atomic_private(&kept.join(OWED), &list).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(kept.join(CAME_IN));
        Ok(())
    }

    /// Finish putting back what could not be written the last time, or what
    /// a crash left half done.
    fn mend(&self) -> Result<(), String> {
        let Ok(owed) = std::fs::read(self.place.join("before").join(OWED)) else { return Ok(()) };
        let alone = self.put_all_back(serde_json::from_slice(&owed).map_err(|e| e.to_string())?)?;
        log::info!("[copy] what was brought in by half is put back; {} files were changed since and stay", alone.len());
        Ok(())
    }

    /// False: something else is there now, which the person made. It stays.
    fn put_back(&self, file: &BeforeFile) -> std::io::Result<bool> {
        let to = self.project.join(&file.path);
        let _ = std::fs::remove_file(to.with_file_name(PART));
        let there = to.symlink_metadata().ok();
        let ours = || crate::project_look::print_now(&self.project, &file.path) == file.print;
        let Some(kept) = &file.kept else {
            return match there {
                None => Ok(true),
                Some(_) if ours() => take_away(&to, &self.project).map(|()| true),
                Some(_) => Ok(false),
            };
        };
        let from = self.place.join("before").join(kept);
        if !same(&from, &to) {
            // Changed since, or deleted.
            if !there.as_ref().is_some_and(|m| m.is_dir()) && !ours() {
                return Ok(false);
            }
            if let Some(above) = to.parent() {
                std::fs::create_dir_all(above)?;
            }
            put_whole(&from, None, &to, None)?;
        }
        // Who may read and run it, too: that can have come in.
        if let Some(had) = from.symlink_metadata().ok().filter(|m| m.is_file()) {
            std::fs::set_permissions(&to, had.permissions())?;
        }
        Ok(true)
    }

    /// Is there something that was brought in this lately and can be put
    /// back, or something that still has to be?
    pub fn can_undo(&self, lately: std::time::Duration) -> bool {
        let before = self.place.join("before");
        let fresh = |t: std::time::SystemTime| t.elapsed().unwrap_or_default() < lately;
        before.join(OWED).exists() || before.join(CAME_IN).metadata().and_then(|m| m.modified()).is_ok_and(fresh)
    }

    /// How many files came in last, while that can be undone.
    pub fn came_in(&self) -> Option<usize> {
        let before: Before = serde_json::from_slice(&std::fs::read(self.place.join("before").join(CAME_IN)).ok()?).ok()?;
        Some(before.files.len())
    }

    /// The files that came in last, each with its fingerprint in the project.
    pub fn prints_in_project(&self) -> Vec<(String, Option<String>)> {
        let before: Option<Before> = std::fs::read(self.place.join("before").join(CAME_IN)).ok().and_then(|b| serde_json::from_slice(&b).ok());
        before.into_iter().flat_map(|b| b.files).map(|f| (f.path.clone(), crate::project_look::print_now(&self.project, &f.path))).collect()
    }

    /// The project's files as they were before the changes came in.
    pub fn undo(&self) -> Result<Undone, String> {
        self.mend()?;
        let kept = self.place.join("before");
        let before: Before = std::fs::read(kept.join(CAME_IN))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or("There is nothing to undo.")?;
        let files = before.files.len();
        // From here on a crash is finished the next time.
        std::fs::rename(kept.join(CAME_IN), kept.join(OWED)).map_err(|e| format!("This could not be undone: {e}"))?;
        // What the person changed since stays as it is.
        let left = self.put_all_back(before)?;
        Ok(Undone { files: files - left.len(), left })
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
        // Line endings git gave the copy are no difference between the two.
        let ends = |at: &Path| std::fs::read(at).ok().and_then(|t| Some((endings(&t)?, t)));
        let alike = match (ends(&here), ends(&there)) {
            (Some((ours, _)), Some((theirs, text))) if ours != theirs => {
                let at = was.with_extension("alike");
                std::fs::write(&at, with_endings(&text, ours)).map_err(|e| e.to_string())?;
                Some(at)
            }
            _ => None,
        };
        let there = alike.as_ref().unwrap_or(&there);
        let out = Git::at(&self.project).output(&[
            "merge-file", "-p", "-L", THEIRS, "-L", BEFORE, "-L", OURS,
            &there.to_string_lossy(), &was.to_string_lossy(), &here.to_string_lossy(),
        ]);
        let _ = std::fs::remove_file(&was);
        if let Some(alike) = &alike {
            let _ = std::fs::remove_file(alike);
        }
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
        let theirs = self.theirs(&[path.to_string()])?.remove(path).ok_or("This file was not changed in the project.")?;
        let at = self.files().join(path);
        // The person made it a program, or no longer one: that is not for
        // the copy to take back.
        let was = Git::at(&self.project).line(&["ls-tree", &self.base()?, "--", path])?;
        let was = was.split(' ').next().unwrap_or_default();
        #[cfg(unix)]
        let same_as_was = at.symlink_metadata().is_ok_and(|m| m.is_file() && (std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o100 != 0) == (was == "100755"));
        #[cfg(not(unix))]
        let same_as_was = true;
        let runs = theirs.as_ref().filter(|(mode, _)| mode.starts_with("100") && *mode != was && same_as_was).map(|(mode, _)| mode == "100755");
        if text.is_some() || runs.is_some() {
            put_whole(&at, text, &at, runs).map_err(|e| format!("{path} could not be written: {e}"))?;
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
                    flowsta_hc_lines::files::write_atomic_private(&self.place.join(TOGETHER), &noted).map_err(|e| e.to_string())?;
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
                to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| put_whole(&from, None, &to, None))
            } else {
                take_away(&to, &self.files())
            };
            done.map_err(|e| format!("{path} could not be written: {e}"))?;
        }
        self.settle(path, None)
    }

    /// The copy and its starting point are gone; the project is not touched.
    pub fn discard(&self) -> Result<(), String> {
        // A file of the person's may still be kept here and nowhere else.
        if self.project.is_dir() {
            self.mend()?;
        }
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
            self.forget_record();
            let _ = Git::at(&self.project).run(&["update-ref", "-d", &self.holds()]);
        }
        Ok(())
    }
}

impl WorkCopy {
    /// git's own note of this copy, when git did not take it away itself.
    /// Never of another one: a folder on a drive that is not connected now
    /// is missing too.
    fn forget_record(&self) {
        let Ok(common) = Git::at(&self.project).line(&["rev-parse", "--git-common-dir"]) else { return };
        let Ok(all) = std::fs::read_dir(self.project.join(common).join("worktrees")) else { return };
        let here = self.files().join(".git").to_string_lossy().replace('\\', "/");
        for record in all.flatten().map(|e| e.path()) {
            if std::fs::read_to_string(record.join("gitdir")).is_ok_and(|at| at.trim().replace('\\', "/") == here) {
                let _ = std::fs::remove_dir_all(&record);
            }
        }
    }
}

/// How the lines of a text end: `true` for Windows' way. `None`: both ways,
/// one line, or no text.
fn endings(text: &[u8]) -> Option<bool> {
    if text.contains(&0) {
        return None;
    }
    let (mut windows, mut plain) = (0usize, 0usize);
    for (i, _) in text.iter().enumerate().filter(|(_, b)| **b == b'\n') {
        if i > 0 && text[i - 1] == b'\r' { windows += 1 } else { plain += 1 }
    }
    match (windows, plain) {
        (0, 0) => None,
        (_, 0) => Some(true),
        (0, _) => Some(false),
        _ => None,
    }
}

/// A text whose lines all end one way, with the other.
fn with_endings(text: &[u8], windows: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + text.len() / 20);
    for line in text.split_inclusive(|b| *b == b'\n') {
        match line.strip_suffix(b"\n") {
            Some(words) => {
                out.extend_from_slice(words.strip_suffix(b"\r").unwrap_or(words));
                out.extend_from_slice(if windows { b"\r\n" } else { b"\n" });
            }
            None => out.extend_from_slice(line),
        }
    }
    out
}

/// A file into the project, whole or not at all: written beside the one it
/// becomes, and then in its place. `text`: what it holds, when that is not
/// `from` as it is. The file that was there says who may read it; `runs`:
/// whether it is a program now, when that changed.
fn put_whole(from: &Path, text: Option<&[u8]>, to: &Path, runs: Option<bool>) -> std::io::Result<()> {
    let was = to.symlink_metadata().ok();
    if was.as_ref().is_some_and(|m| m.is_dir()) {
        return Err(std::io::Error::other("a folder is in its place"));
    }
    if was.as_ref().is_some_and(|m| m.is_file() && m.permissions().readonly()) {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "it is read-only"));
    }
    let part = to.with_file_name(PART);
    let _ = std::fs::remove_file(&part);
    let all = || -> std::io::Result<()> {
        match text {
            Some(text) => std::fs::write(&part, text)?,
            None => put(from, &part)?,
        }
        if part.symlink_metadata()?.is_file() {
            // On the disk before it takes the other one's place.
            on_the_disk(&part)?;
            if let Some(had) = was.as_ref().filter(|m| m.is_file()) {
                std::fs::set_permissions(&part, had.permissions())?;
            }
            #[cfg(unix)]
            if let Some(runs) = runs {
                use std::os::unix::fs::PermissionsExt as _;
                let mode = part.metadata()?.permissions().mode();
                // Whoever may read a program may run it.
                let mode = if runs { mode | ((mode & 0o444) >> 2) } else { mode & !0o111 };
                std::fs::set_permissions(&part, std::fs::Permissions::from_mode(mode))?;
            }
            #[cfg(not(unix))]
            let _ = runs;
        }
        std::fs::rename(&part, to)
    };
    all().inspect_err(|_| _ = std::fs::remove_file(&part))
}

/// Not only on its way there. A read-only file cannot be asked that.
fn on_the_disk(file: &Path) -> std::io::Result<()> {
    if !file.symlink_metadata()?.is_file() {
        return Ok(());
    }
    std::fs::File::options().write(true).open(file).map_or(Ok(()), |f| f.sync_all())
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
