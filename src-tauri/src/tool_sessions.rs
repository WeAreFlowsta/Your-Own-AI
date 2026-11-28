//! Sessions of another program on this computer, taken into an AI's
//! conversations and kept level with them.
//!
//! A coding tool writes each session to a file and adds to it as the
//! session goes on. For every session taken in, a small record says how far
//! its file has been read and how much of it is written, so one path serves
//! every case: a first import, a session that grew since, an import the app
//! was closed in the middle of. Each goes on from the place the record
//! names, and what is already written is never written twice.
//!
//! The record holds where a session's file is and how far it was taken, never
//! what was said in it.

use crate::conversation_import::{claude_code_line, ImportedMessage, SessionLine};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// How far one session has been taken.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub(crate) struct SessionRecord {
    /// The program it is a session of: `claude-code`.
    pub tool: String,
    /// The session's own id in that program (its file's name).
    pub session: String,
    /// Where its file is.
    pub path: String,
    /// The folder the session was started in, when its file says.
    #[serde(default)]
    pub folder: Option<String>,
    /// The AI whose conversations it goes into.
    #[serde(default)]
    pub ai: String,
    /// The conversation it became; empty until its first message is written.
    #[serde(default)]
    pub conversation: String,
    /// Bytes of the file read and dealt with: every message up to here is
    /// either written or waiting in `pending`.
    #[serde(default)]
    pub read_to: u64,
    /// Messages written to the conversation.
    #[serde(default)]
    pub written: u32,
    /// When the session began (microseconds), from its first message.
    #[serde(default)]
    pub started_at: Option<i64>,
    /// The title it is shown by, and whether the person gave it.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub title_by_person: bool,
    /// The file's size when last looked at, and when it last differed
    /// (milliseconds): a session is taken once it has been quiet a while.
    #[serde(default)]
    pub seen_size: u64,
    #[serde(default)]
    pub changed_at_ms: i64,
}

/// Every session's record on this profile.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub(crate) struct Records {
    #[serde(default)]
    pub sessions: Vec<SessionRecord>,
}

impl Records {
    pub(crate) fn find(&self, tool: &str, session: &str) -> Option<&SessionRecord> {
        self.sessions.iter().find(|s| s.tool == tool && s.session == session)
    }

    /// Put a session's record in place of the one it has, or add it.
    pub(crate) fn put(&mut self, record: SessionRecord) {
        match self.sessions.iter_mut().find(|s| s.tool == record.tool && s.session == record.session) {
            Some(held) => *held = record,
            None => self.sessions.push(record),
        }
    }
}

/// Where the records are kept: beside the imports, in the profile.
pub(crate) fn records_path(profile_root: &Path) -> PathBuf {
    profile_root.join("imports").join("sessions.json")
}

pub(crate) fn load(profile_root: &Path) -> Records {
    std::fs::read_to_string(records_path(profile_root)).ok().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

/// Written whole to a file beside it and moved into place, so a stop in the
/// middle of a write leaves the last good records.
pub(crate) fn save(profile_root: &Path, records: &Records) -> Result<(), String> {
    let path = records_path(profile_root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let beside = path.with_extension("json.new");
    std::fs::write(&beside, serde_json::to_vec_pretty(records).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&beside, &path).map_err(|e| e.to_string())
}

/// What a session's file holds past a place in it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Stretch {
    /// What was said, in the file's order.
    pub messages: Vec<Said>,
    /// The latest title of each kind found in this stretch.
    pub title_by_person: Option<String>,
    pub title_generated: Option<String>,
    /// The folder the first line that names one was sent from.
    pub folder: Option<String>,
    /// Where the next read starts: the end of the last whole line.
    pub read_to: u64,
}

/// One message with the place in the file just past its line, so a record
/// can say exactly how far it has been taken.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Said {
    pub role: String,
    pub text: String,
    pub at: Option<i64>,
    pub ends_at: u64,
}

impl From<(ImportedMessage, u64)> for Said {
    fn from((m, ends_at): (ImportedMessage, u64)) -> Self {
        Said { role: m.role, text: m.text, at: m.ts_us, ends_at }
    }
}

