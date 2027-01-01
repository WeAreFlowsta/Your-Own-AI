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
    /// The program it is a session of: `claude-code`, `codex`, `cursor`,
    /// `opencode`.
    pub tool: String,
    /// The session's own id in that program (its file's name, or its id
    /// in the program's database).
    pub session: String,
    /// Where its file is; for a program that keeps one database, that file.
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
    /// How far the session is read and dealt with: bytes of its file, or
    /// for a program that keeps a database, how many of its messages.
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
    /// A message whose write was begun and not yet known to have landed:
    /// its sequence and the place in the file just past it. Set before the
    /// write and cleared after, so a stop between the two is found out on
    /// the next run and the message is neither lost nor written twice.
    #[serde(default)]
    pub in_hand: Option<(u32, u64)>,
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

/// The folder, on this computer, of the project a conversation was held in.
/// A session imported here names its own folder; any other conversation
/// that carries a project's identity (imported on another computer, or by
/// hand) is matched to a folder already known here with the same identity.
/// None when there is no such folder: a path is never guessed.
pub(crate) fn folder_here(
    records: &Records,
    conversation: &str,
    project: Option<&str>,
    known: &[String],
    is_folder: &dyn Fn(&str) -> bool,
    identity_of: &dyn Fn(&str) -> String,
) -> Option<String> {
    let imported = records.sessions.iter().filter(|s| s.conversation == conversation).filter_map(|s| s.folder.clone()).find(|f| is_folder(f));
    if imported.is_some() {
        return imported;
    }
    let project = project.filter(|p| !p.is_empty())?;
    known.iter().find(|f| is_folder(f) && identity_of(f) == project).cloned()
}

/// The project a conversation was held in, where its record says so.
#[tauri::command]
pub fn conversation_project(app: tauri::AppHandle, agent_key: String, conversation_hash: String) -> Option<String> {
    crate::conversation_cache::read_cache(&app, &agent_key).unwrap_or_default().into_iter().find(|c| c.hash == conversation_hash).and_then(|c| c.project)
}

