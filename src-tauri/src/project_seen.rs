//! Did a project's instructions change since the person last saw them here?
//!
//! - **Since they last saw it on this computer**: a git pull, an editor, or
//!   an AI that worked in the folder. The text they last saw is kept in
//!   this computer's sealed file (`project_setup.rs`); what the app saves
//!   for them counts as seen. A first look compares with nothing.
//! - **On another device**: a project that is not in git has no way of its
//!   own to bring its instructions along, so their text is also kept in the
//!   person's private records, and a device whose file says something else
//!   offers it. Nothing is ever written here without the person. A git
//!   project is left to git.
//!
//! Which of two devices is newer is not guessed from clocks: a device puts
//! its text into the records only when it changed here after the last text
//! the two agreed on, or that the person turned down.

use crate::project_instructions::{fingerprint, read_groups, Instructions, Kind, OpenedFile, Scope, NEW_FILE};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

/// The choice the text is kept under.
pub(crate) const CHOICE: &str = "instructions";
/// A longer file stays on its own device.
const LONGEST_KEPT: usize = 200_000;
/// Above this the two are not compared piece by piece.
const MOST_COMPARED: usize = 1_500;

/// What this computer keeps about a folder's instructions.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub(crate) struct Seen {
    /// File, by its name in the project, then the text last seen.
    pub files: BTreeMap<String, String>,
    /// The text in the records this device has taken over, put there, or
    /// whose offer the person turned down.
    pub settled: String,
    /// This device's own text at that moment.
    pub sent: String,
}

/// A project's instructions as the records hold them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Shared {
    pub name: String,
    pub text: String,
    pub at: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Different {
    pub added: bool,
    pub code: bool,
    pub text: String,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum From {
    /// Changed on this computer since it was last seen.
    Here,
    /// Another of the person's devices has other instructions.
    Device,
}

/// What to show above the instructions.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct News {
    pub from: From,
    /// When it changed (ms), where that is known.
    pub at: Option<i64>,
    /// None when only the order or the spacing is different.
    pub different: Vec<Different>,
}

/// What is different from `was` to `now`, instruction by instruction, in
/// the order they stand.
pub(crate) fn difference(was: &str, now: &str) -> Vec<Different> {
    let list = |text: &str| -> Vec<(bool, String)> {
        read_groups(text)
            .into_iter()
            .flat_map(|g| {
                let head = (!g.heading.is_empty()).then_some((false, g.heading));
                head.into_iter().chain(g.pieces.into_iter().map(|p| (p.kind == Kind::Code, p.text)))
            })
            .collect()
    };
    let (a, b) = (list(was), list(now));
    let out = |added: bool, (code, text): &(bool, String)| Different { added, code: *code, text: text.clone() };
    if a.len().max(b.len()) > MOST_COMPARED {
        let (old, new): (std::collections::HashSet<_>, std::collections::HashSet<_>) = (a.iter().collect(), b.iter().collect());
        return b.iter().filter(|x| !old.contains(x)).map(|x| out(true, x)).chain(a.iter().filter(|x| !new.contains(x)).map(|x| out(false, x))).collect();
    }
    // The longest run they have in common, in order.
    let mut common = vec![vec![0u16; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i][j] = if a[i] == b[j] { common[i + 1][j + 1] + 1 } else { common[i + 1][j].max(common[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut all) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            (i, j) = (i + 1, j + 1);
        } else if i < a.len() && (j == b.len() || common[i + 1][j] >= common[i][j + 1]) {
            all.push(out(false, &a[i]));
            i += 1;
        } else {
            all.push(out(true, &b[j]));
            j += 1;
        }
    }
    // One that only moved is neither added nor removed.
    let moved: Vec<(bool, String)> = all.iter().filter(|x| x.added).filter(|x| all.iter().any(|y| !y.added && y.text == x.text && y.code == x.code)).map(|x| (x.code, x.text.clone())).collect();
    all.retain(|x| !moved.iter().any(|(code, text)| *code == x.code && *text == x.text));
    all
}

fn mark(text: &str) -> String {
    fingerprint(text.as_bytes())
}

/// What the records hold, when it is an offer for this file.
fn offered<'a>(seen: &Seen, name: &str, text: &str, shared: Option<&'a Shared>) -> Option<&'a Shared> {
    shared.filter(|s| s.name == name && s.text != text && mark(&s.text) != seen.settled)
}

