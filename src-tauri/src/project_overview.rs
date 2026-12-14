//! A project at a glance, for its menu in the header: its most recent
//! conversations and what was kept for it. Both are read from what this
//! computer already holds (the conversation text cache and the memory
//! cache), so the menu never waits on the network.

use serde::Serialize;
use std::path::Path;

/// How many of each the menu shows.
const SHOWN_CONVERSATIONS: usize = 4;
const SHOWN_KEPT: usize = 3;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OverviewConversation {
    pub hash: String,
    pub agent_key: String,
    pub ai_name: String,
    pub title: Option<String>,
    /// When it was last added to (ms), else when it started.
    pub last_at: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OverviewKept {
    pub id: String,
    pub text: String,
    pub as_of: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProjectOverview {
    /// The project's identity: the same on every device.
    pub id: String,
    /// The most recent, newest first.
    pub conversations: Vec<OverviewConversation>,
    pub conversation_count: usize,
    /// The most recently kept, newest first.
    pub kept: Vec<OverviewKept>,
    pub kept_count: usize,
}

/// A conversation as the overview reads it.
pub(crate) struct Conv {
    pub hash: String,
    pub agent_key: String,
    pub ai_name: String,
    pub title: Option<String>,
    pub project: Option<String>,
    pub started_at: i64,
    pub touched: i64,
}

/// A kept item as the overview reads it: `project` is the project it is
/// kept for, `live` that it is still given to an AI (not forgotten,
/// replaced or set aside).
pub(crate) struct Kept {
    pub id: String,
    pub text: String,
    pub as_of: i64,
    pub project: Option<String>,
    pub live: bool,
}

/// Milliseconds, whatever unit the time was stored in (the records keep
/// microseconds, the caches milliseconds).
fn ms(t: i64) -> i64 {
    if t > 1_000_000_000_000_000 { t / 1000 } else { t }
}

/// One line of a kept item for a menu row: its first line, cut at a word.
fn one_line(text: &str) -> String {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let first = first.trim_start_matches(['#', '-', '*', ' ']);
    if first.chars().count() <= 90 {
        return first.to_string();
    }
    let cut: String = first.chars().take(90).collect();
    let cut = cut.rsplit_once(' ').map(|(a, _)| a.to_string()).unwrap_or(cut);
    format!("{}…", cut.trim_end_matches([',', ';', ':', '.']))
}

pub(crate) fn overview_of(id: &str, convs: Vec<Conv>, kept: Vec<Kept>) -> ProjectOverview {
    let mut mine: Vec<OverviewConversation> = convs
        .into_iter()
        .filter(|c| c.project.as_deref() == Some(id))
        .map(|c| OverviewConversation { last_at: ms(c.touched).max(ms(c.started_at)), hash: c.hash, agent_key: c.agent_key, ai_name: c.ai_name, title: c.title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) })
        .collect();
    mine.sort_by(|a, b| b.last_at.cmp(&a.last_at));
    let conversation_count = mine.len();
    mine.truncate(SHOWN_CONVERSATIONS);

    let mut held: Vec<OverviewKept> = kept
        .into_iter()
        .filter(|k| k.live && k.project.as_deref() == Some(id))
        .map(|k| OverviewKept { id: k.id, text: one_line(&k.text), as_of: ms(k.as_of) })
        .filter(|k| !k.text.is_empty())
        .collect();
    held.sort_by(|a, b| b.as_of.cmp(&a.as_of));
    let kept_count = held.len();
    held.truncate(SHOWN_KEPT);

    ProjectOverview { id: id.to_string(), conversations: mine, conversation_count, kept: held, kept_count }
}

/// The project a folder is, at a glance. An overview with nothing in it is
/// an answer too (a new project, or memory not unlocked yet): the menu
/// then shows the project and its actions alone.
#[tauri::command]
pub async fn project_overview(app: tauri::AppHandle, folder: String) -> Result<ProjectOverview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let id = crate::project_identity::project_identity(Path::new(&folder));
        let convs: Vec<Conv> = crate::transcript_search::cached_conversations(&app)
            .unwrap_or_default()
            .into_iter()
            .map(|c| Conv { hash: c.hash, agent_key: c.agent_key, ai_name: c.ai_name, title: c.title, project: c.project, started_at: c.started_at, touched: c.touched })
            .collect();
        let seen = convs.len();
        let kept = crate::memory_items::kept_for_overview(&app);
        let out = overview_of(&id, convs, kept);
        log::info!(
            "[project-overview] {} conversation(s) of {} held, {} kept item(s), read in {} ms",
            out.conversation_count,
            seen,
            out.kept_count,
            started.elapsed().as_millis()
        );
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Open the project's folder in the system's file manager (Files, Finder,
/// Explorer). Only a folder is opened: never a file, which the system
/// would run or open in another program.
#[tauri::command]
pub fn open_project_folder(app: tauri::AppHandle, folder: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !Path::new(&folder).is_dir() {
        return Err("That folder is not on this computer any more.".into());
    }
    app.opener().open_path(folder, None::<&str>).map_err(|e| format!("The folder could not be opened: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(hash: &str, project: Option<&str>, started_at: i64, touched: i64) -> Conv {
        Conv { hash: hash.into(), agent_key: "k".into(), ai_name: "Ada".into(), title: Some(format!("Title {hash}")), project: project.map(String::from), started_at, touched }
    }
    fn kept(id: &str, project: Option<&str>, as_of: i64, live: bool, text: &str) -> Kept {
        Kept { id: id.into(), text: text.into(), as_of, project: project.map(String::from), live }
    }

    #[test]
    fn only_this_projects_conversations_newest_first_and_no_more_than_the_menu_shows() {
        let convs = vec![
            conv("a", Some("git:1"), 1_000, 5_000),
            conv("b", Some("git:2"), 2_000, 9_000),
            conv("c", None, 3_000, 9_500),
            conv("d", Some("git:1"), 4_000, 4_000),
            conv("e", Some("git:1"), 100, 8_000),
            conv("f", Some("git:1"), 200, 7_000),
            conv("g", Some("git:1"), 300, 6_000),
        ];
        let o = overview_of("git:1", convs, vec![]);
        assert_eq!(o.conversation_count, 5);
        assert_eq!(o.conversations.iter().map(|c| c.hash.as_str()).collect::<Vec<_>>(), ["e", "f", "g", "a"]);
        assert_eq!(o.kept_count, 0);
    }

    #[test]
    fn a_conversation_is_placed_by_when_it_was_last_added_to_in_either_unit() {
        // Started in microseconds (the records), touched in milliseconds (the cache).
        let o = overview_of("p", vec![conv("old", Some("p"), 1_772_409_600_000_000, 0), conv("new", Some("p"), 1_000, 1_772_409_700_000)], vec![]);
        assert_eq!(o.conversations[0].hash, "new");
        assert_eq!(o.conversations[1].last_at, 1_772_409_600_000);
    }

    #[test]
    fn kept_items_are_this_projects_still_in_use_and_read_as_one_line() {
        let long = "The release notes are written in plain words for the people who use the app, never for the people who build it, and each line says what changed for them";
        let items = vec![
            kept("1", Some("p"), 10, true, "Docs deploy from the dev branch"),
            kept("2", Some("p"), 30, true, long),
            kept("3", Some("p"), 20, false, "Forgotten"),
            kept("4", Some("q"), 40, true, "Another project's"),
            kept("5", None, 50, true, "For every AI"),
            kept("6", Some("p"), 5, true, "## A heading\nand more"),
            kept("7", Some("p"), 4, true, "   "),
            kept("8", Some("p"), 3, true, "Oldest"),
        ];
        let o = overview_of("p", vec![], items);
        assert_eq!(o.kept_count, 4);
        assert_eq!(o.kept.iter().map(|k| k.id.as_str()).collect::<Vec<_>>(), ["2", "1", "6"]);
        assert!(o.kept[0].text.ends_with('…') && o.kept[0].text.chars().count() <= 91, "{}", o.kept[0].text);
        assert!(!o.kept[0].text.contains("  "));
        assert_eq!(o.kept[2].text, "A heading");
    }

    #[test]
    fn a_project_with_nothing_yet_is_an_empty_overview() {
        let o = overview_of("p", vec![conv("a", Some("other"), 1, 1)], vec![kept("1", None, 1, true, "x")]);
        assert_eq!(o, ProjectOverview { id: "p".into(), ..Default::default() });
    }

    #[test]
    fn a_blank_title_is_no_title() {
        let mut c = conv("a", Some("p"), 1, 1);
        c.title = Some("  ".into());
        assert_eq!(overview_of("p", vec![c], vec![]).conversations[0].title, None);
    }
}
