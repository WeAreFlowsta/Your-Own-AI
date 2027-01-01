//! The copies of projects that conversations work in: which conversation
//! has one, and when one is made. What a copy is: `project_copy.rs`.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::project_copy::{why_not, Brought, Change, Undone, WorkCopy};

/// The project's choice to work on a copy (`projects` records).
const CHOICE: &str = "copy";

/// What the page needs to open a session in a copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyShown {
    pub id: String,
    /// The folder the AI works in.
    pub folder: String,
}

/// Where a conversation works.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub copy: Option<CopyShown>,
    /// The project asks for a copy and none could be made: why.
    pub why_not: Option<String>,
}

pub(crate) fn shown(copy: &WorkCopy) -> CopyShown {
    CopyShown { id: copy.id.clone(), folder: copy.folder().to_string_lossy().into_owned() }
}

fn copies_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(crate::profile::root(app)?.join("project-copies"))
}

/// An error for the app's log: what went wrong, without the file's name.
fn nameless(error: &str) -> String {
    let what = |mark: &str| error.find(mark).map(|i| error[i..].split([')', '\n']).next().unwrap_or_default().to_string());
    what("os error").or_else(|| error.starts_with("git ").then(|| error.split(':').next().unwrap_or_default().to_string())).unwrap_or_else(|| "see what the page says".into())
}

/// Every copy there is on this computer.
fn every(copies: &Path) -> Vec<WorkCopy> {
    let Ok(found) = std::fs::read_dir(copies) else { return Vec::new() };
    found.flatten().filter_map(|e| WorkCopy::open(&e.path())).collect()
}

/// Is this a copy of the project in `folder`, opened at that same place? The
/// two are written differently on Windows, and a link leads to one folder.
fn is_of(copy: &WorkCopy, folder: &Path) -> bool {
    let whole = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    whole(&copy.project.join(&copy.inside)) == whole(folder)
}

/// A copy by its id.
fn one(copies: &Path, id: &str) -> Option<WorkCopy> {
    let plain = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    plain.then(|| WorkCopy::open(&copies.join(id))).flatten()
}

/// The copy a session is to open in, and that its files are there.
pub(crate) fn to_open(app: &tauri::AppHandle, id: &str, folder: &str) -> Result<WorkCopy, String> {
    one(&copies_dir(app)?, id).filter(|c| c.folder().is_dir() && is_of(c, Path::new(folder))).ok_or_else(|| "The copy this conversation works in is not on this computer any more.".into())
}

/// Conversations whose copy is gone: each is one empty file, by its hash.
fn without(copies: &Path, conversation: &str) -> Option<PathBuf> {
    let plain = !conversation.is_empty() && conversation.len() <= 200 && conversation.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    plain.then(|| copies.join(".ended").join(conversation))
}

/// The copy goes. Its conversation works in a new one from its next
/// message on, never in the project itself because this one was empty.
fn end(copies: &Path, copy: &WorkCopy) -> Result<(), String> {
    copy.discard()?;
    if let Some(note) = copy.conversation.as_deref().and_then(|c| without(copies, c)) {
        std::fs::create_dir_all(copies.join(".ended")).and_then(|()| std::fs::write(note, "")).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// What is happening as the place is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Moment {
    /// The conversation is only opened: nothing is made.
    Opening,
    /// Its first message is being sent.
    First,
    /// A later message is being sent.
    Later,
}

/// A conversation's own copy. None yet, in a project that asks for copies:
/// one is made for its first message, and for a later one when the copy it
/// had is gone. `worked_in_one`: its records say it had one, which may have
/// been on another computer. Anything else works in the project itself.
fn place_in(copies: &Path, folder: &Path, conversation: Option<&str>, moment: Moment, wanted: bool, worked_in_one: bool) -> Result<Place, String> {
    let its: Vec<WorkCopy> = conversation.map(|c| every(copies).into_iter().filter(|w| w.conversation.as_deref() == Some(c) && is_of(w, folder)).collect()).unwrap_or_default();
    if let Some(copy) = its.iter().find(|w| w.folder().is_dir()) {
        return Ok(Place { copy: Some(shown(copy)), why_not: None });
    }
    let had = conversation.and_then(|c| without(copies, c)).filter(|note| note.exists());
    let make = match moment {
        Moment::Opening => false,
        Moment::First => true,
        Moment::Later => had.is_some() || worked_in_one || !its.is_empty(),
    };
    if !make || !wanted {
        return Ok(Place { copy: None, why_not: None });
    }
    if let Some(why) = why_not(folder) {
        return Ok(Place { copy: None, why_not: Some(why.into()) });
    }
    // One whose files somebody took away holds nothing any more.
    for gone in its.iter().filter(|w| !w.files().is_dir()) {
        gone.discard()?;
    }
    let mut copy = WorkCopy::make(folder, copies, &format!("{:016x}", rand::random::<u64>()))?;
    if let Some(conversation) = conversation {
        copy.conversation = Some(conversation.into());
        copy.save()?;
    }
    if let Some(note) = had {
        let _ = std::fs::remove_file(note);
    }
    Ok(Place { copy: Some(shown(&copy)), why_not: None })
}

/// Work on the copies, off the page's own thread.
async fn work<T: Send + 'static>(app: tauri::AppHandle, what: impl FnOnce(&tauri::AppHandle, &Path) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    // One at a time: a copy is never tidied away while it is read or made.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    tokio::task::spawn_blocking(move || {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        what(&app, &copies_dir(&app)?)
    })
    .await.map_err(|e| e.to_string())?
}