/// See `folder_here`. `known_folders`: the project folders opened on this
/// computer before.
#[tauri::command]
pub fn conversation_project_folder(app: tauri::AppHandle, agent_key: String, conversation_hash: String, known_folders: Vec<String>) -> Option<String> {
    let records = crate::profile::root(&app).map(|root| load(&root)).unwrap_or_default();
    let project = conversation_project(app, agent_key, conversation_hash.clone());
    folder_here(
        &records,
        &conversation_hash,
        project.as_deref(),
        &known_folders,
        &|f| Path::new(f).is_dir(),
        &|f| crate::project_identity::identity_without_writing(Path::new(f)),
    )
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
    /// When the session began (microseconds), when its store says so apart
    /// from its messages.
    pub began: Option<i64>,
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

/// Read a session file of whole lines from `from` to its end. Only whole
/// lines count: the program may be in the middle of writing the last one,
/// and that line is read on the next look. A file shorter than `from` (it
/// was replaced) is read from its start. `what` says what one line is, the
/// folder it names and when the session began, when the line says.
pub(crate) fn read_lines(path: &Path, from: u64, what: impl Fn(&str) -> (SessionLine, Option<String>, Option<i64>)) -> Result<Stretch, String> {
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
        let (what, folder, began) = what(line.trim_end_matches('\r'));
        if out.folder.is_none() {
            out.folder = folder;
        }
        if out.began.is_none() {
            out.began = began;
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

/// Read a Claude Code session file from `from` to its end.
pub(crate) fn read_claude_code(path: &Path, from: u64) -> Result<Stretch, String> {
    read_lines(path, from, |line| {
        let (what, folder) = claude_code_line(line);
        (what, folder, None)
    })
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

/// Is there something to take from a session now? Its file holds more than
/// was read, and the program has not written to it for `quiet_ms`: a
/// session in full flow is taken when it pauses, not line by line.
pub(crate) fn due(size: u64, read_to: u64, modified_ms: i64, now_ms: i64, quiet_ms: i64) -> bool {
    size > read_to && now_ms - modified_ms >= quiet_ms
}

/// The folder a session was started in: the first line of its file that
/// names one. Only the start of the file is looked at.
pub(crate) fn starting_folder(path: &Path) -> Option<String> {
    use std::io::BufRead;
    let file = std::fs::File::open(path).ok()?;
    std::io::BufReader::new(file).lines().take(200).map_while(Result::ok).find_map(|line| claude_code_line(&line).1)
}

/// What one run took from a session.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Taken {
    /// Messages written in this run, and in all.
    pub added: u32,
    pub written: u32,
    /// The conversation it is (empty when the session has said nothing yet).
    pub conversation: String,
    /// This run made the conversation.
    pub started: bool,
}

/// Which messages of a stretch are still to write, given a message that
/// was in hand when the last run stopped and how many the conversation
/// holds now. Answers (messages already there to pass over, the place the
/// record moves to for them).
pub(crate) fn settle_in_hand(in_hand: Option<(u32, u64)>, written: u32, held_now: u32) -> (u32, Option<u64>) {
    match in_hand {
        // The write landed before the stop: it counts, and reading goes on
        // past it.
        Some((seq, ends_at)) if seq == written && held_now > seq => (written + 1, Some(ends_at)),
        _ => (written, None),
    }
}

/// The source a session's conversation is marked with.
pub(crate) fn source_of(tool: &str) -> String {
    format!("import:{tool}")
}

/// The name a folder is known by: its last part.
pub(crate) fn folder_name(folder: &str) -> String {
    Path::new(folder).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| folder.to_string())
}

/// Take what a session holds past its record into the AI's conversation: the first run makes the conversation (or goes on
/// with one imported by hand before, found by when it began), every run
/// adds only what is new, in order, and the record moves with each message.
/// `only_person`: keep what the person said and pass over the replies.
pub(crate) async fn take(app: &tauri::AppHandle, tool: &str, session: &str, path: &Path, ai_id: &str, ai_name: &str, only_person: bool) -> Result<Taken, String> {
    use tauri::Manager;
    let root = crate::profile::root(app)?;
    let hc = app.try_state::<std::sync::Arc<crate::commands_holochain::HolochainState>>().ok_or("the records are not ready")?;
    let manager = hc.get()?;
    let key = manager.data_key()?;
    let _writing = crate::conversation_import::writing_into(&format!("session:{tool}:{session}"), ai_id)?;

    let mut records = load(&root);
    let mut rec = records.find(tool, session).cloned().unwrap_or_else(|| SessionRecord { tool: tool.into(), session: session.into(), ..Default::default() });
    rec.path = path.to_string_lossy().to_string();
    if rec.ai.is_empty() {
        rec.ai = ai_id.to_string();
    }
    // A session goes into one AI's conversations for good.
    let ai_id = rec.ai.clone();

    // A message was in hand when the last run stopped: did it land?
    if let Some((_, _)) = rec.in_hand {
        let held_now = if rec.conversation.is_empty() {
            0
        } else {
            crate::commands_holochain::get_conversation_transcript(ai_id.clone(), rec.conversation.clone(), app.state()).await.map(|t| t.len() as u32)?
        };
        let (written, moved_to) = settle_in_hand(rec.in_hand, rec.written, held_now);
        rec.written = written;
        if let Some(to) = moved_to {
            rec.read_to = to;
        }
        rec.in_hand = None;
        records.put(rec.clone());
        save(&root, &records)?;
    }

    let stretch = crate::tool_stores::read(tool, path, session, rec.read_to)?;
    if rec.folder.is_none() {
        rec.folder = stretch.folder.clone();
    }
    if rec.started_at.is_none() {
        rec.started_at = stretch.began;
    }
    if let Some(t) = stretch.title_by_person.clone() {
        rec.title = Some(t);
        rec.title_by_person = true;
    } else if let Some(t) = stretch.title_generated.clone().filter(|_| !rec.title_by_person) {
        rec.title = Some(t);
    }
    let mut taken = Taken { written: rec.written, conversation: rec.conversation.clone(), ..Default::default() };
    let wanted = |m: &Said| !only_person || m.role == "user";
    let mut pass_over = 0u32;

    if rec.conversation.is_empty() {
        let Some(first) = stretch.messages.iter().find(|m| wanted(m)) else {
            // Nothing said yet: remember how far the file was looked at.
            rec.read_to = stretch.read_to;
            records.put(rec);
            save(&root, &records)?;
            return Ok(taken);
        };
        let started_at = rec.started_at.or_else(|| stretch.messages.iter().find_map(|m| m.at)).unwrap_or_else(now_micros);
        rec.started_at = Some(started_at);
        let source = source_of(tool);
        // Imported by hand before? The same session began at the same
        // moment: go on with that conversation, past what it holds.
        let listed = crate::commands_holochain::get_conversations(app.clone(), ai_id.clone(), app.state(), None, Some("session import".into())).await.unwrap_or_default();
        if let Some(earlier) = listed.iter().find(|c| c.started_at == started_at && c.source.as_deref() == Some(source.as_str())) {
            let held = crate::commands_holochain::get_conversation_transcript(earlier.agent_key.clone(), earlier.hash.clone(), app.state()).await?;
            rec.conversation = earlier.hash.clone();
            rec.written = held.len() as u32;
            pass_over = rec.written;
        } else {
            let title = crate::conversation_import::session_title(
                rec.title.clone().filter(|_| rec.title_by_person),
                rec.title.clone().filter(|_| !rec.title_by_person),
                &[crate::conversation_import::ImportedMessage { role: first.role.clone(), text: first.text.clone(), ts_us: first.at }],
            );
            let mut meta = serde_json::json!({
                "ai_personality_id": ai_id,
                "ai_personality_name": ai_name,
                "model_used": "imported",
                "started_at": started_at,
                "title": title,
                "source": source,
                "source_id": session,
            });
            if let Some(folder) = rec.folder.as_deref() {
                meta["project"] = serde_json::json!(crate::project_identity::identity_without_writing(Path::new(folder)));
                meta["project_name"] = serde_json::json!(folder_name(folder));
            }
            let founding = crate::commands_holochain::founding_key_for(app, &ai_id);
            let conversation = crate::conversation_import::start_imported(manager, &ai_id, &founding, &key, &meta).await?;
            let listed = crate::commands_holochain::ConversationInfo {
                hash: conversation.clone(),
                ai_personality_id: ai_id.clone(),
                ai_personality_name: ai_name.to_string(),
                model_used: "imported".to_string(),
                started_at,
                last_active_at: Some(started_at),
                title: Some(title),
                source: Some(source),
                project: meta["project"].as_str().map(String::from),
                project_name: meta["project_name"].as_str().map(String::from),
                agent_key: ai_id.clone(),
            };
            // Known to the words kept for search from its first message.
            crate::transcript_search::note_started(app, &listed);
            crate::conversation_cache::append_to_cache(app, &ai_id, listed);
            rec.conversation = conversation;
            rec.title = rec.title.or(meta["title"].as_str().map(String::from));
            taken.started = true;
        }
        taken.conversation = rec.conversation.clone();
        records.put(rec.clone());
        save(&root, &records)?;
    }

    let started_at = rec.started_at.unwrap_or_else(now_micros);
    let mut last_at = None;
    for m in &stretch.messages {
        if !wanted(m) {
            rec.read_to = m.ends_at;
            continue;
        }
        if pass_over > 0 {
            // Already in the conversation from the import made by hand.
            pass_over -= 1;
            rec.read_to = m.ends_at;
            continue;
        }
        let seq = rec.written;
        let at = m.at.unwrap_or(started_at);
        let content = crate::conversation_import::bounded_content(&m.text);
        let plain = serde_json::json!({ "role": m.role, "content": content, "sequence": seq, "timestamp": at, "model": "imported", "thinking": null, "tokens": null });
        rec.in_hand = Some((seq, m.ends_at));
        records.put(rec.clone());
        save(&root, &records)?;
        crate::conversation_import::record_imported(manager, &ai_id, &key, &rec.conversation, &plain).await?;
        rec.written = seq + 1;
        rec.read_to = m.ends_at;
        rec.in_hand = None;
        records.put(rec.clone());
        save(&root, &records)?;
        // Into the words kept for search, as a chat turn goes.
        crate::transcript_search::note_recorded(app, &rec.conversation, seq, &m.role, &content, at, false, false, false, false);
        taken.added += 1;
        last_at = Some(at);
    }
    rec.read_to = stretch.read_to.max(rec.read_to);
    records.put(rec.clone());
    save(&root, &records)?;
    taken.written = rec.written;
    if let Some(at) = last_at {
        crate::conversation_cache::touch(app, &rec.conversation, at);
        // Written to the 0.6 line first: the move's next pass copies it.
        crate::hc07::note_missed(&ai_id);
        crate::vault_escrow::schedule_full_backup(app);
        // The person's other devices list a conversation by its start, which
        // does not change when it grows: this says how long it is now, so a
        // device that read it earlier reads it again.
        if let Err(e) = crate::memory_rows::save_and_cache(app, crate::memory_use::length_row(started_at, rec.written, crate::memory_items::now_ms())).await {
            log::warn!("[tool import] the conversation's length could not be said to the other devices: {e}");
        }
    }
    Ok(taken)
}

fn now_micros() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros() as i64).unwrap_or(0)
}