/// What to say above a file that reads `text` now, and what to keep from
/// this look. `shared` is for the project's own file outside git, and
/// `at` is when the file was last written.
pub(crate) fn look(seen: &mut Seen, name: &str, text: &str, exists: bool, at: Option<i64>, shared: Option<&Shared>) -> Option<News> {
    if let Some(s) = shared.filter(|s| s.name == name && s.text == text) {
        seen.settled = mark(&s.text);
        seen.sent = mark(text);
    }
    if let Some(s) = offered(seen, name, text, shared) {
        return Some(News { from: From::Device, at: Some(s.at), different: difference(text, &s.text) });
    }
    match seen.files.get(name) {
        Some(was) if was != text => Some(News { from: From::Here, at, different: difference(was, text) }),
        Some(_) => None,
        None => {
            if exists {
                seen.files.insert(name.to_string(), text.to_string());
            }
            None
        }
    }
}

/// The text to put into the records, when this device has something newer.
pub(crate) fn to_share(seen: &Seen, name: &str, text: &str, shared: Option<&Shared>, now: i64) -> Option<Shared> {
    let newer = match shared {
        None => !text.trim().is_empty(),
        Some(s) => s.text != text && mark(&s.text) == seen.settled && mark(text) != seen.sent,
    };
    (newer && text.len() <= LONGEST_KEPT).then(|| Shared { name: name.to_string(), text: text.to_string(), at: now })
}

/// A rule the app added (or took out again) without the page being open:
/// seen, but what changed before it and was not looked at is still to show.
pub(crate) fn rule_changed(seen: &mut Seen, name: &str, before: &str, after: &str, words: Option<&str>) {
    let next = match seen.files.get(name) {
        Some(was) if was != before => words.and_then(|w| crate::project_instructions::with_rule(was, w).ok().flatten()).unwrap_or_else(|| was.clone()),
        _ => after.to_string(),
    };
    seen.files.insert(name.to_string(), next);
}

// ───────────── with the app around it ─────────────

fn written_at(path: &str) -> Option<i64> {
    let at = std::fs::metadata(path).ok()?.modified().ok()?;
    at.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as i64)
}

/// The records' text for this file: only the project's own one, only
/// outside git, and only where the folder carries an id other devices know.
fn shared_for(app: &tauri::AppHandle, folder: &str, open: &OpenedFile, main: bool) -> Option<(String, Option<Shared>)> {
    if !main || !open.editable || open.ignored {
        return None;
    }
    let id = crate::project_identity::identity_without_writing(Path::new(folder));
    if !id.starts_with("id:") || crate::project_instructions::in_git(Path::new(folder)) {
        return None;
    }
    let kept = crate::project_setup::chosen(app, &id, CHOICE).and_then(|v| serde_json::from_value(v).ok());
    Some((id, kept))
}

fn is_main(now: &Instructions) -> bool {
    let main = now.files.iter().find(|f| f.main);
    main.map_or(now.open.name == NEW_FILE, |f| f.path == now.open.path)
}

fn in_project(now: &Instructions) -> bool {
    now.files.iter().find(|f| f.path == now.open.path).map_or(true, |f| f.scope == Scope::Project)
}

/// The instructions with what changed since they were last seen.
pub(crate) fn with_news(app: &tauri::AppHandle, folder: &str, mut now: Instructions) -> Instructions {
    if !in_project(&now) {
        return now;
    }
    let shared = shared_for(app, folder, &now.open, is_main(&now)).and_then(|(_, s)| s);
    let (open, mut news) = (now.open.clone(), None);
    let done = crate::project_setup::change_seen(app, folder, |seen| {
        news = look(seen, &open.name, &open.text, !open.fingerprint.is_empty(), written_at(&open.path), shared.as_ref());
    });
    if let Err(e) = done {
        log::warn!("[instructions] what was last seen could not be kept: {e}");
    }
    now.news = news;
    now
}