async fn with_one<T: Send + 'static>(app: tauri::AppHandle, id: String, what: impl FnOnce(&WorkCopy) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    work(app, move |_, copies| what(&one(copies, &id).ok_or(GONE)?)).await
}

const GONE: &str = "That copy is not on this computer any more.";

/// Where the conversation works.
#[tauri::command]
pub async fn project_copy_place(app: tauri::AppHandle, folder: String, conversation: Option<String>, moment: Moment, worked_in_one: bool) -> Result<Place, String> {
    work(app, move |app, copies| {
        let folder = Path::new(&folder);
        let wanted = moment != Moment::Opening && crate::project_setup::chosen(app, &crate::project_identity::identity_without_writing(folder), CHOICE).is_some_and(|v| v["on"] == true);
        let began = std::time::Instant::now();
        let place = place_in(copies, folder, conversation.as_deref(), moment, wanted, worked_in_one)?;
        if wanted {
            log::info!("[copy] this conversation works in {} ({} ms)", if place.copy.is_some() { "a copy" } else { "the project itself" }, began.elapsed().as_millis());
        }
        Ok(place)
    })
    .await
}

/// The conversation has its record now: the copy is this one's.
#[tauri::command]
pub async fn project_copy_belongs(app: tauri::AppHandle, id: String, conversation: String) -> Result<(), String> {
    work(app, move |_, copies| {
        let mut copy = one(copies, &id).ok_or(GONE)?;
        copy.conversation = Some(conversation);
        copy.save()
    })
    .await
}

/// What the card says about a copy.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyNow {
    changes: Vec<Change>,
    /// The copy's top folder, which every path here starts from.
    top: String,
    /// In the copy, and never brought in: git ignores these.
    stays_behind: Vec<String>,
    /// How many files came into the project last, while it can be undone.
    came_in: Option<usize>,
}

#[tauri::command]
pub async fn project_copy_now(app: tauri::AppHandle, id: String) -> Result<CopyNow, String> {
    with_one(app, id, |copy| Ok(CopyNow { changes: copy.changes()?, top: copy.files().to_string_lossy().into_owned(), stays_behind: copy.stays_behind()?, came_in: copy.came_in() })).await
}

/// What came of "Bring changes in".
#[derive(Debug, Serialize)]
pub struct BroughtIn {
    #[serde(flatten)]
    brought: Brought,
    /// Each file with its fingerprint in the project now, for the record.
    prints: Vec<(String, Option<String>)>,
}

/// "Bring changes in": all of them, or none and why.
#[tauri::command]
pub async fn project_copy_bring_in(app: tauri::AppHandle, id: String) -> Result<BroughtIn, String> {
    with_one(app, id, |copy| {
        let brought = copy.bring_in();
        match &brought {
            Ok(Brought::Done { files }) => log::info!("[copy] {files} files brought into the project"),
            Ok(Brought::Both { files, ready }) => log::info!("[copy] nothing brought in: {} files were changed in both, {ready} could come in", files.len()),
            Ok(Brought::Unfinished { files }) => log::info!("[copy] nothing brought in: {} files still hold both versions", files.len()),
            Err(e) => log::warn!("[copy] nothing brought in: {}", nameless(e)),
        }
        let brought = brought?;
        let prints = if matches!(brought, Brought::Done { files } if files > 0) { copy.prints_in_project() } else { Vec::new() };
        Ok(BroughtIn { brought, prints })
    })
    .await
}