/// Development builds only: take one session into an AI's conversations,
/// for the UI harness: a Claude Code session file unless `tool` names
/// another program (then `session` is its id where the program keeps a
/// database). A release answers that it is not there.
#[tauri::command]
pub async fn tool_session_take_dev(app: tauri::AppHandle, path: String, ai_id: String, ai_name: String, only_person: Option<bool>, tool: Option<String>, session: Option<String>) -> Result<Taken, String> {
    if !cfg!(debug_assertions) {
        return Err("not found".into());
    }
    let path = PathBuf::from(path);
    let tool = tool.unwrap_or_else(|| crate::tool_stores::CLAUDE_CODE.to_string());
    if !crate::tool_stores::TOOLS.contains(&tool.as_str()) {
        return Err("not a program sessions are brought in from".into());
    }
    let session = match session {
        Some(s) => s,
        None => path.file_stem().map(|s| s.to_string_lossy().to_string()).ok_or("a session file has a name")?,
    };
    take(&app, &tool, &session, &path, &ai_id, &ai_name, only_person.unwrap_or(false)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversations_project_folder_is_found_on_this_computer_or_not_at_all() {
        let session = |conversation: &str, folder: Option<&str>| SessionRecord { tool: "claude-code".into(), session: format!("s-{conversation}"), folder: folder.map(String::from), conversation: conversation.into(), ..Default::default() };
        let records = Records { sessions: vec![session("c1", Some("/work/bakery")), session("c2", Some("/gone/away")), session("c3", None)] };
        let here = |f: &str| f.starts_with("/work/");
        let identity = |f: &str| format!("git:{}", f.rsplit('/').next().unwrap_or(""));
        let known = vec!["/work/ferry".to_string(), "/gone/bakery".to_string(), "/work/other-bakery".to_string()];
        // The session imported here names its folder.
        assert_eq!(folder_here(&records, "c1", None, &known, &here, &identity).as_deref(), Some("/work/bakery"));
        // Its folder is gone: a folder known here with the same identity.
        assert_eq!(folder_here(&records, "c2", Some("git:ferry"), &known, &here, &identity).as_deref(), Some("/work/ferry"));
        // Imported on another computer: by identity alone.
        assert_eq!(folder_here(&records, "elsewhere", Some("git:ferry"), &known, &here, &identity).as_deref(), Some("/work/ferry"));
        // The same identity on a folder that is not on this computer is not a match.
        assert_eq!(folder_here(&records, "elsewhere", Some("git:bakery"), &known, &here, &identity), None);
        // No folder and no project: nothing, never a guess.
        assert_eq!(folder_here(&records, "c3", None, &known, &here, &identity), None);
        assert_eq!(folder_here(&records, "c3", Some(""), &known, &here, &identity), None);
    }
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
    fn a_message_in_hand_at_a_stop_counts_only_when_it_landed() {
        // Stopped before the write landed: the message is still to write.
        assert_eq!(settle_in_hand(Some((5, 900)), 5, 5), (5, None));
        // The write landed and the record did not hear: it counts, and reading goes on past it.
        assert_eq!(settle_in_hand(Some((5, 900)), 5, 6), (6, Some(900)));
        // Nothing was in hand.
        assert_eq!(settle_in_hand(None, 5, 5), (5, None));
        // A record already past the message in hand is left as it is.
        assert_eq!(settle_in_hand(Some((5, 900)), 6, 6), (6, None));
    }

    #[test]
    fn a_folder_is_known_by_its_last_part() {
        assert_eq!(folder_name("/work/bakery-site"), "bakery-site");
        assert_eq!(source_of("claude-code"), "import:claude-code");
    }

    #[test]
    fn a_session_is_due_once_it_has_paused_and_holds_something_new() {
        // Still being written to.
        assert!(!due(180, 100, 990_000, 1_000_000, 120_000));
        // Paused long enough, with something past the place read.
        assert!(due(180, 100, 800_000, 1_000_000, 120_000));
        // Paused, and nothing new.
        assert!(!due(100, 100, 0, 1_000_000, 120_000));
    }

    #[test]
    fn the_starting_folder_is_the_first_one_the_file_names() {
        let dir = scratch("folder");
        let path = dir.join("s1.jsonl");
        let other = serde_json::json!({ "type": "user", "cwd": "/work/elsewhere", "message": { "content": "later, from another folder" } }).to_string();
        std::fs::write(&path, format!("{}\n{}\n{}\n", serde_json::json!({ "aiTitle": "No folder on this line" }), line("user", "Hello.", 1), other)).unwrap();
        assert_eq!(starting_folder(&path).as_deref(), Some("/work/bakery-site"));
        assert_eq!(starting_folder(&dir.join("missing.jsonl")), None);
    }
}
