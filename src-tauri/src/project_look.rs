//! What a project's files are at one moment, as fingerprints, and what
//! differs between two moments. The change record of a project turn is the
//! difference between a look before it and one after it.
//!
//! Our own look, not the edit tool's word (a command changes files too),
//! not git (a folder need not use it, and a snapshot writes into the
//! project), and a plain SHA-256 of each file's bytes, so anyone can check
//! one with `sha256sum`. The first look reads every file; later ones read
//! only files whose size or time changed.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Above this a file is known by its size and time alone.
const READ_AT_MOST: u64 = 50 * 1024 * 1024;
/// Above this many the look says it is not complete.
const FILES_AT_MOST: usize = 50_000;
/// A file changed this close to a look may change again within the same
/// tick of a coarse clock: it is read again next time.
const SAME_TICK: Duration = Duration::from_secs(2);
/// In a folder without git: packages, and what belongs to a program.
const NOT_LOOKED_AT: [&str; 7] = [".git", ".your-own-ai", "node_modules", ".venv", "venv", "__pycache__", ".DS_Store"];

/// The app's own file in a folder whose history has not begun.
const OWN_FILE: &str = ".your-own-ai/project.json";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    size: u64,
    time: Option<SystemTime>,
    /// SHA-256 of the bytes, as hex; `size:<n>` for one too large to read.
    print: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Look {
    /// Paths are from here on, with `/` on every system.
    pub top: PathBuf,
    files: BTreeMap<String, Seen>,
    /// False: there were more files than are looked at, or some could not be read.
    pub complete: bool,
    at: SystemTime,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Moved {
    pub path: String,
    /// `None`: it was not there.
    pub was: Option<String>,
    pub now: Option<String>,
}

/// The top folder of the project: of its git project, else itself.
fn top_of(folder: &Path) -> (PathBuf, bool) {
    match git(folder, &["rev-parse", "--show-toplevel"]) {
        Some(out) => (PathBuf::from(String::from_utf8_lossy(&out).trim_end_matches(['\n', '\r'])), true),
        None => (folder.to_path_buf(), false),
    }
}

fn git(at: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let git = crate::mcp::which_sync("git")?;
    let out = crate::mcp::quiet(std::process::Command::new(git).arg("-C").arg(at).args(["-c", "core.quotePath=false"]).args(args).env("LC_ALL", "C").env_remove("GIT_DIR").env_remove("GIT_INDEX_FILE"))
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

/// Every file of the project, by its path from the top on.
fn listed(top: &Path, uses_git: bool) -> Vec<String> {
    if uses_git {
        // What git tracks, and new files it does not ignore. One with a
        // conflict is listed more than once.
        let out = git(top, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).unwrap_or_default();
        let mut all: Vec<String> = out.split(|b| *b == 0).filter(|n| !n.is_empty()).filter_map(|n| String::from_utf8(n.to_vec()).ok()).filter(|n| n != OWN_FILE).collect();
        all.sort();
        all.dedup();
        return all;
    }
    let (mut all, mut open) = (Vec::new(), vec![String::new()]);
    while let Some(folder) = open.pop() {
        let Ok(found) = std::fs::read_dir(top.join(&folder)) else { continue };
        for entry in found.flatten() {
            let Some(name) = entry.file_name().to_str().map(String::from) else { continue };
            if NOT_LOOKED_AT.contains(&name.as_str()) {
                continue;
            }
            let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            // The type of the entry itself: a link to a folder is not entered.
            match entry.file_type() {
                Ok(t) if t.is_dir() => open.push(path),
                Ok(_) => all.push(path),
                Err(_) => {}
            }
        }
        if all.len() > FILES_AT_MOST {
            break;
        }
    }
    all.sort();
    all
}

/// The fingerprint of a file's bytes; of a link, of where it leads.
fn print_of(at: &Path, meta: &std::fs::Metadata) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    if meta.file_type().is_symlink() {
        return Ok(hex::encode(Sha256::digest(std::fs::read_link(at)?.to_string_lossy().as_bytes())));
    }
    if meta.len() > READ_AT_MOST {
        return Ok(format!("size:{}", meta.len()));
    }
    let (mut file, mut sum, mut part) = (std::fs::File::open(at)?, Sha256::new(), vec![0u8; 64 * 1024]);
    loop {
        match file.read(&mut part)? {
            0 => return Ok(hex::encode(sum.finalize())),
            n => sum.update(&part[..n]),
        }
    }
}

/// One file as it is now. `Ok(None)`: it is not there, or not a file.
fn see(top: &Path, path: &str, known: Option<(&Seen, SystemTime)>) -> std::io::Result<Option<Seen>> {
    let at = top.join(path);
    let meta = match at.symlink_metadata() {
        Ok(m) if m.is_file() || m.file_type().is_symlink() => m,
        Ok(_) => return Ok(None),
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => return Ok(None),
        Err(e) => return Err(e),
    };
    let (size, time) = (meta.len(), meta.modified().ok());
    if let Some((seen, when)) = known {
        let settled = time.is_some_and(|t| t + SAME_TICK < when);
        if settled && seen.size == size && seen.time == time {
            return Ok(Some(seen.clone()));
        }
    }
    Ok(Some(Seen { size, time, print: print_of(&at, &meta)? }))
}

/// Look at the project in `folder`. `known`: the look before, so only what
/// changed since is read.
pub(crate) fn look(folder: &Path, known: Option<&Look>) -> Look {
    let at = SystemTime::now();
    let (top, uses_git) = top_of(folder);
    let known = known.filter(|k| k.top == top);
    let mut paths = listed(&top, uses_git);
    let mut complete = paths.len() <= FILES_AT_MOST;
    paths.truncate(FILES_AT_MOST);
    let hands = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 6));
    let part = paths.len().div_ceil(hands).max(1);
    let mut files = BTreeMap::new();
    std::thread::scope(|s| {
        let all: Vec<_> = paths
            .chunks(part)
            .map(|some| {
                let top = &top;
                s.spawn(move || {
                    let (mut seen, mut whole) = (Vec::with_capacity(some.len()), true);
                    for path in some {
                        match see(top, path, known.and_then(|k| Some((k.files.get(path)?, k.at)))) {
                            Ok(Some(file)) => seen.push((path.clone(), file)),
                            Ok(None) => {}
                            Err(_) => whole = false,
                        }
                    }
                    (seen, whole)
                })
            })
            .collect();
        for one in all {
            match one.join() {
                Ok((seen, whole)) => {
                    files.extend(seen);
                    complete &= whole;
                }
                Err(_) => complete = false,
            }
        }
    });
    Look { top, files, complete, at }
}