/// The person saved this text, or looked at it and kept it.
pub(crate) fn mark_seen(app: &tauri::AppHandle, folder: &str, name: &str, text: &str) {
    if let Err(e) = crate::project_setup::change_seen(app, folder, |seen| {
        seen.files.insert(name.to_string(), text.to_string());
    }) {
        log::warn!("[instructions] what was last seen could not be kept: {e}");
    }
}

/// The app put a rule into the file from elsewhere (the chat, Memory).
pub(crate) fn saw_rule(app: &tauri::AppHandle, folder: &str, name: &str, before: &str, after: &str, words: Option<&str>) {
    if let Err(e) = crate::project_setup::change_seen(app, folder, |seen| rule_changed(seen, name, before, after, words)) {
        log::warn!("[instructions] what was last seen could not be kept: {e}");
    }
}

/// And took it out again: `text` is the file with it, `back` the file now.
pub(crate) fn saw_rule_undone(app: &tauri::AppHandle, folder: &str, name: &str, text: &str, back: Option<String>) {
    let done = crate::project_setup::change_seen(app, folder, |seen| {
        if seen.files.get(name).is_some_and(|was| was == text) {
            match back {
                Some(back) => seen.files.insert(name.to_string(), back),
                None => seen.files.remove(name),
            };
        }
    });
    if let Err(e) = done {
        log::warn!("[instructions] what was last seen could not be kept: {e}");
    }
}

/// Put this folder's instructions into the person's private records when
/// they are newer here. Quiet: it is tried again at the next turn.
pub(crate) async fn share(app: tauri::AppHandle, folder: String) {
    let (a, f) = (app.clone(), folder.clone());
    let found = tauri::async_runtime::spawn_blocking(move || {
        let now = crate::project_instructions::read_now(&f, None).ok()?;
        let (id, kept) = shared_for(&a, &f, &now.open, is_main(&now))?;
        let seen = crate::project_setup::seen(&a, &f).ok()?;
        let next = to_share(&seen, &now.open.name, &now.open.text, kept.as_ref(), crate::memory_rows::now_ms())?;
        Some((id, next))
    })
    .await;
    let Ok(Some((id, next))) = found else { return };
    let row = crate::project_setup::row_of(&id, CHOICE, Some(json!(next)), next.at);
    if let Err(e) = crate::memory_rows::save_and_cache(&app, row).await {
        log::info!("[instructions] not kept for the other devices yet: {e}");
        return;
    }
    let mark = mark(&next.text);
    let _ = crate::project_setup::change_seen(&app, &folder, |seen| {
        seen.settled = mark.clone();
        seen.sent = mark;
    });
    log::info!("[instructions] {}: kept for the other devices", crate::report_scrub::nth("project", &folder));
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    /// What the file says now stays.
    Keep,
    /// The other one goes into the file: what it said before, or what the
    /// other device has.
    Other,
}