#[tauri::command]
pub async fn project_copy_undo(app: tauri::AppHandle, id: String) -> Result<Undone, String> {
    with_one(app, id, |copy| copy.undo()).await
}

/// Files that hold both versions now, for the AI, and those the person
/// has to choose between.
#[derive(Debug, Serialize)]
pub struct Together {
    marked: Vec<String>,
    choose: Vec<String>,
}

#[tauri::command]
pub async fn project_copy_put_together(app: tauri::AppHandle, id: String) -> Result<Together, String> {
    with_one(app, id, |copy| copy.put_together().map(|(marked, choose)| Together { marked, choose })).await
}

#[tauri::command]
pub async fn project_copy_choose(app: tauri::AppHandle, id: String, path: String, the_projects: bool) -> Result<(), String> {
    with_one(app, id, move |copy| copy.choose(&path, the_projects)).await
}

/// The copy goes, with what was not brought in. The page asked first.
#[tauri::command]
pub async fn project_copy_discard(app: tauri::AppHandle, id: String) -> Result<(), String> {
    work(app, move |_, copies| end(copies, &one(copies, &id).ok_or(GONE)?)).await
}

/// A copy that is waiting for the person.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    id: String,
    conversation: Option<String>,
    /// The project's folder name.
    project: String,
    /// How many files. None: that could not be read.
    changes: Option<usize>,
    /// Its conversation, where this computer knows it: what to call it, and
    /// whose it is, to open it.
    title: Option<String>,
    ai_name: Option<String>,
    agent_key: Option<String>,
}

/// How many files are in a copy and nowhere else.
fn held(copy: &WorkCopy) -> Result<usize, String> {
    Ok(copy.changes()?.len() + copy.stays_behind()?.len())
}

fn waiting(copies: &Path, of: impl Fn(&WorkCopy) -> bool) -> Vec<Waiting> {
    let of_it = |w: WorkCopy| {
        // One that cannot be read is shown too: it is the person's work.
        let changes = held(&w).map_err(|e| log::warn!("[copy] what changed in a copy could not be read: {}", nameless(&e))).ok();
        (changes != Some(0)).then(|| Waiting { project: w.project.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), id: w.id, conversation: w.conversation, changes, title: None, ai_name: None, agent_key: None })
    };
    every(copies).into_iter().filter(|w| of(w)).filter_map(of_it).collect()
}

/// The copies of this project with something in them, for its page.
#[tauri::command]
pub async fn project_copies(app: tauri::AppHandle, folder: String) -> Result<Vec<Waiting>, String> {
    use tauri::Manager;
    // The first turn of a conversation is still being made in this one.
    let in_use = app.state::<crate::agent_bridge::AgentBridgeState>().copy_id().await;
    work(app, move |app, copies| {
        let mut all = waiting(copies, |w| is_of(w, Path::new(&folder)));
        all.retain(|w| w.conversation.is_some() || in_use.as_ref() != Some(&w.id));
        if !all.is_empty() {
            let known = crate::transcript_search::cached_conversations(app)?;
            for w in &mut all {
                if let Some(c) = known.iter().find(|c| Some(&c.hash) == w.conversation.as_ref()) {
                    (w.title, w.ai_name, w.agent_key) = (c.title.clone(), Some(c.ai_name.clone()), Some(c.agent_key.clone()));
                }
            }
        }
        Ok(all)
    })
    .await
}

/// The copies these conversations leave behind with something in them.
#[tauri::command]
pub async fn project_copies_of(app: tauri::AppHandle, conversations: Vec<String>) -> Result<Vec<Waiting>, String> {
    work(app, move |_, copies| Ok(waiting(copies, |w| w.conversation.as_ref().is_some_and(|c| conversations.contains(c))))).await
}

/// The conversation was deleted, after the person was told what goes with
/// it: its copies go too. A session that works in one ends first.
#[tauri::command]
pub async fn project_copy_conversation_deleted(app: tauri::AppHandle, conversation: String) -> Result<(), String> {
    use tauri::Manager;
    let of = conversation.clone();
    let its: Vec<String> = work(app.clone(), move |_, copies| Ok(every(copies).into_iter().filter(|w| w.conversation.as_deref() == Some(of.as_str())).map(|w| w.id).collect())).await?;
    let in_use = app.state::<crate::agent_bridge::AgentBridgeState>().copy_id().await;
    if in_use.is_some_and(|id| its.contains(&id)) {
        crate::agent_bridge::stop_build_agent(app.clone(), app.state()).await?;
    }
    work(app, move |_, copies| {
        if let Some(note) = without(copies, &conversation) {
            let _ = std::fs::remove_file(note);
        }
        its.iter().filter_map(|id| one(copies, id)).try_for_each(|w| w.discard())
    })
    .await
}

