//! What the open project session has been told of the project instructions,
//! and of its own changes that the person undid.
//!
//! The helper reads the instruction files once, as its session starts.
//! What a person changes after that (on the instructions page, from the
//! chat, in an editor, by a git pull) would reach only the next session.
//! So before each prompt the files are compared with what this session was
//! last told, and what differs goes in front of the prompt, once. When the
//! session condenses itself it goes back to the text it started with, so
//! what changed since is told again.
//!
//! An undo happens beside the session, which goes on believing its changes
//! are there: asked for one again it would answer that it is done. So the
//! next prompt says it, once.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;
use std::sync::Mutex;

use crate::project_instructions::GivenFile;

/// Above this the files are named to be read again, not repeated whole.
const NOTE_BUDGET: usize = 24_000;

/// Path, then what the file said.
type Texts = BTreeMap<String, GivenFile>;

struct Session {
    folder: String,
    project: String,
    /// What the helper read as the session started.
    start: Texts,
    /// What the session was last told.
    last: Texts,
    condensed: bool,
    /// Changes of its own were undone and it does not know it yet; the
    /// files that are as they were, where that is known.
    undone: Option<BTreeSet<String>>,
    /// Every single instruction in them, for telling a rule that is in a
    /// file already from one that is not.
    lines: HashSet<String>,
}

static OPEN: Mutex<Option<Session>> = Mutex::new(None);

fn open() -> std::sync::MutexGuard<'static, Option<Session>> {
    OPEN.lock().unwrap_or_else(|p| p.into_inner())
}

fn read(folder: &str) -> Texts {
    crate::project_instructions::given_files(Path::new(folder)).into_iter().map(|f| (f.path.clone(), f)).collect()
}

fn lines_in(files: &Texts) -> HashSet<String> {
    files.values().flat_map(|f| crate::project_instructions::read_groups(&f.text)).flat_map(|g| g.pieces).map(|p| crate::project_instructions::plain(&p.text)).collect()
}

/// The files of a copy of the project, named as the project's own: what the
/// person changes in the project after the copy was made is news to it.
fn read_copy(copy: &Path, project: &str) -> Texts {
    let named = |f: GivenFile| {
        let inside = Path::new(&f.path).strip_prefix(copy).ok().map(|rest| Path::new(project).join(rest).to_string_lossy().into_owned());
        GivenFile { path: inside.unwrap_or(f.path), ..f }
    };
    read(&copy.to_string_lossy()).into_values().map(named).map(|f| (f.path.clone(), f)).collect()
}

/// A session started in `folder`, or in a copy of it; none: one that is
/// not a project's.
pub(crate) fn session_began(folder: Option<&str>, copy: Option<&Path>) {
    let next = folder.map(|folder| {
        let start = copy.map_or_else(|| read(folder), |copy| read_copy(copy, folder));
        Session { folder: folder.to_string(), project: crate::project_identity::identity_without_writing(Path::new(folder)), lines: lines_in(&start), last: start.clone(), start, condensed: false, undone: None }
    });
    *open() = next;
}

/// The session shortened its own context.
pub(crate) fn session_condensed() {
    if let Some(s) = open().as_mut() {
        s.condensed = true;
    }
}

/// The person undid a turn. `files`: those that are as they were before it.
pub(crate) fn undone(files: impl IntoIterator<Item = String>) {
    if let Some(s) = open().as_mut() {
        s.undone.get_or_insert_default().extend(files);
    }
}

/// What to put in front of the next prompt, and the files as they are now
/// (handed back to `told` once the prompt is with the session).
pub(crate) struct News {
    pub note: Option<String>,
    /// In a few words, for the app's log.
    pub about: &'static str,
    now: Texts,
}