/// What differs between two looks at the same project, by path.
pub(crate) fn moved(before: &Look, after: &Look) -> Vec<Moved> {
    let print = |look: &Look, path: &str| look.files.get(path).map(|s| s.print.clone());
    let mut paths: Vec<&String> = before.files.keys().chain(after.files.keys()).collect();
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .filter_map(|path| {
            let (was, now) = (print(before, path), print(after, path));
            (was != now).then(|| Moved { path: path.clone(), was, now })
        })
        .collect()
}

/// The folder a project's paths start from.
pub(crate) fn top(folder: &Path) -> PathBuf {
    top_of(folder).0
}

/// The fingerprint of a text, the same way as of a file that holds it.
pub(crate) fn print_text(text: &str) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(text.as_bytes()))
}

/// A file's fingerprint now, for "Changed since". `None`: not there.
pub(crate) fn print_now(top: &Path, path: &str) -> Option<String> {
    see(top, path, None).ok().flatten().map(|s| s.print)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let at = std::env::temp_dir().join(format!("yoai-look-{}", rand::random::<u64>()));
            std::fs::create_dir_all(&at).unwrap();
            Folder(at.canonicalize().unwrap())
        }
        fn write(&self, path: &str, text: &str) {
            let at = self.0.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn names(moved: &[Moved]) -> Vec<(&str, bool, bool)> {
        moved.iter().map(|m| (m.path.as_str(), m.was.is_some(), m.now.is_some())).collect()
    }

    #[test]
    fn a_folder_without_git_says_what_is_new_changed_and_gone() {
        let f = Folder::new();
        f.write("letter.txt", "one");
        f.write("old/list.txt", "a");
        f.write("same.txt", "same");
        f.write("node_modules/x/index.js", "1");
        let before = look(&f.0, None);
        assert!(before.complete && before.files.len() == 3, "{:?}", before.files.keys());
        // The same size, written at once: a coarse clock would not show it.
        f.write("letter.txt", "two");
        f.write("photos/new.txt", "b");
        f.write("node_modules/x/index.js", "2");
        std::fs::remove_dir_all(f.0.join("old")).unwrap();
        let after = look(&f.0, Some(&before));
        let all = moved(&before, &after);
        assert_eq!(names(&all), [("letter.txt", true, true), ("old/list.txt", true, false), ("photos/new.txt", false, true)]);
        // Anyone can check it: this is what `sha256sum` prints for "two".
        assert_eq!(all[0].now.as_deref(), Some("3fc4ccfe745870e2c0d99f71f30ff0656c8dedd41cc1d7d3d376b0dbe685e2f3"));
        assert_eq!(print_now(&f.0, "letter.txt"), all[0].now);
        assert_eq!(print_now(&f.0, "old/list.txt"), None);
        assert!(moved(&after, &look(&f.0, Some(&after))).is_empty());
    }

    #[test]
    fn a_git_project_leaves_out_what_git_ignores_and_looks_from_its_top() {
        let f = Folder::new();
        git(&f.0, &["init", "-q"]).unwrap();
        f.write(".gitignore", "build/\n.env\n");
        f.write("app/main.rs", "fn main() {}");
        f.write("build/out.bin", "x");
        f.write(".env", "KEY=1");
        // Opened in a folder inside it: a change beside that folder counts.
        let before = look(&f.0.join("app"), None);
        assert_eq!(before.top, f.0);
        f.write("build/out.bin", "y");
        f.write(".env", "KEY=2");
        f.write("docs/a b ü.md", "hello");
        assert_eq!(names(&moved(&before, &look(&f.0.join("app"), Some(&before)))), [("docs/a b ü.md", false, true)]);
    }

    #[test]
    fn only_what_changed_is_read_again() {
        let f = Folder::new();
        f.write("a.txt", "one");
        let mut before = look(&f.0, None);
        // As if looked at long after it was written, with a fingerprint
        // that only a file left alone can keep.
        before.at = SystemTime::now() + Duration::from_secs(60);
        before.files.get_mut("a.txt").unwrap().print = "kept".into();
        assert_eq!(look(&f.0, Some(&before)).files["a.txt"].print, "kept");
        before.at = SystemTime::UNIX_EPOCH;
        assert_ne!(look(&f.0, Some(&before)).files["a.txt"].print, "kept");
    }

    /// How long a look takes: YOAI_LOOK_AT=<folder> cargo test -- --ignored look_time
    #[test]
    #[ignore]
    fn look_time() {
        let folder = PathBuf::from(std::env::var("YOAI_LOOK_AT").expect("YOAI_LOOK_AT"));
        let began = std::time::Instant::now();
        let first = look(&folder, None);
        let one = began.elapsed();
        let second = look(&folder, Some(&first));
        println!("{} files, complete {}: first {} ms, again {} ms, {} differ", first.files.len(), first.complete, one.as_millis(), (began.elapsed() - one).as_millis(), moved(&first, &second).len());
    }
}