/// A copy this new may belong to a session that is just opening.
const SETTLED: std::time::Duration = std::time::Duration::from_secs(300);

/// What came in can be undone for this long after its conversation closed.
const UNDO_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// Copies with nothing in them go, all but the one in use and the newest.
/// A copy whose changes cannot be read stays, and for a day one whose
/// changes came in and can be put back.
fn tidy(copies: &Path, in_use: Option<&str>, settled: std::time::Duration) -> usize {
    let old = |w: &WorkCopy| std::fs::metadata(copies.join(&w.id).join("copy.json")).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() >= settled);
    let empty = |w: &WorkCopy| !w.can_undo(UNDO_FOR.min(settled * 1000)) && held(w) == Ok(0);
    every(copies).iter().filter(|w| Some(w.id.as_str()) != in_use && old(w) && empty(w)).filter(|w| end(copies, w).map_err(|e| log::warn!("[copy] an empty copy stays: {}", nameless(&e))).is_ok()).count()
}

/// After a session ended or moved on.
pub(crate) fn tidy_soon(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        use tauri::Manager;
        let in_use = app.state::<crate::agent_bridge::AgentBridgeState>().copy_id().await;
        let gone = work(app, move |_, copies| Ok(tidy(copies, in_use.as_deref(), SETTLED))).await.unwrap_or(0);
        if gone > 0 {
            log::info!("[copy] {gone} copies with nothing in them are gone");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(at: &Path, args: &[&str]) {
        let git = crate::mcp::which_sync("git").unwrap();
        let out = crate::mcp::quiet(std::process::Command::new(git).arg("-C").arg(at).args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args)).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn the_log_never_names_a_file() {
        assert_eq!(nameless("Invoice Smith.docx could not be written (Access is denied. (os error 5)), so nothing was brought in."), "os error 5");
        assert_eq!(nameless("git add: fatal: letters/Smith.docx: unable to index"), "git add");
        assert_eq!(nameless("Your own version of this could not be put back either: Smith.docx."), "see what the page says");
    }

    #[test]
    fn a_copy_is_only_for_its_own_project_and_waits_while_something_is_only_there() {
        let dir = tempfile::tempdir().unwrap();
        let copies = dir.path().join("copies");
        let make = |name: &str| {
            let at = dir.path().join(name);
            std::fs::create_dir_all(at.join("web")).unwrap();
            std::fs::write(at.join("web/a.txt"), "one\n").unwrap();
            git(&at, &["init", "-q"]);
            std::fs::write(at.join(".git/info/exclude"), "*.key\n").unwrap();
            git(&at, &["add", "-A"]);
            git(&at, &["commit", "-qm", "one"]);
            at
        };
        let (project, other) = (make("project"), make("other"));
        let opening = |folder: &Path| place_in(&copies, folder, Some("talk"), Moment::Opening, true, false).unwrap().copy;
        let its = place_in(&copies, &project, Some("talk"), Moment::First, true, false).unwrap().copy.unwrap();
        assert_eq!(opening(&project).as_ref(), Some(&its));
        assert_eq!(opening(&other), None, "the conversation was given another folder");
        assert_eq!(opening(&project.join("web")), None, "or a part of the same one");
        // The same folder by another name, as Windows and links have them.
        assert_eq!(opening(&other.join("../project")).as_ref(), Some(&its));

        // Nothing to bring in, but something git ignores: it is not tidied away.
        std::fs::write(Path::new(&its.folder).join("site.key"), "made\n").unwrap();
        assert_eq!(tidy(&copies, None, std::time::Duration::ZERO), 0);
        assert_eq!(waiting(&copies, |w| is_of(w, &project)).iter().map(|w| w.changes).collect::<Vec<_>>(), [Some(1)]);
        std::fs::remove_file(Path::new(&its.folder).join("site.key")).unwrap();
        assert_eq!(tidy(&copies, None, std::time::Duration::ZERO), 1);
    }

    #[test]
    fn a_new_conversation_gets_its_own_copy_and_finds_it_again() {
        let top = std::env::temp_dir().join(format!("yoai-copies-{}", rand::random::<u64>()));
        let (project, plain, copies) = (top.join("project"), top.join("plain"), top.join("copies"));
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(project.join("a.txt"), "one\n").unwrap();
        git(&project, &["init", "-q"]);
        git(&project, &["add", "-A"]);
        git(&project, &["commit", "-qm", "one"]);

        use Moment::{First, Later, Opening};
        let nowhere = Place { copy: None, why_not: None };
        // Not asked for, and a conversation that began in the project.
        assert_eq!(place_in(&copies, &project, None, First, false, false).unwrap(), nowhere);
        assert_eq!(place_in(&copies, &project, Some("old"), Later, true, false).unwrap(), nowhere);
        // Asked for where it cannot be: said, and nothing is made.
        let not = place_in(&copies, &plain, None, First, true, false).unwrap();
        assert!(not.copy.is_none() && not.why_not.is_some() && every(&copies).is_empty());

        let first = place_in(&copies, &project, None, First, true, false).unwrap().copy.unwrap();
        let second = place_in(&copies, &project, Some("other"), First, true, false).unwrap().copy.unwrap();
        assert_ne!(first, second);
        assert!(Path::new(&first.folder).join("a.txt").is_file());
        let mut copy = one(&copies, &first.id).unwrap();
        copy.conversation = Some("talk".into());
        copy.save().unwrap();
        // Also after the choice was turned off.
        assert_eq!(place_in(&copies, &project, Some("talk"), Opening, false, false).unwrap().copy.as_ref(), Some(&first));
        assert!(one(&copies, "../copies").is_none() && one(&copies, "").is_none());

        // The one with work in it waits for the person; the empty one goes,
        // unless it is in use.
        std::fs::write(Path::new(&first.folder).join("a.txt"), "two\n").unwrap();
        let now = std::time::Duration::ZERO;
        assert_eq!((tidy(&copies, Some(&second.id), now), tidy(&copies, None, SETTLED)), (0, 0));
        assert_eq!(tidy(&copies, None, now), 1);
        let left = waiting(&copies, |_| true);
        assert_eq!(left, [Waiting { id: first.id.clone(), conversation: Some("talk".into()), project: "project".into(), changes: Some(1), title: None, ai_name: None, agent_key: None }]);

        // Its conversation never ends up in the project itself: opening
        // makes nothing, the next message makes a new copy.
        assert_eq!(place_in(&copies, &project, Some("other"), Opening, true, false).unwrap(), nowhere);
        let again = place_in(&copies, &project, Some("other"), Later, true, false).unwrap().copy.unwrap();
        assert_eq!(place_in(&copies, &project, Some("other"), Later, true, false).unwrap().copy, Some(again));
        // Unless the person has turned the choice off since.
        end(&copies, &one(&copies, &first.id).unwrap()).unwrap();
        assert_eq!(place_in(&copies, &project, Some("talk"), Later, false, false).unwrap(), nowhere);

        // It worked in a copy on another computer: its own records say so.
        assert_eq!(place_in(&copies, &project, Some("elsewhere"), Later, true, false).unwrap(), nowhere);
        assert!(place_in(&copies, &project, Some("elsewhere"), Later, true, true).unwrap().copy.is_some());
        // Somebody took the copy's folder away by hand.
        let taken = place_in(&copies, &project, Some("taken"), First, true, false).unwrap().copy.unwrap();
        std::fs::remove_dir_all(&taken.folder).unwrap();
        assert_eq!(waiting(&copies, |w| w.id == taken.id)[0].changes, None, "not said to be one file");
        let new = place_in(&copies, &project, Some("taken"), Later, true, false).unwrap().copy.unwrap();
        assert!(new.id != taken.id && one(&copies, &taken.id).is_none());

        // What came in can be put back for a while, and then the copy goes.
        std::fs::write(Path::new(&new.folder).join("a.txt"), "three\n").unwrap();
        one(&copies, &new.id).unwrap().bring_in().unwrap();
        let of_it = || every(&copies).iter().filter(|w| w.id == new.id).count();
        tidy(&copies, None, std::time::Duration::from_millis(1));
        assert_eq!(of_it(), 1);
        tidy(&copies, None, now);
        assert_eq!(of_it(), 0);
        assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "three\n");

        for c in every(&copies) {
            c.discard().unwrap();
        }
        let _ = std::fs::remove_dir_all(&top);
    }
}
