//! What only the disk knows about a permission request: is the file there,
//! how many files a folder holds, and does a link lead out of the project.
//! The card's sentence is made of it (`src/utils/requestWords.ts`). It only
//! looks at names and kinds, and opens no file.
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::Manager;

/// A request names a handful; the rest stays as written.
const PATHS_AT_MOST: usize = 24;
/// Above this many the card says "more than".
const FILES_AT_MOST: u64 = 10_000;
/// The card is on the screen meanwhile.
const TIME_AT_MOST: Duration = Duration::from_millis(400);

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Found {
    there: bool,
    folder: bool,
    /// It is a link itself: deleting it leaves what it leads to.
    link: bool,
    files: u64,
    /// There are more than were counted.
    more: bool,
    /// A link on the way leads out of the folder the AI works in.
    outside: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct RequestLook {
    /// Where the AI works: the project's folder, or the copy of it.
    folder: Option<String>,
    home: Option<String>,
    copy: bool,
    found: BTreeMap<String, Found>,
}

/// The path as the command's program would take it. Nothing for a pattern,
/// and for a name on the network: to look there is to knock there, before
/// the person has allowed anything.
fn whole(path: &str, folder: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let network = path.starts_with("//") || path.starts_with("\\\\");
    if path.is_empty() || path.len() > 4096 || network || path.contains(['*', '?', '[', '\0']) {
        return None;
    }
    if path == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(rest) = path.strip_prefix("~/") {
        // `~//server` does not become a name of its own.
        return home.map(|h| h.join(rest.trim_start_matches('/')));
    }
    (!path.starts_with('~')).then(|| folder.join(path))
}

/// The first link on the way to it, from the folder on.
fn first_link(path: &Path, folder: &Path) -> Option<PathBuf> {
    let mut at = folder.to_path_buf();
    for part in path.strip_prefix(folder).ok()?.components() {
        match part {
            Component::Normal(p) => at.push(p),
            Component::ParentDir => {
                at.pop();
            }
            _ => continue,
        }
        if at.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
            return Some(at);
        }
    }
    None
}

fn leads_out(path: &Path, folder: &Path) -> bool {
    let Some(link) = first_link(path, folder) else { return false };
    // Following one on Windows may knock on another computer.
    if cfg!(windows) {
        return true;
    }
    match (std::fs::canonicalize(&link), std::fs::canonicalize(folder)) {
        (Ok(to), Ok(folder)) => !to.starts_with(&folder),
        // It leads nowhere yet: what is written there lands where it points.
        _ => true,
    }
}

fn count(folder: &Path, until: Instant) -> (u64, bool) {
    let mut files = 0;
    let mut rest = vec![folder.to_path_buf()];
    while let Some(dir) = rest.pop() {
        let Ok(list) = std::fs::read_dir(&dir) else { return (files, true) };
        for entry in list.flatten() {
            if files >= FILES_AT_MOST || Instant::now() > until {
                return (files, true);
            }
            match entry.file_type() {
                Ok(t) if t.is_dir() => rest.push(entry.path()),
                _ => files += 1,
            }
        }
    }
    (files, false)
}

fn find(path: &Path, folder: &Path, until: Instant) -> Found {
    let outside = leads_out(path, folder);
    let Ok(meta) = path.symlink_metadata() else { return Found { outside, ..Found::default() } };
    let kind = meta.file_type();
    let (files, more) = if kind.is_dir() { count(path, until) } else { (1, false) };
    Found { there: true, folder: kind.is_dir(), link: kind.is_symlink(), files, more, outside }
}

fn look(folder: &Path, home: Option<&Path>, paths: &[String]) -> BTreeMap<String, Found> {
    let until = Instant::now() + TIME_AT_MOST;
    paths.iter().take(PATHS_AT_MOST).filter_map(|p| Some((p.clone(), find(&whole(p, folder, home)?, folder, until)))).collect()
}

/// For the card that asks: the places a request names, as they are now.
#[tauri::command]
pub async fn request_look(app: tauri::AppHandle, paths: Vec<String>) -> Result<RequestLook, String> {
    let state = app.state::<crate::agent_bridge::AgentBridgeState>();
    let (copy, folder) = (state.copy_folder().await, state.open_folder().await);
    let home = app.path().home_dir().ok();
    let shown = |p: &Path| p.to_string_lossy().into_owned();
    let Some(work) = copy.clone().or(folder) else {
        return Ok(RequestLook { home: home.as_deref().map(shown), ..RequestLook::default() });
    };
    let (at, near) = (PathBuf::from(&work), home.clone());
    let found = tokio::task::spawn_blocking(move || look(&at, near.as_deref(), &paths)).await.map_err(|e| e.to_string())?;
    Ok(RequestLook { folder: Some(work), home: home.as_deref().map(shown), copy: copy.is_some(), found })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> PathBuf {
        let at = std::env::temp_dir().join(format!("request-look-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(at.join("site/photos/old/more")).unwrap();
        std::fs::create_dir_all(at.join("other")).unwrap();
        for f in ["site/a.txt", "site/photos/old/1.jpg", "site/photos/old/2.jpg", "site/photos/old/more/3.jpg", "other/b.txt"] {
            std::fs::write(at.join(f), "x").unwrap();
        }
        at
    }
    fn one(at: &Path, path: &str) -> Option<Found> {
        look(&at.join("site"), Some(at), &[path.to_string()]).remove(path)
    }

    #[test]
    fn it_says_what_is_there_and_how_much() {
        let at = place("count");
        assert_eq!(one(&at, "photos/old"), Some(Found { there: true, folder: true, files: 3, ..Found::default() }));
        assert_eq!(one(&at, "a.txt"), Some(Found { there: true, files: 1, ..Found::default() }));
        assert_eq!(one(&at, "new.txt"), Some(Found::default()));
        assert_eq!(one(&at, "~/other").unwrap().files, 1);
        std::fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_pattern_and_a_name_on_the_network_are_not_looked_at() {
        let at = place("network");
        for p in ["*.txt", "\\\\server\\share", "//server/share", "~someone/x", "", "a\0b"] {
            assert_eq!(one(&at, p), None, "{p:?}");
        }
        assert_eq!(whole("~//server/share", Path::new("/w"), Some(Path::new("/h"))), Some(PathBuf::from("/h/server/share")));
        std::fs::remove_dir_all(at).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_out_of_the_project_is_seen() {
        let at = place("link");
        let link = |to: &Path, name: &str| std::os::unix::fs::symlink(to, at.join("site").join(name)).unwrap();
        link(&at.join("other"), "away");
        link(&at.join("site/photos"), "near");
        link(&at.join("nowhere"), "gone");
        assert!(one(&at, "away/b.txt").unwrap().outside);
        assert!(one(&at, "away/new.txt").unwrap().outside);
        assert!(one(&at, "gone").unwrap().outside);
        assert!(!one(&at, "near/old/1.jpg").unwrap().outside);
        let away = one(&at, "away").unwrap();
        assert!(away.link && away.outside && !away.folder);
        // A link is one thing to delete, however much it leads to.
        assert_eq!(away.files, 1);
        std::fs::remove_dir_all(at).unwrap();
    }
}
