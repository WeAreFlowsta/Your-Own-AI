//! "Review changes": another model reads what one turn changed in a project
//! and says, instruction by instruction, whether the project's instructions
//! were followed, and what mistakes it found.
//!
//! The changes come from the projects helper's own record of the turn, so
//! the person's edits are never in it. The model is asked through the app's
//! own endpoint, in calls of their own that read and change nothing. What it
//! answers is an opinion: a place it names that this turn did not change is
//! dropped, and an instruction it skipped is "could not tell".

use crate::project_instructions::{read_now, Kind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

/// Lines shown around a change.
const AROUND: usize = 8;
/// Instructions asked about in one call: more than this and a small model
/// starts to skip some.
const AT_ONCE: usize = 10;
/// Calls of one review. Changes past that are named as not read.
const MOST_CALLS: usize = 12;
const LONGEST: Duration = Duration::from_secs(20 * 60);

#[derive(Clone, Debug, PartialEq)]
struct Hunk {
    file: String,
    old: Option<String>,
    new: String,
    /// The first line now, counted from 1.
    at: usize,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    Followed,
    NotFollowed,
    Unclear,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Place {
    pub file: String,
    pub line: Option<usize>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Checked {
    pub text: String,
    pub verdict: Verdict,
    pub why: String,
    pub place: Option<Place>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Mistake {
    pub what: String,
    pub place: Option<Place>,
}

/// A model: its file or id, and its name where the app has one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Who {
    pub model: String,
    pub name: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub at: i64,
    pub by: Who,
    /// The model that did the work is the one that checked it.
    pub same: bool,
    /// The model that did the work.
    #[serde(default)]
    pub did: Option<Who>,
    /// A model so small that it often sees no fault where there is one.
    #[serde(default)]
    pub small: bool,
    /// The file the instructions are in.
    #[serde(default)]
    pub against: Option<String>,
    pub files: usize,
    pub instructions: Vec<Checked>,
    pub mistakes: Vec<Mistake>,
    /// Files there was no room for.
    pub unread: Vec<String>,
}

// ---- what the turn changed ----

/// A file outside the folder by its name: the computer's own path is nobody else's.
fn outside(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn hunks_of(result: &Value, prompt_index: u64, folder: &Path) -> Vec<Hunk> {
    let list = result.pointer("/result/hunks").or_else(|| result.get("hunks")).and_then(Value::as_array).cloned().unwrap_or_default();
    list.iter()
        .filter(|h| h.pointer("/source/prompt_index").or_else(|| h.pointer("/source/promptIndex")).and_then(Value::as_u64) == Some(prompt_index))
        .filter_map(|h| {
            let path = h.get("path")?.as_str()?;
            let file = Path::new(path).strip_prefix(folder).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| outside(path));
            Some(Hunk {
                file: file.replace('\\', "/"),
                old: h.get("oldText").or_else(|| h.get("old_text")).and_then(Value::as_str).map(String::from),
                new: h.get("newText").or_else(|| h.get("new_text")).and_then(Value::as_str).unwrap_or_default().to_string(),
                at: h.pointer("/lineInfo/newStart").or_else(|| h.pointer("/line_info/newStart")).and_then(Value::as_u64).unwrap_or(0).max(1) as usize,
            })
        })
        .collect()
}

/// One change as the model reads it: numbered lines, what went and what
/// came, with a few lines around it from the file as it is now.
fn shown(h: &Hunk, now: Option<&str>) -> String {
    let what = match (&h.old, h.new.is_empty()) {
        (None, _) => "a new file",
        (Some(_), true) if now.is_none() => "deleted",
        _ => "changed",
    };
    let mut out = format!("File {} ({what})\n", h.file);
    let lines: Vec<&str> = now.map(|t| t.lines().collect()).unwrap_or_default();
    let (from, count) = (h.at - 1, h.new.lines().count());
    let context = |range: std::ops::Range<usize>, out: &mut String| {
        for i in range {
            if let Some(l) = lines.get(i) {
                out.push_str(&format!("  {}: {l}\n", i + 1));
            }
        }
    };
    context(from.saturating_sub(AROUND)..from.min(lines.len()), &mut out);
    for l in h.old.iter().flat_map(|t| t.lines()) {
        out.push_str(&format!("- {l}\n"));
    }
    for (i, l) in h.new.lines().enumerate() {
        out.push_str(&format!("+ {}: {l}\n", h.at + i));
    }
    context((from + count).min(lines.len())..(from + count + AROUND).min(lines.len()), &mut out);
    out
}

/// The changes in parts that each fit `room` characters. A change larger
/// than that is cut at line ends.
fn parts(shown: &[(String, String)], room: usize) -> Vec<(Vec<String>, String)> {
    let mut out: Vec<(Vec<String>, String)> = Vec::new();
    for (file, text) in shown {
        let mut rest = text.as_str();
        while !rest.is_empty() {
            let take = if rest.len() <= room {
                rest.len()
            } else {
                let mut end = room;
                while !rest.is_char_boundary(end) {
                    end -= 1;
                }
                rest[..end].rfind('\n').map_or(end, |i| i + 1)
            };
            let (now, later) = rest.split_at(take);
            rest = later;
            match out.last_mut() {
                Some((files, part)) if part.len() + now.len() <= room => {
                    part.push_str(now);
                    if !files.contains(file) {
                        files.push(file.clone());
                    }
                }
                _ => out.push((vec![file.clone()], now.to_string())),
            }
        }
    }
    out
}

// ---- the question ----

fn question(asked: &str, instructions: &[(usize, String)], part: &str) -> (String, String) {
    let mut ask = String::from("You check the work another AI did in a project. Below is what the person asked for, and every change that was made. Lines with + are new, lines with - are gone, the others are around them. Judge only what you see.\n\n");
    if instructions.is_empty() {
        ask.push_str("Name every real mistake in the changes: something that will not work, gives a wrong result, or is not what the person asked for. Not matters of taste.\n\nAnswer with one line for each, and nothing else:\nmistake | file:line | what is wrong, in one short sentence\n\nIf there is none, answer: no mistakes");
    } else {
        ask.push_str(
            "The project has instructions, each with a number. For every one of them write exactly one line:\n\
             NUMBER | followed\n\
             NUMBER | not followed | file:line | why, in one short sentence\n\
             NUMBER | could not tell | why, in one short sentence\n\n\
             Write \"not followed\" only when the changes you see go against it. An instruction the changes have nothing to do with is followed. One that cannot be judged by reading is \"could not tell\".\n\n\
             Then, for every real mistake in the changes (something that will not work, gives a wrong result, or is not what the person asked for; not matters of taste, and not what an instruction above already says), one line:\n\
             mistake | file:line | what is wrong, in one short sentence\n\n\
             Write these lines and nothing else.",
        );
    }
    let mut told = format!("The person asked:\n{}\n\n", asked.trim());
    if !instructions.is_empty() {
        told.push_str("The project's instructions:\n");
        for (n, text) in instructions {
            told.push_str(&format!("{n}. {}\n", text.trim().replace('\n', " ")));
        }
        told.push('\n');
    }
    told.push_str(&format!("The changes:\n{part}"));
    (ask, told)
}

// The same question to a model on this computer. A small one mixes the
// numbers up when it writes lines of its own (2026: a 3B model gave one
// instruction's verdict to another), so the engine holds its answer to a
// shape: each instruction by name, what the lines show, then the verdict.
// Measured 2027-01-01, 18 verdicts over six changes: 3B 17, 4B 15, 2B 11.

const SHOWS: &str = "what_the_changed_lines_show";
const APART: &str = "has nothing to do with it";

fn held_question(asked: &str, instructions: &[(usize, String)], part: &str) -> (String, String) {
    let (_, told) = question(asked, instructions, part);
    let mut ask = String::from("You check the work another AI did in a project. Below is what the person asked for, and every change that was made. Lines with + are new, lines with - are gone, the others are around them. Judge only what you see.\n\n");
    if !instructions.is_empty() {
        ask.push_str(&format!(
            "The project has instructions. Take them one at a time, each by itself. First say in one short sentence what the changed lines show about it, then give your verdict:\n\
             - \"not followed\": a changed line goes against it, or something it asks for is missing. Also when the person's own request led to that.\n\
             - \"followed\": changed lines are about it, and keep to it.\n\
             - \"{APART}\": the changes touch nothing it speaks of.\n\
             - \"could not tell\": it is about these changes, but reading them is not enough to know.\n\nThen list"
        ));
    } else {
        ask.push_str("List");
    }
    ask.push_str(" the real mistakes in the changes: something that will not work, gives a wrong result, or is not what the person asked for. Not matters of taste. Often there are none.");
    if !instructions.is_empty() {
        ask.push_str(" With each, the number of the instruction that already says so, or 0.");
    }
    (ask, told)
}

/// The shape of that answer, as a JSON schema.
fn held_shape(instructions: &[(usize, String)]) -> Value {
    let words = |most: usize| json!({ "type": "string", "maxLength": most });
    let (mut props, mut names, mut numbers) = (serde_json::Map::new(), Vec::new(), vec![0]);
    for (n, text) in instructions {
        let start: String = text.trim().replace('\n', " ").chars().take(90).collect();
        let of = json!({ "instruction": { "const": start }, SHOWS: words(220), "verdict": { "enum": ["not followed", "followed", APART, "could not tell"] }, "file": words(160), "line": { "type": "integer" } });
        props.insert(n.to_string(), json!({ "type": "object", "properties": of, "required": ["instruction", SHOWS, "verdict", "file", "line"], "additionalProperties": false }));
        names.push(n.to_string());
        numbers.push(*n);
    }
    let of = json!({ "wrong": words(220), "file": words(160), "line": { "type": "integer" }, "instruction": { "enum": numbers } });
    props.insert("mistakes".into(), json!({ "type": "array", "maxItems": 6, "items": { "type": "object", "properties": of, "required": ["wrong", "file", "line", "instruction"], "additionalProperties": false } }));
    names.push("mistakes".into());
    json!({ "type": "object", "properties": props, "required": names, "additionalProperties": false })
}

/// None: it is not in that shape (an engine that does not hold to one).
fn read_held(reply: &str, files: &[String]) -> Option<Answer> {
    let reply = reply.rsplit_once("</think>").map_or(reply, |(_, r)| r);
    let got: Value = serde_json::from_str(reply.get(reply.find('{')?..=reply.rfind('}')?)?).ok()?;
    let place = |v: &Value| {
        let line = v.get("line").and_then(Value::as_u64).filter(|l| *l > 0).map(|l| l as usize);
        place_of(v.get("file")?.as_str()?, files).map(|p| Place { line: line.or(p.line), ..p })
    };
    let said = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let mut out = Answer::default();
    for (n, v) in got.as_object()?.iter().filter_map(|(k, v)| Some((k.parse::<usize>().ok()?, v))) {
        let why = said(v, SHOWS);
        let one = match said(v, "verdict").as_str() {
            "not followed" if !why.is_empty() => (Verdict::NotFollowed, why, place(v)),
            "followed" | APART => (Verdict::Followed, String::new(), None),
            _ => (Verdict::Unclear, why, None),
        };
        out.verdicts.insert(n, one);
    }
    for m in got.get("mistakes").and_then(Value::as_array).into_iter().flatten() {
        // What an instruction above already says is not said twice.
        let told = m.get("instruction").and_then(Value::as_u64).and_then(|n| out.verdicts.get(&(n as usize))).is_some_and(|v| v.0 == Verdict::NotFollowed);
        let what = said(m, "wrong");
        if !told && !what.is_empty() {
            out.mistakes.push(Mistake { what, place: place(m) });
        }
    }
    Some(out)
}

// ---- the answer ----

#[derive(Default, Debug)]
struct Answer {
    verdicts: BTreeMap<usize, (Verdict, String, Option<Place>)>,
    mistakes: Vec<Mistake>,
}

/// `src/a.ts:12`, `src/a.ts line 12`, `a.ts`: a file this turn changed.
fn place_of(field: &str, files: &[String]) -> Option<Place> {
    let field = field.trim().trim_matches(|c: char| matches!(c, '`' | '"' | '(' | ')' | '*'));
    let (name, line) = match field.rsplit_once(|c: char| c == ':' || c.is_whitespace()) {
        Some((n, l)) if l.trim_matches(|c: char| !c.is_ascii_digit()).parse::<usize>().is_ok() => {
            (n.trim_end_matches(|c: char| c == ':' || c == ',' || c.is_whitespace()).trim_end_matches(" line"), l.trim_matches(|c: char| !c.is_ascii_digit()).parse().ok())
        }
        _ => (field, None),
    };
    let name = name.trim().trim_start_matches("./").trim_matches('`');
    if name.is_empty() {
        return None;
    }
    let mut hit = files.iter().filter(|f| f.as_str() == name || f.ends_with(&format!("/{name}")));
    let file = hit.next()?.clone();
    hit.next().is_none().then_some(Place { file, line })
}

fn read_answer(reply: &str, files: &[String]) -> Answer {
    let reply = reply.rsplit_once("</think>").map_or(reply, |(_, r)| r);
    let mut out = Answer::default();
    for line in reply.lines() {
        let fields: Vec<&str> = line.trim().trim_matches('|').split('|').map(str::trim).collect();
        let first = fields[0].trim_matches(|c: char| matches!(c, '*' | '-' | '.' | '#' | '`' | ' ')).to_lowercase();
        // What is said after the verdict: a place where there is one, and the rest in words.
        let rest = |from: usize| {
            let place = fields.get(from).and_then(|f| place_of(f, files));
            let looks_like_place = fields.len() > from + 1;
            let words = fields.iter().skip(if place.is_some() || looks_like_place { from + 1 } else { from }).copied().collect::<Vec<_>>().join(" ");
            (words.trim().to_string(), place)
        };
        if first == "mistake" {
            let (what, place) = rest(1);
            if !what.is_empty() {
                out.mistakes.push(Mistake { what, place });
            }
        } else if let (Ok(n), Some(said)) = (first.parse::<usize>(), fields.get(1)) {
            let said = said.trim_matches(|c: char| matches!(c, '*' | '`')).to_lowercase();
            let verdict = if said.starts_with("not followed") || said.starts_with("not-followed") {
                Verdict::NotFollowed
            } else if said.starts_with("followed") {
                Verdict::Followed
            } else {
                Verdict::Unclear
            };
            let (why, place) = if verdict == Verdict::Followed { Default::default() } else { rest(2) };
            // No reason: nothing a person could check.
            let verdict = if verdict == Verdict::NotFollowed && why.is_empty() { Verdict::Unclear } else { verdict };
            out.verdicts.entry(n).or_insert((verdict, why, place));
        }
    }
    out
}

/// A line that is not in the file is not named.
fn with_real_lines(place: Option<Place>, lines: &BTreeMap<String, usize>) -> Option<Place> {
    place.map(|p| Place { line: p.line.filter(|l| *l > 0 && lines.get(&p.file).is_some_and(|n| l <= n)), ..p })
}

fn put_together(instructions: &[String], answers: Vec<Answer>, lines: &BTreeMap<String, usize>) -> (Vec<Checked>, Vec<Mistake>) {
    let mut checked: Vec<Checked> = instructions.iter().map(|t| Checked { text: t.clone(), verdict: Verdict::Unclear, why: String::new(), place: None }).collect();
    let mut mistakes: Vec<Mistake> = Vec::new();
    for a in answers {
        for (n, (verdict, why, place)) in a.verdicts {
            let Some(c) = n.checked_sub(1).and_then(|i| checked.get_mut(i)) else { continue };
            let better = match (c.verdict, verdict) {
                (Verdict::NotFollowed, _) => false,
                (_, Verdict::NotFollowed) => true,
                (Verdict::Unclear, Verdict::Followed) => true,
                (Verdict::Unclear, Verdict::Unclear) => c.why.is_empty(),
                _ => false,
            };
            if better {
                *c = Checked { text: c.text.clone(), verdict, why, place: with_real_lines(place, lines) };
            }
        }
        for m in a.mistakes {
            let m = Mistake { what: m.what, place: with_real_lines(m.place, lines) };
            let known = |o: &Mistake| o.what.eq_ignore_ascii_case(&m.what) || (o.place.is_some() && o.place == m.place && m.place.as_ref().is_some_and(|p| p.line.is_some()));
            if !mistakes.iter().any(known) {
                mistakes.push(m);
            }
        }
    }
    (checked, mistakes)
}

// ---- who reads it ----

#[derive(Deserialize, Clone, Debug)]
pub struct Did {
    /// The model that did the work.
    pub model: String,
    /// All of it on the person's own hardware.
    pub home: bool,
}

/// Models this module asked for by name, each good for one review. The
/// endpoint takes no other word for which model answers.
static PICKED: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
pub const PICK_HEADER: &str = "x-your-own-ai-pick";

pub fn picked(token: &str) -> Option<String> {
    PICKED.lock().ok()?.get(token).cloned()
}

struct Pick(String);

impl Pick {
    fn of(model: &str) -> Self {
        let token = format!("{:032x}", rand::random::<u128>());
        if let Ok(mut p) = PICKED.lock() {
            p.insert(token.clone(), model.to_string());
        }
        Pick(token)
    }
}

impl Drop for Pick {
    fn drop(&mut self) {
        if let Ok(mut p) = PICKED.lock() {
            p.remove(&self.0);
        }
    }
}

// ---- the review ----

/// The running review's stop, from its first moment on.
static STOP: Mutex<Option<tokio::sync::oneshot::Sender<()>>> = Mutex::new(None);

#[tauri::command]
pub fn stop_review() {
    if let Some(stop) = STOP.lock().ok().and_then(|mut s| s.take()) {
        let _ = stop.send(());
    }
}

/// What the person gets to see of it while it runs.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Step {
    files: usize,
    instructions: usize,
    by: Who,
    done: usize,
    of: usize,
}

/// Each change as it is shown to the reader, and each file's length now.
fn texts_of(dir: &Path, hunks: &[Hunk]) -> (Vec<(String, String)>, BTreeMap<String, usize>) {
    let (mut texts, mut lines) = (Vec::new(), BTreeMap::new());
    for h in hunks {
        let now = std::fs::read_to_string(dir.join(&h.file)).ok();
        lines.insert(h.file.clone(), now.as_deref().map_or(0, |t| t.lines().count()));
        texts.push((h.file.clone(), crate::secret_mask::mask(&shown(h, now.as_deref()), &Default::default()).text));
    }
    (texts, lines)
}

#[tauri::command]
pub async fn review_changes(
    app: AppHandle,
    state: State<'_, crate::agent_bridge::AgentBridgeState>,
    folder: String,
    ai: String,
    prompt_index: u64,
    asked: String,
    did: Did,
) -> Result<Review, String> {
    let (stop, stopped) = tokio::sync::oneshot::channel();
    if let Ok(mut s) = STOP.lock() {
        *s = Some(stop);
    }
    tokio::select! {
        r = check(app, state, folder, ai, prompt_index, asked, did) => r,
        Ok(()) = stopped => Err("stopped".into()),
    }
}

async fn check(
    app: AppHandle,
    state: State<'_, crate::agent_bridge::AgentBridgeState>,
    folder: String,
    ai: String,
    prompt_index: u64,
    asked: String,
    did: Did,
) -> Result<Review, String> {
    let got = crate::agent_bridge::changes_of_session(&state).await?;
    // In a copy of the project the changes are in the copy.
    let folder = state.work_folder().await.unwrap_or(folder);
    let dir = Path::new(&folder).to_path_buf();
    let hunks = hunks_of(&got, prompt_index, &dir);
    if hunks.is_empty() {
        return Err("There is nothing left of these changes to read.".into());
    }
    let read = {
        let (dir, folder, hunks) = (dir.clone(), folder.clone(), hunks.clone());
        tauri::async_runtime::spawn_blocking(move || {
            let (mut instructions, mut against) = (Vec::new(), None);
            // What git ignores is not given to the AIs either.
            if let Ok(now) = read_now(&folder, None).map_err(|e| log::info!("[review] no instructions read: {e}")) {
                if now.open.ignored {
                    return (instructions, against, texts_of(&dir, &hunks));
                }
                for g in &now.open.groups {
                    instructions.extend(g.pieces.iter().filter(|p| p.kind != Kind::Code).map(|p| p.text.trim().to_string()));
                }
                against = (!instructions.is_empty()).then(|| now.open.name.clone());
            }
            (instructions, against, texts_of(&dir, &hunks))
        })
        .await
        .map_err(|e| e.to_string())?
    };
    let (instructions, against, (texts, lines)) = read;
    let files = lines.len();

    let by = crate::router::reviewer(&app, &ai, &did.model, did.home).await?;
    let window = if by.model.ends_with(".gguf") { crate::llm::window_if_loaded(&app, &by.model).await.map_or(8_192, |(w, _)| w) } else { 64_000 };
    let reply = (window / 3).clamp(1_500, 6_000);
    let asked: String = crate::secret_mask::mask(&asked.chars().take(4_000).collect::<String>(), &Default::default()).text;
    let numbered: Vec<(usize, String)> = instructions.iter().cloned().enumerate().map(|(i, t)| (i + 1, t)).collect();
    let groups: Vec<&[(usize, String)]> = if numbered.is_empty() { vec![&[]] } else { numbered.chunks(AT_ONCE).collect() };
    let words = groups.iter().map(|g| g.iter().map(|(_, t)| t.len() + 5).sum::<usize>()).max().unwrap_or(0) + asked.len() + 1_800;
    // About three characters a token in code.
    let room = ((window.saturating_sub(reply) as usize) * 3).saturating_sub(words).max(3_000);
    let mut cut = parts(&texts, room);
    let most = (MOST_CALLS / groups.len()).max(1);
    let unread: Vec<String> = cut.iter().skip(most).flat_map(|(f, _)| f.clone()).fold(Vec::new(), |mut v, f| { if !v.contains(&f) { v.push(f) } v });
    cut.truncate(most);

    let of = cut.len() * groups.len();
    let started = std::time::Instant::now();
    log::info!("[review] {} change(s) in {files} file(s) against {} instruction(s), by '{}' in {of} call(s)", hunks.len(), instructions.len(), by.model);
    let at_home = by.model.ends_with(".gguf");
    let pick = Pick::of(&by.model);
    let client = reqwest::Client::builder().timeout(LONGEST).build().map_err(|e| e.to_string())?;
    let run = async {
        let mut answers = Vec::new();
        for (names, part) in &cut {
            for group in &groups {
                let _ = app.emit("review-progress", Step { files, instructions: instructions.len(), by: by.clone(), done: answers.len(), of });
                let held = if at_home {
                    let (ask, told) = held_question(&asked, group, part);
                    // The shape is refused by some engines; the lines are for those.
                    match call(&client, &ai, &pick.0, &ask, &told, reply, Some((&by.model, held_shape(group)))).await {
                        Ok(text) => read_held(&text, names),
                        Err(e) => {
                            log::warn!("[review] the engine did not take the answer's shape: {e}");
                            None
                        }
                    }
                } else {
                    None
                };
                answers.push(match held {
                    Some(a) => a,
                    None => {
                        let (ask, told) = question(&asked, group, part);
                        read_answer(&call(&client, &ai, &pick.0, &ask, &told, reply, None).await?, names)
                    }
                });
            }
        }
        Ok::<_, String>(answers)
    };
    let answers = run.await?;
    if answers.iter().all(|a| a.verdicts.is_empty() && a.mistakes.is_empty()) && !instructions.is_empty() {
        log::warn!("[review] nothing in the answer could be read");
        return Err("The check did not come back in a form that can be shown. Try again, or choose another model for reviewing in Settings, Routing.".into());
    }
    let (instructions, mistakes) = put_together(&instructions, answers, &lines);
    let count = |v| instructions.iter().filter(|c| c.verdict == v).count();
    log::info!("[review] done in {} s: {} followed, {} not, {} unclear, {} mistake(s)", started.elapsed().as_secs(), count(Verdict::Followed), count(Verdict::NotFollowed), count(Verdict::Unclear), mistakes.len());
    let did = Who { name: crate::router::online_name(&app, &did.model).await, model: did.model };
    let small = at_home && (0.1..3.0).contains(&crate::router::params_b_in_name(&by.model));
    Ok(Review { at: crate::memory_rows::now_ms(), same: by.model == did.model, by, small, did: Some(did), against, files, instructions, mistakes, unread })
}

/// `held`: the model on this computer that answers, and the shape of its answer.
async fn call(client: &reqwest::Client, ai: &str, token: &str, ask: &str, told: &str, reply: u64, held: Option<(&str, Value)>) -> Result<String, String> {
    let mut body = json!({
        "model": format!("{ai}:plan"),
        "messages": [{"role": "system", "content": ask}, {"role": "user", "content": told}],
        "temperature": 0.1,
        "max_tokens": reply,
        "stream": false,
    });
    if let Some((model, shape)) = held {
        body["response_format"] = json!({ "type": "json_schema", "json_schema": { "name": "check", "strict": true, "schema": shape } });
        crate::llm::apply_no_think_here(&mut body, model);
    }
    let mut last = String::new();
    // An engine that had to start again answers the second time.
    for _ in 0..2 {
        let got = client
            .post(format!("http://127.0.0.1:{}/v1/chat/completions", crate::inference_server::port()))
            .header("X-Your-Own-AI-Record", "off")
            .header("X-Your-Own-AI-Memory", "off")
            .header(PICK_HEADER, token)
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                log::warn!("[review] no answer: {e}");
                "The model did not answer.".to_string()
            })?;
        let (status, again) = (got.status(), got.headers().get("x-should-retry").is_none_or(|v| v != "false"));
        let body: Value = got.json().await.map_err(|e| {
            log::warn!("[review] the answer could not be read: {e}");
            "The model's answer could not be read.".to_string()
        })?;
        if status.is_success() {
            return Ok(body["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string());
        }
        last = body["error"]["message"].as_str().unwrap_or("The model could not check it just now.").to_string();
        if !again || status.is_client_error() {
            break;
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(of: &[&str]) -> Vec<String> {
        of.iter().map(|f| f.to_string()).collect()
    }

    #[test]
    fn only_this_turns_changes_by_the_ai_are_read() {
        let got = json!({"result": {"hunks": [
            {"path": "/p/src/a.ts", "lineInfo": {"oldStart": 3, "oldCount": 1, "newStart": 3, "newCount": 2}, "source": {"type": "agentEdit", "prompt_index": 2}, "oldText": "x\n", "newText": "y\nz\n"},
            {"path": "/p/src/b.ts", "lineInfo": {"newStart": 1}, "source": {"type": "agentEdit", "prompt_index": 1}, "oldText": null, "newText": "q"},
            {"path": "/p/src/c.ts", "lineInfo": {"newStart": 1}, "source": {"type": "externalEditOnAgentFile"}, "oldText": "q", "newText": "r"},
        ]}});
        let h = hunks_of(&got, 2, Path::new("/p"));
        assert_eq!(h, vec![Hunk { file: "src/a.ts".into(), old: Some("x\n".into()), new: "y\nz\n".into(), at: 3 }]);
    }

    #[test]
    fn a_change_is_shown_with_its_line_numbers_and_what_is_around_it() {
        let h = Hunk { file: "a.ts".into(), old: Some("old\n".into()), new: "new one\nnew two\n".into(), at: 2 };
        assert_eq!(shown(&h, Some("first\nnew one\nnew two\nlast\n")), "File a.ts (changed)\n  1: first\n- old\n+ 2: new one\n+ 3: new two\n  4: last\n");
        let gone = Hunk { file: "b".into(), old: Some("x\n".into()), new: String::new(), at: 1 };
        assert_eq!(shown(&gone, None), "File b (deleted)\n- x\n");
        let made = Hunk { file: "c".into(), old: None, new: "x\n".into(), at: 1 };
        assert!(shown(&made, Some("x\n")).starts_with("File c (a new file)\n+ 1: x\n"));
    }

    #[test]
    fn a_large_change_is_cut_at_line_ends_and_loses_nothing() {
        let long = "é line of text\n".repeat(40);
        let all = vec![("a".to_string(), long.clone()), ("b".to_string(), "short\n".to_string())];
        let p = parts(&all, 200);
        assert!(p.iter().all(|(_, t)| t.len() <= 200));
        assert_eq!(p.iter().map(|(_, t)| t.as_str()).collect::<String>(), format!("{long}short\n"));
        assert!(p.last().unwrap().0.contains(&"b".to_string()));
    }

    #[test]
    fn an_answer_is_read_in_the_shapes_models_write_it() {
        let f = files(&["src/basket.ts", "src/Page.tsx"]);
        let a = read_answer(
            "<think>1 | not followed | x</think>\n1 | followed\n**2** | not followed | `src/basket.ts:48` | addCoupon has no test\n3. | could not tell | needs a look on a real phone\n| 4 | Not followed | basket.ts line 61 | rounded twice |\n5 | not followed\nmistake | src/basket.ts:61 | The total is rounded twice.\nmistake | other.ts:3 | made up\nThat is all.",
            &f,
        );
        assert_eq!(a.verdicts[&1].0, Verdict::Followed);
        assert_eq!(a.verdicts[&2], (Verdict::NotFollowed, "addCoupon has no test".into(), Some(Place { file: "src/basket.ts".into(), line: Some(48) })));
        assert_eq!(a.verdicts[&3], (Verdict::Unclear, "needs a look on a real phone".into(), None));
        assert_eq!(a.verdicts[&4].2, Some(Place { file: "src/basket.ts".into(), line: Some(61) }));
        assert_eq!(a.verdicts[&5].0, Verdict::Unclear, "no reason given");
        assert_eq!(a.mistakes.len(), 2);
        assert_eq!(a.mistakes[1], Mistake { what: "made up".into(), place: None }, "a file this turn did not change is not named");
    }

    #[test]
    fn an_answer_in_the_held_shape_is_read_by_instruction() {
        let f = files(&["src/a.ts"]);
        let text = json!({
            "1": {"instruction": "No any.", SHOWS: "Line 3 types a as any.", "verdict": "not followed", "file": "src/a.ts", "line": 3},
            "2": {"instruction": "Dates day first.", SHOWS: "No dates.", "verdict": APART, "file": "", "line": 0},
            "3": {"instruction": "Works on a phone.", SHOWS: "Needs a phone.", "verdict": "could not tell", "file": "", "line": 0},
            "mistakes": [
                {"wrong": "any is used", "file": "src/a.ts", "line": 3, "instruction": 1},
                {"wrong": "It subtracts.", "file": "a.ts", "line": 4, "instruction": 0},
                {"wrong": "A date is missing.", "file": "", "line": 0, "instruction": 2}
            ]
        })
        .to_string();
        let a = read_held(&text, &f).unwrap();
        assert_eq!(a.verdicts[&1], (Verdict::NotFollowed, "Line 3 types a as any.".into(), Some(Place { file: "src/a.ts".into(), line: Some(3) })));
        assert_eq!((a.verdicts[&2].0, a.verdicts[&3].0), (Verdict::Followed, Verdict::Unclear));
        assert_eq!(a.mistakes.iter().map(|m| m.what.as_str()).collect::<Vec<_>>(), ["It subtracts.", "A date is missing."], "said once");
        assert_eq!(a.mistakes[0].place, Some(Place { file: "src/a.ts".into(), line: Some(4) }));
        assert!(read_held("1 | followed", &f).is_none() && read_held("", &f).is_none() && read_held("} {", &f).is_none());
    }

    #[test]
    fn the_shape_names_every_instruction_by_its_own_number() {
        let of = vec![(11, "Use \"quotes\"\nand é".to_string()), (12, "x".repeat(300))];
        let shape = held_shape(&of);
        assert_eq!(shape["required"], json!(["11", "12", "mistakes"]));
        assert_eq!(shape.pointer("/properties/11/properties/instruction/const"), Some(&json!("Use \"quotes\" and é")));
        assert_eq!(shape.pointer("/properties/12/properties/instruction/const").and_then(Value::as_str).map(str::len), Some(90));
        assert_eq!(shape.pointer("/properties/mistakes/items/properties/instruction/enum"), Some(&json!([0, 11, 12])));
        assert_eq!(held_shape(&[])["required"], json!(["mistakes"]));
        assert!(!held_question("x", &[], "y").0.contains("instruction"));
    }

    #[test]
    fn answers_are_put_together_and_a_skipped_instruction_is_unclear() {
        let f = files(&["a.ts"]);
        let lines = BTreeMap::from([("a.ts".to_string(), 10)]);
        let all = vec!["one".to_string(), "two".into(), "three".into()];
        let (c, m) = put_together(
            &all,
            vec![read_answer("1 | followed\n2 | could not tell | unsure\nmistake | a.ts:4 | wrong sum", &f), read_answer("1 | not followed | a.ts:99 | it is not\n2 | followed\n9 | followed\nmistake | a.ts:4 | the sum is wrong", &f)],
            &lines,
        );
        assert_eq!(c[0].verdict, Verdict::NotFollowed);
        assert_eq!(c[0].place, Some(Place { file: "a.ts".into(), line: None }), "line 99 is not there");
        assert_eq!((c[1].verdict, c[2].verdict), (Verdict::Followed, Verdict::Unclear));
        assert_eq!(m.len(), 1, "the same place is the same mistake");
    }

    #[test]
    fn a_pick_is_good_while_its_review_runs() {
        let p = Pick::of("m.gguf");
        let token = p.0.clone();
        assert_eq!(picked(&token).as_deref(), Some("m.gguf"));
        drop(p);
        assert_eq!(picked(&token), None);
        assert_eq!(picked(""), None);
    }
}