/// Read a Claude Code session file from `from` to its end. Only whole lines
/// count: the program may be in the middle of writing the last one, and
/// that line is read on the next look. A file shorter than `from` (it was
/// replaced) is read from its start.
pub(crate) fn read_claude_code(path: &Path, from: u64) -> Result<Stretch, String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("Could not open {path:?}: {e}"))?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let from = if from > len { 0 } else { from };
    file.seek(SeekFrom::Start(from)).map_err(|e| e.to_string())?;
    let mut bytes = Vec::with_capacity((len - from) as usize);
    file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let mut out = Stretch { read_to: from, ..Default::default() };
    let mut at = 0usize;
    while let Some(end) = bytes[at..].iter().position(|b| *b == b'\n') {
        let line = String::from_utf8_lossy(&bytes[at..at + end]);
        at += end + 1;
        let ends_at = from + at as u64;
        let (what, folder) = claude_code_line(line.trim_end_matches('\r'));
        if out.folder.is_none() {
            out.folder = folder;
        }
        match what {
            SessionLine::Message(m) => out.messages.push((m, ends_at).into()),
            SessionLine::Title { by_person: true, text } => out.title_by_person = Some(text),
            SessionLine::Title { by_person: false, text } => out.title_generated = Some(text),
            SessionLine::Other => {}
        }
        out.read_to = ends_at;
    }
    Ok(out)
}

/// The sessions in a Claude Code projects folder: each `.jsonl` one level
/// down (a project's folder) or directly inside, as (session id, file).
/// The `subagents` folders hold side conversations and are left out.
pub(crate) fn claude_code_sessions(root: &Path) -> Vec<(String, PathBuf)> {
    fn files(dir: &Path, deeper: bool, out: &mut Vec<(String, PathBuf)>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if deeper && entry.file_name() != "subagents" {
                    files(&path, false, out);
                }
                continue;
            }
            if path.extension().is_some_and(|e| e == "jsonl") {
                if let Some(id) = path.file_stem().map(|s| s.to_string_lossy().to_string()) {
                    out.push((id, path));
                }
            }
        }
    }
    let mut out = Vec::new();
    files(root, true, &mut out);
    out.sort();
    out
}