pub(crate) fn news() -> Option<News> {
    let folder = open().as_ref()?.folder.clone();
    let now = read(&folder);
    let mut guard = open();
    let s = guard.as_mut().filter(|s| s.folder == folder)?;
    s.lines = lines_in(&now);
    let back = s.undone.as_ref().map(undone_note);
    let changed = note_of(if s.condensed { &s.start } else { &s.last }, &now);
    let about = match (&back, &changed) {
        (Some(_), None) => "work was undone since the last message",
        (Some(_), Some(_)) => "work was undone, and the instructions changed since the session was told of them",
        _ => "the instructions changed since the session was told of them",
    };
    let note: String = [back, changed].into_iter().flatten().collect();
    Some(News { note: (!note.is_empty()).then_some(note), about, now })
}

pub(crate) fn told(news: News) {
    if let Some(s) = open().as_mut() {
        s.last = news.now;
        s.condensed = false;
        s.undone = None;
    }
}

/// The instruction files the open session was last told of: name and text.
pub(crate) fn given() -> Vec<(String, String)> {
    open().as_ref().map(|s| s.last.values().map(|f| (f.name.clone(), f.text.clone())).collect()).unwrap_or_default()
}

/// Is this rule one of the instructions the open session is given from a
/// file? Then it is not given a second time from memory.
pub(crate) fn in_a_file(project: &str, rule: &str) -> bool {
    open().as_ref().is_some_and(|s| s.project == project && s.lines.contains(&crate::project_instructions::plain(rule)))
}

/// More than this are not named one by one.
const UNDONE_NAMED: usize = 20;

fn undone_note(files: &BTreeSet<String>) -> String {
    let named: Vec<&str> = files.iter().take(UNDONE_NAMED).map(String::as_str).collect();
    let which = match files.len() {
        0 => String::new(),
        n if n > UNDONE_NAMED => format!(" These are as they were before, or gone if you had made them: {}, and {} more.", named.join(", "), n - UNDONE_NAMED),
        _ => format!(" These are as they were before, or gone if you had made them: {}.", named.join(", ")),
    };
    format!("<changes_undone>\nThe person undid changes you made earlier, so they are not in the files now.{which} Make them again only when you are asked to, and read a file before you rely on what you remember of it.\n</changes_undone>\n\n")
}