/// The person's answer to what is shown above the instructions. `seen` is
/// the fingerprint of the file they were looking at. What they left behind
/// is handed back, for Undo.
#[tauri::command]
pub async fn answer_project_instructions(app: tauri::AppHandle, folder: String, path: String, seen: String, from: String, answer: Answer) -> Result<crate::project_instructions::Saved, String> {
    use crate::project_instructions::{read_now, write_whole, Saved};
    let (a, f) = (app.clone(), folder.clone());
    let out = tauri::async_runtime::spawn_blocking(move || {
        let now = read_now(&f, Some(&path))?;
        let open = now.open.clone();
        if open.fingerprint != seen {
            return Ok(Saved { saved: false, before: String::new(), now: with_news(&a, &f, now) });
        }
        let shared = shared_for(&a, &f, &open, is_main(&now)).and_then(|(_, s)| s);
        let kept = crate::project_setup::seen(&a, &f)?;
        let text = match (answer, from.as_str()) {
            (Answer::Keep, _) => open.text.clone(),
            (Answer::Other, "device") => shared.as_ref().map(|s| s.text.clone()).ok_or("What the other device has could not be read.")?,
            (Answer::Other, _) => kept.files.get(&open.name).cloned().ok_or("What it said before is not kept here.")?,
        };
        if text != open.text {
            write_whole(&open, &text)?;
        }
        crate::project_setup::change_seen(&a, &f, |s| {
            if from == "device" {
                // What changed here besides is still to show.
                if let Some(shared) = &shared {
                    s.settled = mark(&shared.text);
                    s.sent = mark(&text);
                }
                if answer == Answer::Other {
                    s.files.insert(open.name.clone(), text.clone());
                }
            } else {
                s.files.insert(open.name.clone(), text.clone());
            }
        })?;
        log::info!("[instructions] {}: {} ({from})", crate::report_scrub::nth("project", &f), if answer == Answer::Keep { "kept as they are" } else { "the other text is back" });
        Ok::<_, String>(Saved { saved: true, before: open.text, now: with_news(&a, &f, read_now(&f, Some(&path))?) })
    })
    .await
    .map_err(|e| e.to_string())??;
    share(app, folder).await;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(d: &[Different]) -> Vec<String> {
        d.iter().map(|x| format!("{}{}", if x.added { "+" } else { "-" }, x.text)).collect()
    }

    fn shared(text: &str) -> Shared {
        Shared { name: "AGENTS.md".into(), text: text.into(), at: 5 }
    }

    #[test]
    fn what_is_different_is_said_by_instruction_in_the_order_they_stand() {
        let was = "# Site\n\n- one\n- two\n- three\n\n## Style\n\n- plain words\n";
        let now = "# Site\n\n- one\n- two and a half\n- three\n\n## Style\n\n- plain words\n- no jargon\n";
        assert_eq!(lines(&difference(was, now)), ["-two", "+two and a half", "+no jargon"]);
        assert!(difference(was, was).is_empty());
        assert!(difference(was, &was.replace('\n', "\r\n")).is_empty(), "line endings are no difference to read");
        assert_eq!(lines(&difference("", "# Site\n- one\n")), ["+Site", "+one"]);
        assert_eq!(lines(&difference("- one\n", "")), ["-one"]);
    }

    #[test]
    fn one_that_only_moved_is_neither_added_nor_removed() {
        assert!(difference("- one\n- two\n- three\n", "- three\n- one\n- two\n").is_empty());
    }

    #[test]
    fn a_first_look_shows_nothing_and_what_changes_after_it_shows() {
        let mut seen = Seen::default();
        assert!(look(&mut seen, "AGENTS.md", "- one\n", true, None, None).is_none());
        assert!(look(&mut seen, "AGENTS.md", "- one\n", true, None, None).is_none());
        let news = look(&mut seen, "AGENTS.md", "- one\n- two\n", true, Some(9), None).unwrap();
        assert_eq!((news.from, news.at, lines(&news.different)), (From::Here, Some(9), vec!["+two".to_string()]));
        // Looking again does not count as having answered.
        assert!(look(&mut seen, "AGENTS.md", "- one\n- two\n", true, Some(9), None).is_some());
        assert!(look(&mut seen, "CLAUDE.md", "- other\n", true, None, None).is_none(), "another file is compared with itself");
    }

    #[test]
    fn a_folder_with_nothing_written_is_not_a_look() {
        let mut seen = Seen::default();
        assert!(look(&mut seen, "AGENTS.md", "", false, None, None).is_none());
        assert!(look(&mut seen, "AGENTS.md", "- one\n", true, None, None).is_none());
    }

    #[test]
    fn a_file_that_went_shows_what_it_said() {
        let mut seen = Seen { files: [("AGENTS.md".to_string(), "- one\n".to_string())].into(), ..Default::default() };
        assert_eq!(lines(&look(&mut seen, "AGENTS.md", "", false, None, None).unwrap().different), ["-one"]);
    }

    /// Two devices with the same plain folder, each with its own file.
    struct Device {
        seen: Seen,
        file: String,
    }

    impl Device {
        fn new(file: &str) -> Self {
            Device { seen: Seen::default(), file: file.into() }
        }
        fn look(&mut self, row: &Option<Shared>) -> Option<From> {
            look(&mut self.seen, "AGENTS.md", &self.file, !self.file.is_empty(), None, row.as_ref()).map(|n| n.from)
        }
        fn share(&mut self, row: &mut Option<Shared>) -> bool {
            let Some(next) = to_share(&self.seen, "AGENTS.md", &self.file, row.as_ref(), 1) else { return false };
            (self.seen.settled, self.seen.sent) = (mark(&next.text), mark(&next.text));
            *row = Some(next);
            true
        }
        fn save(&mut self, text: &str) {
            self.file = text.into();
            self.seen.files.insert("AGENTS.md".into(), text.into());
        }
        fn answer(&mut self, row: &Option<Shared>, take: bool) {
            let theirs = row.as_ref().unwrap();
            if take {
                self.save(&theirs.text);
            }
            (self.seen.settled, self.seen.sent) = (mark(&theirs.text), mark(&self.file));
        }
    }

    #[test]
    fn a_change_on_one_device_is_offered_on_the_other_and_settles() {
        let (mut a, mut b, mut row) = (Device::new("- one\n"), Device::new("- one\n"), None);
        assert!(a.look(&row).is_none() && a.share(&mut row) && !a.share(&mut row));
        assert!(b.look(&row).is_none() && !b.share(&mut row), "the same text on both: nothing to say or to send");
        a.save("- one\n- two\n");
        assert!(a.share(&mut row) && a.look(&row).is_none());
        // The other device never puts its older text over the newer one.
        assert!(!b.share(&mut row));
        assert_eq!(b.look(&row), Some(From::Device));
        b.answer(&row, true);
        assert_eq!(b.file, "- one\n- two\n");
        assert!(b.look(&row).is_none() && !b.share(&mut row) && a.look(&row).is_none());
    }

    #[test]
    fn an_offer_turned_down_stays_down_and_sends_nothing_back() {
        let (mut a, mut b, mut row) = (Device::new("- a\n"), Device::new("- b\n"), None);
        a.look(&row);
        a.share(&mut row);
        assert_eq!(b.look(&row), Some(From::Device), "never seen here, and it says something else");
        b.answer(&row, false);
        assert_eq!(b.file, "- b\n");
        assert!(b.look(&row).is_none() && !b.share(&mut row), "turning it down does not send this one to the other device");
        assert!(a.look(&row).is_none());
        // A change made here afterward is news for the other device.
        b.save("- b\n- c\n");
        assert!(b.share(&mut row));
        assert_eq!(a.look(&row), Some(From::Device));
    }

    #[test]
    fn both_changed_shows_the_other_device_first_and_then_what_changed_here() {
        let (mut a, mut b, mut row) = (Device::new("- one\n"), Device::new("- one\n"), None);
        a.look(&row);
        a.share(&mut row);
        b.look(&row);
        a.save("- one\n- from a\n");
        a.share(&mut row);
        b.file = "- one\n- by an editor\n".into();
        assert!(!b.share(&mut row), "an offer is waiting: nothing is sent over it");
        assert_eq!(b.look(&row), Some(From::Device));
        b.answer(&row, false);
        assert_eq!(b.look(&row), Some(From::Here));
    }

    #[test]
    fn a_device_with_the_folder_and_no_file_is_offered_the_text() {
        let (mut a, mut b, mut row) = (Device::new("- one\n"), Device::new(""), None);
        assert!(!b.share(&mut row), "nothing written is nothing to send");
        a.look(&row);
        a.share(&mut row);
        assert_eq!(b.look(&row), Some(From::Device));
        assert!(!b.share(&mut row));
    }

    #[test]
    fn another_files_text_is_never_offered_for_this_one() {
        let mut b = Device::new("- one\n");
        let row = Some(Shared { name: "CLAUDE.md".into(), ..shared("- two\n") });
        assert!(b.look(&row).is_none());
    }

    #[test]
    fn a_rule_from_the_chat_is_seen_and_what_was_not_looked_at_still_shows() {
        let mut seen = Seen::default();
        let with = |text: &str, rule: &str| crate::project_instructions::with_rule(text, rule).unwrap().unwrap();
        let first = with("- one\n", "rule");
        rule_changed(&mut seen, "AGENTS.md", "- one\n", &first, Some("rule"));
        assert_eq!(seen.files["AGENTS.md"], first);
        // An editor wrote "two" meanwhile, then a second rule came.
        let before = first.replace("- one\n", "- one\n- two\n");
        let after = with(&before, "second");
        rule_changed(&mut seen, "AGENTS.md", &before, &after, Some("second"));
        let news = look(&mut seen, "AGENTS.md", &after, true, None, None).unwrap();
        assert_eq!(lines(&news.different), ["+two"]);
    }
}