/// Has a session been quiet long enough to take what it added? `size` is
/// its file's size now. Answers the record to keep (the size seen, and when
/// it last changed) and whether to take it now.
pub(crate) fn quiet_enough(record: &SessionRecord, size: u64, now_ms: i64, quiet_ms: i64) -> (u64, i64, bool) {
    if size != record.seen_size {
        return (size, now_ms, false);
    }
    (size, record.changed_at_ms, size > record.read_to && now_ms - record.changed_at_ms >= quiet_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yoai-tool-sessions-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn line(kind: &str, text: &str, second: u32) -> String {
        serde_json::json!({
            "type": kind, "cwd": "/work/bakery-site", "timestamp": format!("2026-03-03T09:00:{second:02}.000Z"),
            "message": { "role": kind, "content": [{ "type": "text", "text": text }] },
        })
        .to_string()
    }

    #[test]
    fn a_session_is_read_from_where_the_last_read_stopped() {
        let dir = scratch("grows");
        let path = dir.join("s1.jsonl");
        std::fs::write(&path, format!("{}\n{}\n", line("user", "What does the oven cost?", 1), line("assistant", "The deck oven is 4,200.", 2))).unwrap();
        let first = read_claude_code(&path, 0).unwrap();
        assert_eq!(first.messages.len(), 2);
        assert_eq!(first.folder.as_deref(), Some("/work/bakery-site"));
        assert_eq!(first.read_to, std::fs::metadata(&path).unwrap().len());
        assert_eq!(first.messages[1].ends_at, first.read_to);

        // Nothing new: nothing read, the place stays.
        let again = read_claude_code(&path, first.read_to).unwrap();
        assert!(again.messages.is_empty());
        assert_eq!(again.read_to, first.read_to);

        // The session goes on: only what was added comes back.
        let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(f, "{}", line("user", "And the mixer?", 3)).unwrap();
        let more = read_claude_code(&path, first.read_to).unwrap();
        assert_eq!(more.messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), vec!["And the mixer?"]);
        assert!(more.read_to > first.read_to);
    }

    #[test]
    fn a_line_still_being_written_waits_for_the_next_look() {
        let dir = scratch("half");
        let path = dir.join("s1.jsonl");
        let whole = line("user", "First question.", 1);
        let half = &line("assistant", "An answer that is not finished", 2)[..40];
        std::fs::write(&path, format!("{whole}\n{half}")).unwrap();
        let read = read_claude_code(&path, 0).unwrap();
        assert_eq!(read.messages.len(), 1);
        assert_eq!(read.read_to as usize, whole.len() + 1, "the place is the end of the last whole line");
    }

    #[test]
    fn tool_traffic_and_side_conversations_are_passed_over_and_titles_are_kept() {
        let dir = scratch("other");
        let path = dir.join("s1.jsonl");
        let lines = [
            serde_json::json!({ "type": "user", "isSidechain": true, "message": { "content": "a side conversation" } }).to_string(),
            serde_json::json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "content": "ls output" }] } }).to_string(),
            serde_json::json!({ "type": "user", "message": { "content": "<system-reminder>harness note</system-reminder>" } }).to_string(),
            serde_json::json!({ "aiTitle": "Oven prices" }).to_string(),
            line("user", "What does the oven cost?", 1),
            "not json at all".to_string(),
            serde_json::json!({ "customTitle": "Bakery kit" }).to_string(),
        ];
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        let read = read_claude_code(&path, 0).unwrap();
        assert_eq!(read.messages.len(), 1);
        assert_eq!(read.title_generated.as_deref(), Some("Oven prices"));
        assert_eq!(read.title_by_person.as_deref(), Some("Bakery kit"));
        assert_eq!(read.read_to, std::fs::metadata(&path).unwrap().len(), "lines passed over are still behind the place");
    }

    #[test]
    fn a_file_that_was_replaced_by_a_shorter_one_is_read_from_its_start() {
        let dir = scratch("shorter");
        let path = dir.join("s1.jsonl");
        std::fs::write(&path, format!("{}\n", line("user", "Only this.", 1))).unwrap();
        let read = read_claude_code(&path, 10_000).unwrap();
        assert_eq!(read.messages.len(), 1);
    }

    #[test]
    fn records_are_kept_and_read_back_and_a_session_has_one_record() {
        let dir = scratch("records");
        assert_eq!(load(&dir), Records::default());
        let mut records = Records::default();
        records.put(SessionRecord { tool: "claude-code".into(), session: "s1".into(), path: "/x/s1.jsonl".into(), read_to: 10, written: 2, ..Default::default() });
        records.put(SessionRecord { tool: "claude-code".into(), session: "s1".into(), path: "/x/s1.jsonl".into(), read_to: 30, written: 3, ..Default::default() });
        records.put(SessionRecord { tool: "claude-code".into(), session: "s2".into(), path: "/x/s2.jsonl".into(), ..Default::default() });
        save(&dir, &records).unwrap();
        let back = load(&dir);
        assert_eq!(back.sessions.len(), 2);
        assert_eq!(back.find("claude-code", "s1").map(|s| (s.read_to, s.written)), Some((30, 3)));
        assert!(back.find("codex", "s1").is_none());
    }

    #[test]
    fn sessions_are_found_one_folder_down_and_side_conversations_are_not() {
        let root = scratch("found");
        std::fs::create_dir_all(root.join("project-a/subagents")).unwrap();
        std::fs::create_dir_all(root.join("project-a/abc/subagents")).unwrap();
        std::fs::write(root.join("project-a/abc.jsonl"), "").unwrap();
        std::fs::write(root.join("project-a/notes.txt"), "").unwrap();
        std::fs::write(root.join("project-a/abc/subagents/side.jsonl"), "").unwrap();
        std::fs::write(root.join("top.jsonl"), "").unwrap();
        let found: Vec<String> = claude_code_sessions(&root).into_iter().map(|(id, _)| id).collect();
        assert_eq!(found, vec!["abc".to_string(), "top".to_string()]);
    }

    #[test]
    fn a_session_is_taken_once_it_has_been_quiet_and_has_something_new() {
        let held = SessionRecord { read_to: 100, seen_size: 150, changed_at_ms: 1_000, ..Default::default() };
        // Still growing: the size is noted, the wait starts again.
        assert_eq!(quiet_enough(&held, 180, 5_000, 120_000), (180, 5_000, false));
        // The same size, not long enough.
        assert_eq!(quiet_enough(&held, 150, 60_000, 120_000), (150, 1_000, false));
        // Quiet long enough, with something past the place read.
        assert_eq!(quiet_enough(&held, 150, 121_000, 120_000), (150, 1_000, true));
        // Quiet, and nothing new.
        let level = SessionRecord { read_to: 150, ..held };
        assert_eq!(quiet_enough(&level, 150, 500_000, 120_000), (150, 1_000, false));
    }
}