fn note_of(known: &Texts, now: &Texts) -> Option<String> {
    let changed: Vec<&GivenFile> = now.values().filter(|f| known.get(&f.path).is_none_or(|k| k.text != f.text)).collect();
    let gone: Vec<&GivenFile> = known.values().filter(|f| !now.contains_key(&f.path)).collect();
    if changed.is_empty() && gone.is_empty() {
        return None;
    }
    let whole = changed.iter().map(|f| f.text.len()).sum::<usize>() <= NOTE_BUDGET;
    let mut out = String::from("<project_instructions_changed>\nThe project instructions changed after this session began. Follow what they say now, in place of what you were given of these files before.\n");
    for f in changed {
        if f.text.trim().is_empty() {
            out.push_str(&format!("\n{} is empty now.\n", f.name));
        } else if whole {
            out.push_str(&format!("\n{} now says:\n\n{}\n", f.name, f.text.trim_end()));
        } else {
            out.push_str(&format!("\n{} changed. Read it again before you go on: {}\n", f.name, f.path));
        }
    }
    for f in gone {
        out.push_str(&format!("\n{} is not there any more: do not follow what it said.\n", f.name));
    }
    out.push_str("</project_instructions_changed>\n\n");
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(of: &[(&str, &str)]) -> Texts {
        of.iter().map(|(n, t)| (format!("/p/{n}"), GivenFile { path: format!("/p/{n}"), name: n.to_string(), text: t.to_string() })).collect()
    }

    #[test]
    fn nothing_changed_says_nothing() {
        let a = files(&[("AGENTS.md", "- one")]);
        assert!(note_of(&a, &a).is_none());
        assert!(note_of(&files(&[]), &files(&[])).is_none());
    }

    #[test]
    fn a_change_a_new_file_and_one_that_went_are_each_said_and_the_rest_is_not() {
        let was = files(&[("AGENTS.md", "- one"), ("CLAUDE.md", "- old"), ("docs/AGENTS.md", "- same")]);
        let now = files(&[("AGENTS.md", "- one\n- two\n"), ("docs/AGENTS.md", "- same"), ("sub/AGENTS.md", "- new")]);
        let note = note_of(&was, &now).unwrap();
        assert!(note.contains("AGENTS.md now says:\n\n- one\n- two\n"), "{note}");
        assert!(note.contains("sub/AGENTS.md now says:\n\n- new\n"));
        assert!(note.contains("CLAUDE.md is not there any more"));
        assert!(!note.contains("- same"), "a file that did not change is not repeated");
    }

    #[test]
    fn very_long_files_are_named_to_be_read_and_not_repeated() {
        let now = files(&[("AGENTS.md", &"- a long line of words\n".repeat(2_000))]);
        let note = note_of(&files(&[]), &now).unwrap();
        assert!(note.contains("Read it again before you go on: /p/AGENTS.md") && note.len() < 600, "{note}");
    }

    /// The same story in a copy: what counts is the project's own file, and
    /// a copy made before the last change is told of it at its first prompt.
    #[test]
    fn a_session_in_a_copy_is_told_what_the_project_says_now() {
        let d = std::env::temp_dir().join(format!("yoai-told-{}", rand::random::<u64>()));
        let (project, copy) = (d.join("project"), d.join("copy"));
        for (at, text) in [(&project, "- Use spaces.\n"), (&copy, "- Use tabs.\n")] {
            std::fs::create_dir_all(at).unwrap();
            std::fs::write(at.join("AGENTS.md"), text).unwrap();
        }
        let named = read_copy(&copy, &project.to_string_lossy());
        let note = note_of(&named, &read(&project.to_string_lossy())).unwrap();
        assert!(note.contains("AGENTS.md now says:\n\n- Use spaces.") && !note.contains("not there any more"), "{note}");
        std::fs::write(copy.join("AGENTS.md"), "- Use spaces.\n").unwrap();
        assert!(note_of(&read_copy(&copy, &project.to_string_lossy()), &read(&project.to_string_lossy())).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// One session through its whole life, on a real folder.
    #[test]
    fn a_session_is_told_once_and_again_after_it_condenses() {
        let d = std::env::temp_dir().join(format!("yoai-told-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&d).unwrap();
        let file = d.join("AGENTS.md");
        std::fs::write(&file, "- Use tabs.\n").unwrap();
        let folder = d.to_string_lossy().into_owned();
        session_began(Some(&folder), None);
        let project = crate::project_identity::identity_without_writing(&d);
        assert!(news().unwrap().note.is_none(), "the helper read this itself");
        assert!(in_a_file(&project, "use  tabs") && !in_a_file("another", "Use tabs."));

        std::fs::write(&file, "- Use spaces.\n").unwrap();
        let first = news().unwrap();
        assert!(first.note.as_ref().unwrap().contains("- Use spaces."));
        // The prompt did not get through: it is said with the next one.
        drop(first);
        let again = news().unwrap();
        assert!(again.note.is_some());
        told(again);
        assert!(news().unwrap().note.is_none(), "said once");
        assert!(in_a_file(&project, "Use spaces."));

        session_condensed();
        let after = news().unwrap();
        assert!(after.note.as_ref().unwrap().contains("- Use spaces."), "it went back to the text it started with");
        told(after);
        assert!(news().unwrap().note.is_none());

        // Put back as it was: after condensing there is nothing to say.
        std::fs::write(&file, "- Use tabs.\n").unwrap();
        told(news().unwrap());
        session_condensed();
        assert!(news().unwrap().note.is_none());

        // An undo is said once too, with the files that were put back.
        undone([]);
        undone(["a.txt".to_string()]);
        let back = news().unwrap();
        assert!(back.note.as_ref().is_some_and(|n| n.contains("undid changes you made") && n.contains(": a.txt.") && !n.contains("instructions")), "{:?}", back.note);
        drop(back);
        told(news().unwrap());
        assert!(news().unwrap().note.is_none());

        session_began(None, None);
        undone(["a.txt".to_string()]);
        assert!(news().is_none() && !in_a_file(&project, "Use tabs."));
        let _ = std::fs::remove_dir_all(&d);
    }
}
