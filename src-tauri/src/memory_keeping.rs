//! Keeping without being asked. Each exchange recorded on this device
//! waits here as a pointer. When the computer is idle, a model that passed
//! the built-in check is asked whether the exchange settled something;
//! when it did, the same model writes it as one item. The item is marked
//! as kept by the AI and not confirmed by the person, it can be undone,
//! and tidying looks at it like any other.
//!
//! Nothing here runs during the person's turn, on a model that has not
//! passed, while keeping is turned off, for a private conversation, or
//! for a reply the person stopped. Nothing goes back through older
//! conversations: only exchanges recorded from now on wait here.

use crate::memory_check::{Part, Passage};
use crate::memory_items::{Audience, ItemType};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

const JOB: &str = "keeping what was settled";
/// Exchanges waiting to be looked at: pointers, never text.
const QUEUE_FILE: &str = "memory-keep-queue.enc";
/// Each message of an exchange is cut to this, and the whole to `SPAN_CHARS`.
const MESSAGE_CHARS: usize = 1500;
const SPAN_CHARS: usize = 6000;

static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
static RUNNING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The item form. The words are measured: items were read with exactly
/// this text.
pub(crate) const ITEM_SYSTEM: &str = "You keep a person's memory of their work with their AI. You are shown ONE dated exchange from their conversations. Decide whether it holds something worth keeping for later, and write it as one item.\nkind \"decision\": they chose something (give the choice and the reason).\nkind \"done\": something was built, fixed, shipped or finished.\nkind \"open\": something was left to do, or is waiting on someone.\nkind \"detail\": a name, number, path, command or setting they may need again.\nkind \"rule\": how they want the AI to behave from now on.\nkind \"about_person\": a lasting fact about the person themselves.\nkind \"nothing\": passing talk, a test message, pasted logs with no outcome, or work in progress with no result yet.\n\"subject\": two to four words naming what it is about. \"statement\": one sentence that stands alone, using the real names and values from the exchange. Never add anything the exchange does not say. Never copy a password, key or secret into the statement; say only that one was given.";

pub(crate) fn item_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["decision", "done", "open", "detail", "rule", "about_person", "nothing"] },
            "subject": { "type": "string" },
            "statement": { "type": "string" },
        },
        "required": ["kind", "subject", "statement"],
    })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// One exchange that waits: the reply's place, the AI that gave it, and
/// the project the turn was in.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Waiting {
    /// The conversation, as the records name it.
    pub conversation: String,
    /// The reply's sequence in it.
    pub seq: u32,
    /// The founding key of the AI that replied.
    pub ai: String,
    /// Where that AI's conversations are recorded.
    #[serde(default)]
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

/// A turn as it is recorded, for the decision to queue it.
pub(crate) struct RecordedTurn<'a> {
    pub role: &'a str,
    pub stopped: bool,
    /// A write of the app's own (a project memory record), not a turn.
    pub own_write: bool,
    pub content: &'a str,
}

/// Does a recorded message put its exchange in the queue? Only a finished
/// reply of an AI does: the person's message waits for its reply, and a
/// reply the person stopped settles nothing.
pub(crate) fn queues(t: &RecordedTurn) -> bool {
    t.role == "assistant" && !t.stopped && !t.own_write && !t.content.trim().is_empty()
}

pub(crate) fn queued(mut queue: Vec<Waiting>, w: Waiting) -> Vec<Waiting> {
    if !queue.iter().any(|q| q.conversation == w.conversation && q.seq == w.seq) {
        queue.push(w);
    }
    queue
}

fn queue_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::profile::root(app)?.join(QUEUE_FILE))
}

fn queue_key(app: &AppHandle) -> Option<[u8; 32]> {
    app.try_state::<std::sync::Arc<crate::commands_holochain::HolochainState>>().and_then(|hc| hc.get().ok().and_then(|m| m.data_key().ok()))
}

/// The queue as its file holds it: sealed with the person's data key, the
/// nonce first. It names conversations, so it is not left readable.
pub(crate) fn seal_queue(key: &[u8; 32], queue: &[Waiting]) -> Result<Vec<u8>, String> {
    let (nonce, cipher) = crate::transcript_crypto::encrypt(key, &serde_json::to_vec(queue).map_err(|e| e.to_string())?)?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&cipher);
    Ok(out)
}

pub(crate) fn open_queue(key: &[u8; 32], raw: &[u8]) -> Vec<Waiting> {
    if raw.len() < 24 {
        return Vec::new();
    }
    crate::transcript_crypto::decrypt(key, &raw[..24], &raw[24..]).ok().and_then(|p| serde_json::from_slice(&p).ok()).unwrap_or_default()
}

/// With the data locked nothing can be read, and nothing waits.
fn read_queue(app: &AppHandle) -> Vec<Waiting> {
    let (Ok(path), Some(key)) = (queue_path(app), queue_key(app)) else { return Vec::new() };
    std::fs::read(path).map(|raw| open_queue(&key, &raw)).unwrap_or_default()
}

fn write_queue(app: &AppHandle, queue: &[Waiting]) {
    let (Ok(path), Some(key)) = (queue_path(app), queue_key(app)) else { return };
    if let Ok(sealed) = seal_queue(&key, queue) {
        if flowsta_hc_lines::files::write_atomic_private(&path, &sealed).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
        }
    }
}

/// Nothing waits to be looked at any more (all memory was deleted).
pub(crate) fn clear_queue(app: &AppHandle) {
    write_queue(app, &[]);
}

/// A reply was recorded: its exchange waits for idle time.
pub(crate) fn recorded(app: &AppHandle, t: &RecordedTurn, w: Waiting) {
    if !queues(t) {
        return;
    }
    // Off means off: nothing waits while keeping is turned off, so nothing
    // from that time is looked at when it is turned on again.
    let off = app
        .try_state::<std::sync::Arc<crate::commands_holochain::HolochainState>>()
        .and_then(|hc| hc.get().ok().and_then(|m| m.data_key().ok()))
        .is_some_and(|key| crate::memory_tidy::tidy_is_off(&crate::memory_rows::read_cache(app, &key, crate::memory_items::SCOPE)));
    if off {
        return;
    }
    write_queue(app, &queued(read_queue(app), w));
    WAKE.notify_one();
}

/// One message of the conversation, as the exchange is cut from it.
pub(crate) struct Line {
    pub seq: u32,
    pub by_person: bool,
    pub at: i64,
    pub text: String,
    /// A reply that was handed what memory holds on the question.
    pub from_memory: bool,
}

/// Whether a message does nothing but ask: every sentence of it asks, by
/// the fixed words memory's search goes by. "What did we decide on
/// delivery? Make it $80 from now." tells something, and does not.
pub(crate) fn only_asks(message: &str) -> bool {
    let mut any = false;
    let mut sentence = String::new();
    let mut all = true;
    let mut close = |s: &mut String, with_mark: bool| {
        let text = s.trim().to_string();
        s.clear();
        if text.chars().any(char::is_alphanumeric) {
            any = true;
            // A sentence that ended on a question mark asks; any other is
            // read by its words alone.
            if !with_mark && !crate::memory_block::asks(&text) {
                all = false;
            }
        }
    };
    let chars: Vec<char> = message.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        match c {
            '?' => close(&mut sentence, true),
            '!' | '\n' => close(&mut sentence, false),
            // A full stop ends a sentence when a space or the end follows
            // ("$6.50" and "v1.2" stay whole).
            '.' if chars.get(i + 1).is_none_or(|n| n.is_whitespace()) => close(&mut sentence, false),
            _ => sentence.push(*c),
        }
    }
    close(&mut sentence, false);
    any && all
}

/// An exchange keeping does not look at: the person only asked, and the
/// reply was handed what memory already holds on it. What such a reply
/// says is memory said back; kept, it would stand beside the item it came
/// from as a second one saying the same (seen 12-29: three questions about
/// one kept decision, three more items).
pub(crate) fn recites(lines: &[Line], reply_seq: u32) -> bool {
    let Some(at) = lines.iter().position(|l| l.seq == reply_seq && !l.by_person) else { return false };
    let Some(person) = at.checked_sub(1).map(|i| &lines[i]).filter(|l| l.by_person) else { return false };
    lines[at].from_memory && only_asks(&person.text)
}

/// Whether what settled an exchange is the AI's answer and nothing of the
/// person's: the person only asked, and the words of the settling quote
/// are not in anything they wrote in that conversation. "What is the
/// boiling point of water?" settles a number, and the number is the AI's
/// (seen 12-29: kept as "The boiling point of water at sea level is 100 C",
/// beside a haiku the AI had been asked for). "Can you make the tune-up
/// $85 from Monday?" asks too, and its figures are the person's own: that
/// one is theirs and is kept. Fixed words, no model.
/// Whether a message asks the AI to make something ("Write a haiku about
/// rain.", "Please draft a reply to them"): it opens, after a "please" or
/// a "can you", on a word for making. What comes back is the AI's piece;
/// whether it holds anything of the person's is read from its words
/// (only_the_ai_said): "Write down that delivery is free over $60" is
/// theirs.
pub(crate) fn asks_for_a_piece(message: &str) -> bool {
    const LEAD: [&str; 9] = ["please", "can", "could", "would", "you", "now", "ok", "okay", "just"];
    const MAKE: [&str; 20] = [
        "write", "draft", "compose", "generate", "suggest", "translate", "summarize", "summarise", "rewrite", "rephrase", "brainstorm", "explain", "describe", "list", "outline", "invent", "imagine", "give",
        "show", "tell",
    ];
    let low = message.to_lowercase();
    let first = low.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).find(|w| !LEAD.contains(w));
    first.is_some_and(|w| MAKE.contains(&w))
}

/// A question about the world and nothing else: it only asks, opens on a
/// question word ("what", "how", "why", "who", "when", "where", "which",
/// "whose") and has no word of the person's own in it ("we", "our", "my",
/// "I", "us", "me"). "How do airlines decide what to charge for cargo?"
/// settles nothing of theirs, whatever the model quoted (a small model
/// quotes the question itself, whose words are all the person's: the
/// memory conversations run, 2026-12-29, kept "The boiling point of water
/// at sea level is 212 F" that way). "How about Thursdays at 4?" and "What
/// if we close at 2?" propose something and are not this; nor is a
/// request ("Can you make the tune-up price $85 from Monday?").
pub(crate) fn asks_about_the_world(message: &str) -> bool {
    const OPENS: [&str; 8] = ["what", "how", "why", "who", "when", "where", "which", "whose"];
    const OWN: [&str; 16] = ["i", "i'm", "i've", "i'd", "i'll", "me", "my", "mine", "we", "we're", "we've", "we'd", "we'll", "our", "ours", "us"];
    const LEAD: [&str; 6] = ["and", "so", "ok", "okay", "but", "well"];
    if !only_asks(message) {
        return false;
    }
    let low = message.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low.split(|c: char| !(c.is_alphabetic() || c == '\'')).filter(|w| !w.is_empty()).collect();
    if words.iter().any(|w| OWN.contains(w)) {
        return false;
    }
    let mut rest = words.iter().skip_while(|w| LEAD.contains(w));
    let first = rest.next().map(|w| w.trim_end_matches("'s"));
    first.is_some_and(|w| OPENS.contains(&w)) && !rest.next().is_some_and(|w| matches!(*w, "about" | "if"))
}

pub(crate) fn only_the_ai_said(quote: &str, person_message: &str, all_the_person_wrote: &[&str]) -> bool {
    // A greeting or a thank-you settles nothing ("You're welcome!" was
    // kept after "thanks, that's all for now"), and neither does a
    // question about the world.
    if crate::memory_prompt::only_courtesy(person_message) || asks_about_the_world(person_message) {
        return true;
    }
    if !only_asks(person_message) && !asks_for_a_piece(person_message) {
        return false;
    }
    const PLAIN: [&str; 40] = [
        "the", "and", "for", "from", "with", "that", "this", "was", "were", "are", "has", "have", "had", "not", "but", "you", "your", "our", "its", "they", "their", "will", "would", "can", "could", "should",
        "what", "when", "where", "which", "who", "why", "how", "does", "did", "into", "onto", "about", "than", "then",
    ];
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| (w.chars().count() >= 3 || w.chars().any(|c| c.is_ascii_digit())) && !PLAIN.contains(w))
            .map(str::to_string)
            .collect()
    };
    let of_quote = words(quote);
    // No quote to go by: the model's verdict stands.
    if of_quote.is_empty() {
        return false;
    }
    let theirs: std::collections::HashSet<String> = all_the_person_wrote.iter().flat_map(|t| words(t)).collect();
    let shared = of_quote.iter().filter(|w| theirs.contains(*w)).count();
    // Fewer than half of the quote's words are words the person used.
    if shared * 2 < of_quote.len() {
        return true;
    }
    // Or the quote holds a figure or a name the person never wrote: the
    // answer itself ("the capital of Australia is Canberra"). A capital
    // letter at the start of a sentence is not a name.
    let mut starts_sentence = true;
    for raw in quote.split_whitespace() {
        let word: String = raw.chars().filter(|c| c.is_alphanumeric()).collect();
        let named = !starts_sentence && word.chars().next().is_some_and(char::is_uppercase);
        let figure = word.chars().any(|c| c.is_ascii_digit());
        starts_sentence = raw.ends_with(['.', '!', '?', ':']);
        if (named || figure) && !word.is_empty() && !theirs.contains(&word.to_lowercase()) {
            return true;
        }
    }
    false
}

fn cut(text: &str, n: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(n).collect()
}

/// The exchange a reply closes, as the measured form shows it: the
/// message before, the person's message and the reply, each cut short.
/// Answers with the text and the person's message (the item points at it).
/// None when the reply does not answer a message of the person.
pub(crate) fn span<'a>(lines: &'a [Line], reply_seq: u32) -> Option<(String, &'a Line)> {
    let at = lines.iter().position(|l| l.seq == reply_seq && !l.by_person)?;
    let person_at = at.checked_sub(1).filter(|i| lines[*i].by_person)?;
    let mut parts: Vec<String> = Vec::new();
    for l in &lines[person_at.saturating_sub(1)..=at] {
        parts.push(format!("{}{}", if l.by_person { "They said: " } else { "AI: " }, cut(&l.text, MESSAGE_CHARS)));
    }
    let text: String = parts.join("\n").chars().take(SPAN_CHARS).collect();
    Some((text, &lines[person_at]))
}

/// The gate's answer: the quote that settles it, or None for "in
/// progress" and for a reply that cannot be read.
pub(crate) fn read_gate(reply: &str) -> Option<String> {
    let (a, b) = (reply.find('{')?, reply.rfind('}')?);
    let v: serde_json::Value = serde_json::from_str(reply.get(a..=b)?).ok()?;
    (v["verdict"].as_str()? == "settled").then(|| v["quote"].as_str().unwrap_or("").trim().to_string())
}

/// What the item form wrote.
#[derive(Debug, PartialEq)]
pub(crate) struct Written {
    pub item_type: ItemType,
    pub subject: String,
    pub statement: String,
}

/// The item the model wrote, or None: kind "nothing", kind "rule" (a rule
/// is only ever offered to the person, never saved by an AI), an empty
/// statement, or a reply that cannot be read.
pub(crate) fn read_item(reply: &str) -> Option<Written> {
    let (a, b) = (reply.find('{')?, reply.rfind('}')?);
    let v: serde_json::Value = serde_json::from_str(reply.get(a..=b)?).ok()?;
    let item_type = match v["kind"].as_str()? {
        "decision" => ItemType::Decision,
        "done" => ItemType::Done,
        "open" => ItemType::Open,
        "detail" => ItemType::Detail,
        "about_person" => ItemType::AboutPerson,
        _ => return None,
    };
    let statement = v["statement"].as_str()?.trim().to_string();
    if statement.is_empty() {
        return None;
    }
    Some(Written { item_type, subject: v["subject"].as_str().unwrap_or("").trim().to_string(), statement })
}

/// What a pass did, or why it did nothing.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub ran: bool,
    pub why_not: Option<String>,
    pub model: Option<String>,
    /// The model that was loaded, when another did the keeping in its
    /// place and it was put back after.
    pub stood_in_for: Option<String>,
    /// Exchanges put to the gate.
    pub looked_at: u32,
    pub settled: u32,
    pub kept: u32,
    /// Settled, but the item form wrote nothing to keep.
    pub nothing: u32,
    /// Not put to a model: the person only asked, and the reply said back
    /// what memory holds.
    pub recited: u32,
    /// Judged settled, and not kept: the person only asked, and what
    /// settled it was the AI's answer.
    pub answered: u32,
    pub left_in_queue: usize,
    /// Each exchange looked at, for a test to read.
    pub exchanges: Vec<serde_json::Value>,
}

fn refuse(mut report: Report, why: &str) -> Report {
    report.why_not = Some(why.to_string());
    report
}

/// One pass over the queue. `force` (dev builds' tests only) runs it now,
/// on whatever model is loaded.
pub(crate) async fn pass(app: &AppHandle, force: bool) -> Report {
    pass_as(app, force, false).await
}

/// `pass`, with `stand_in` (dev builds' tests only): run now, and let a
/// loaded model that may not keep hand the work to one that may, as it
/// does when the person is away.
pub(crate) async fn pass_as(app: &AppHandle, force: bool, stand_in: bool) -> Report {
    let _one = RUNNING.lock().await;
    let queue = read_queue(app);
    let report = Report { left_in_queue: queue.len(), ..Default::default() };
    if queue.is_empty() {
        return refuse(report, "no new exchange waits");
    }
    match run(app, force, stand_in, queue, report.clone()).await {
        Ok(r) => r,
        Err(e) => refuse(report, &e),
    }
}

/// One installed model that may keep, as the choice of a stand-in sees it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Keeper {
    /// How it fits here with the loaded model out of the way: 2 runs
    /// fully fast, 1 runs.
    pub tier: u8,
    /// Right answers on the check's judging part, in its worst run.
    pub judge_right: u32,
    /// Tokens a second measured on this computer.
    pub tps: Option<f64>,
}

/// The model to keep with in place of a loaded one that may not: the one
/// that fits best here, then the better judge, then the faster.
pub(crate) fn choose_keeper(all: &[Keeper]) -> Option<usize> {
    (0..all.len()).filter(|&i| all[i].tier > 0).max_by(|&a, &b| {
        let (a, b) = (&all[a], &all[b]);
        a.tier.cmp(&b.tier).then(a.judge_right.cmp(&b.judge_right)).then(a.tps.partial_cmp(&b.tps).unwrap_or(std::cmp::Ordering::Equal))
    })
}

/// The installed model that should keep in place of the loaded one, when
/// there is one: it passed the check, it runs here, the person has not
/// paused it, and it is not a model for one kind of question only.
async fn keeper_for(app: &AppHandle, loaded: &str) -> Option<String> {
    let paused = crate::router::paused_models(app);
    let fits: Vec<crate::fit::ModelFit> = crate::fit::assess(app)
        .await
        .into_iter()
        .filter(|f| f.name != loaded && !paused.contains(&f.name) && !crate::model_caps::is_specialist(&f.name))
        .filter(|f| !crate::llm::is_model_too_big(f.name.clone()) && !crate::llm::is_model_rejected(f.name.clone()))
        .collect();
    // The check's result belongs to an exact file: one whose hash has
    // not been read yet is read now (nobody is waiting).
    for f in &fits {
        if crate::model_hash::get(app, &f.name).is_none() && crate::local_results::keeps_by_name(&f.name, crate::memory_check::set_version()) {
            let _ = crate::model_hash::ensure(app, &f.name).await;
        }
    }
    let checked: Vec<(String, Keeper)> = fits
        .iter()
        .filter_map(|f| {
            let c = crate::memory_check::stored(app, &f.name).filter(|c| c.may_keep)?;
            Some((f.name.clone(), Keeper { tier: f.fit.tier(), judge_right: c.judge_right, tps: f.measured_tps }))
        })
        .collect();
    let all: Vec<Keeper> = checked.iter().map(|(_, k)| *k).collect();
    choose_keeper(&all).map(|i| checked[i].0.clone())
}

/// May the loaded model be swapped for a stand-in now? Not under a reply
/// or a load, not while a project is open (its session keeps its model),
/// and not while a second model is loaded beside the first (the room is
/// spoken for).
async fn may_swap(app: &AppHandle, llm: &crate::llm::LLMState) -> Result<(), &'static str> {
    if crate::llm::person_turn_in_flight(llm) || llm.first().loading_model.lock().await.is_some() {
        return Err("a reply or a load is under way");
    }
    if app.state::<crate::agent_bridge::AgentBridgeState>().has_open_folder().await {
        return Err("a project is open");
    }
    if llm.seat(crate::llm::SECOND).current_model.lock().await.is_some() {
        return Err("a second model is loaded");
    }
    Ok(())
}

/// Put back the model a stand-in took the place of, unless the person's
/// own turn has changed the model since (their turn decides then).
async fn put_back(app: &AppHandle, llm: &crate::llm::LLMState, stand_in: &str, was: &str, with_vision: bool) {
    let still_ours = llm.first().current_model.lock().await.as_deref() == Some(stand_in);
    if !still_ours || crate::llm::person_turn_in_flight(llm) || llm.first().loading_model.lock().await.is_some() {
        log::info!("[memory keeping] the model was changed while keeping ran: it is left as it is");
        return;
    }
    match crate::llm::load_model(app.clone(), app.state::<crate::llm::LLMState>(), was.to_string(), with_vision, "memory-keeping-done".into()).await {
        Ok(()) => log::info!("[memory keeping] {was} is loaded again"),
        Err(e) => log::warn!("[memory keeping] {was} did not load again ({e}): the next reply loads a model"),
    }
}

async fn run(app: &AppHandle, force: bool, stand_in: bool, queue: Vec<Waiting>, mut report: Report) -> Result<Report, String> {
    let key = app.state::<std::sync::Arc<crate::commands_holochain::HolochainState>>().get()?.data_key()?;
    let scope = crate::memory_items::SCOPE;
    let rows = crate::memory_rows::read_cache(app, &key, scope);
    if crate::memory_tidy::tidy_is_off(&rows) {
        // Off means off: what waited is not looked at later either.
        write_queue(app, &[]);
        report.left_in_queue = 0;
        return Ok(refuse(report, "keeping is turned off"));
    }
    let llm = app.state::<crate::llm::LLMState>();
    let Some(model) = llm.first().current_model.lock().await.clone() else { return Ok(refuse(report, "no model is loaded")) };
    report.model = Some(model.clone());
    // Its hash, when not read yet, is read once the computer is idle.
    if (force || crate::machine::would_run(crate::machine::Work::Heavy)) && crate::model_hash::get(app, &model).is_none() && crate::local_results::keeps_by_name(&model, crate::memory_check::set_version()) {
        let _ = crate::model_hash::ensure(app, &model).await;
    }
    let may_keep = crate::memory_check::stored(app, &model).is_some_and(|c| c.may_keep);
    // A forced pass runs on whatever is loaded; one that tries the
    // stand-in goes by the check as an ordinary pass does.
    if !may_keep && (!force || stand_in) {
        // The loaded model may not keep. With the person away, the best
        // installed model that may takes its place for the pass.
        let Some(keeper) = keeper_for(app, &model).await else {
            return Ok(refuse(report, "the loaded model has not passed the check"));
        };
        if !force && !crate::machine::may_run(crate::machine::Work::Heavy, JOB) {
            return Ok(refuse(report, crate::machine::held_reason(JOB).unwrap_or("the computer is busy")));
        }
        if let Err(why) = may_swap(app, &llm).await {
            crate::machine::done(JOB);
            return Ok(refuse(report, why));
        }
        let with_vision = llm.first().current_mmproj.lock().await.is_some();
        log::info!("[memory keeping] {model} may not keep: {keeper} keeps in its place while the computer is idle");
        if let Err(e) = crate::llm::load_model(app.clone(), app.state::<crate::llm::LLMState>(), keeper.clone(), false, "memory-keeping".into()).await {
            log::warn!("[memory keeping] {keeper} did not load ({e})");
            if llm.first().current_model.lock().await.is_none() && !crate::llm::person_turn_in_flight(&llm) {
                let _ = crate::llm::load_model(app.clone(), app.state::<crate::llm::LLMState>(), model.clone(), with_vision, "memory-keeping-done".into()).await;
            }
            crate::machine::done(JOB);
            return Ok(refuse(report, "the model that may keep did not load"));
        }
        report.model = Some(keeper.clone());
        report.stood_in_for = Some(model.clone());
        let done = look(app, force, &key, &llm, queue, report).await;
        put_back(app, &llm, &keeper, &model, with_vision).await;
        crate::machine::done(JOB);
        return done;
    }
    if !force && !crate::machine::may_run(crate::machine::Work::Heavy, JOB) {
        return Ok(refuse(report, crate::machine::held_reason(JOB).unwrap_or("the computer is busy")));
    }
    let done = look(app, force, &key, &llm, queue, report).await;
    crate::machine::done(JOB);
    done
}

async fn look(app: &AppHandle, force: bool, key: &[u8; 32], llm: &crate::llm::LLMState, queue: Vec<Waiting>, mut report: Report) -> Result<Report, String> {
    report.ran = true;
    let scope = crate::memory_items::SCOPE;
    let private = crate::memory_use::conv_uses(&crate::memory_rows::read_cache(app, key, scope));
    let mut cached = crate::transcript_search::cached_conversations(app)?;
    // A conversation begun since this device's text was last brought level
    // is read in first (one read per AI).
    let mut read: Vec<&str> = Vec::new();
    for w in &queue {
        let k = crate::transcript_search::row_key(app, &w.conversation)?;
        if !w.agent.is_empty() && !read.contains(&w.agent.as_str()) && !cached.iter().any(|c| c.k == k) {
            read.push(&w.agent);
            let _ = crate::transcript_search::read_agent(app, &w.agent).await;
        }
    }
    if !read.is_empty() {
        cached = crate::transcript_search::cached_conversations(app)?;
    }
    let mut waiting: Vec<Waiting> = Vec::new();
    for (at, w) in queue.iter().enumerate() {
        // The person is back: the rest waits.
        if !force && !crate::machine::would_run(crate::machine::Work::Heavy) {
            waiting.extend(queue[at..].iter().cloned());
            break;
        }
        let k = crate::transcript_search::row_key(app, &w.conversation)?;
        // Not in this device's text yet: next time.
        let Some(conv) = cached.iter().find(|c| c.k == k) else {
            waiting.push(w.clone());
            continue;
        };
        if crate::memory_use::is_private(&private, conv.started_at) {
            continue;
        }
        let lines: Vec<Line> = crate::transcript_search::cached_entries(app, &k, 0)?
            .into_iter()
            .filter(|e| e.role == "user" || e.role == "assistant")
            .map(|e| Line { seq: e.seq, by_person: e.role == "user", at: e.at, text: crate::secret_mask::hand_on(&e.content).text, from_memory: e.from_memory })
            .collect();
        let Some((text, person)) = span(&lines, w.seq) else { continue };
        if recites(&lines, w.seq) {
            report.recited += 1;
            report.exchanges.push(serde_json::json!({ "conversation": conv.started_at, "seq": person.seq, "verdict": "recited", "kept": false }));
            continue;
        }
        let passage = Passage { date: crate::memory_block::day(person.at), text };
        let user = crate::memory_check::gate_user(&passage);
        let ask = |system: &'static str, schema: serde_json::Value, temperature: f64, max_tokens: u32| crate::llm::fixed_form_once(llm, system, &user, schema, temperature, max_tokens, None);
        let gate = match ask(crate::memory_check::GATE_SYSTEM, crate::memory_check::schema(Part::Gate), 0.2, 600).await {
            Ok(r) => r,
            Err(e) => {
                // The engine is gone or busy: this one and the rest wait.
                log::info!("[memory keeping] an exchange was not looked at: {e}");
                waiting.extend(queue[at..].iter().cloned());
                break;
            }
        };
        report.looked_at += 1;
        let Some(quote) = read_gate(&gate) else {
            report.exchanges.push(serde_json::json!({ "conversation": conv.started_at, "seq": person.seq, "verdict": "in_progress" }));
            continue;
        };
        // In an ordinary conversation, an answer to a question is the AI's:
        // nothing of the person's was settled by it. (In a project the AI
        // does work and reports it, and that is kept.)
        let theirs: Vec<&str> = lines.iter().filter(|l| l.by_person).map(|l| l.text.as_str()).collect();
        if w.project.is_none() && only_the_ai_said(&quote, &person.text, &theirs) {
            report.answered += 1;
            log::info!("[memory keeping] not kept: the person only asked, and what settled it is the AI's answer");
            report.exchanges.push(serde_json::json!({ "conversation": conv.started_at, "seq": person.seq, "verdict": "answered", "kept": false }));
            continue;
        }
        report.settled += 1;
        let written = match ask(ITEM_SYSTEM, item_schema(), 0.7, 400).await {
            Ok(r) => read_item(&r),
            Err(e) => {
                log::info!("[memory keeping] an item was not written: {e}");
                waiting.extend(queue[at..].iter().cloned());
                break;
            }
        };
        let Some(written) = written else {
            report.nothing += 1;
            report.exchanges.push(serde_json::json!({ "conversation": conv.started_at, "seq": person.seq, "verdict": "settled", "kept": false }));
            continue;
        };
        // An email or web address that only the AI wrote is not kept on
        // its say: a model makes such things up, and memory would then
        // hand the invention back as something known.
        if address_only_the_ai_wrote(&written.statement, lines.iter().filter(|l| l.by_person).map(|l| l.text.as_str())).is_some() {
            report.nothing += 1;
            log::info!("[memory keeping] not kept: the item holds an address the person never wrote in that conversation");
            report.exchanges.push(serde_json::json!({ "conversation": conv.started_at, "seq": person.seq, "verdict": "settled", "kept": false, "why": "address" }));
            continue;
        }
        let by = format!("ai:{}", w.ai);
        let audience = w.project.clone().map(|project| Audience::Project { project });
        let ptr = crate::memory_block::Ptr { c: conv.started_at, s: person.seq, t: person.at, a: 0, b: 0 };
        let kept = keep_as_ai(app, key, &written.statement, written.item_type, Some(ptr), person.at / 1000, &by, audience, "exchange", "settled", Some(quote).filter(|q| !q.is_empty()), Some(&written.subject)).await?;
        if kept.is_some() {
            report.kept += 1;
        }
        report.exchanges.push(serde_json::json!({ "conversation": conv.started_at, "seq": person.seq, "verdict": "settled", "kept": kept.is_some(), "statement": written.statement }));
    }
    // What was queued while this pass ran stays.
    let now_queue = read_queue(app);
    let arrived: Vec<Waiting> = now_queue.into_iter().filter(|q| !queue.iter().any(|w| w == q)).collect();
    waiting.extend(arrived);
    report.left_in_queue = waiting.len();
    write_queue(app, &waiting);
    Ok(report)
}

/// The email and web addresses written in a text, lowercased, without the
/// punctuation around them.
pub(crate) fn addresses_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | ',' | ';')) {
        let w = word.trim_matches(|c: char| matches!(c, '.' | ':' | '!' | '?' | '*' | '_' | '`')).to_lowercase();
        if w.len() < 4 {
            continue;
        }
        let email = w.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.contains('.') && !host.starts_with('.') && !host.contains('@'));
        let web = w.starts_with("http://") || w.starts_with("https://") || w.starts_with("www.");
        if (email || web) && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// An address in a statement the AI wrote that the person wrote nowhere in
/// the conversation: the first such, or None. A web address is compared
/// without its scheme, "www." and a closing slash.
pub(crate) fn address_only_the_ai_wrote<'a>(statement: &str, person_said: impl Iterator<Item = &'a str>) -> Option<String> {
    let bare = |a: &str| a.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.").trim_end_matches('/').to_string();
    let theirs: Vec<String> = person_said.flat_map(addresses_in).map(|a| bare(&a)).collect();
    let said = statement.to_string();
    addresses_in(&said).into_iter().find(|a| !theirs.contains(&bare(a)))
}

/// Keep something as an AI: not confirmed by the person, in the change
/// log with its undo, and looked at by tidying. Answers with the item's
/// id, or None when the same thing from the same place was kept before
/// (and perhaps undone): it is not kept twice.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn keep_as_ai(
    app: &AppHandle,
    key: &[u8; 32],
    text: &str,
    item_type: ItemType,
    ptr: Option<crate::memory_block::Ptr>,
    as_of_ms: i64,
    by: &str,
    audience: Option<Audience>,
    kind: &str,
    why: &str,
    quote: Option<String>,
    subject_words: Option<&str>,
) -> Result<Option<String>, String> {
    let scope = crate::memory_items::SCOPE;
    let have = crate::memory_items::items(&crate::memory_rows::read_cache(app, key, scope));
    // What is kept is kept without its secrets.
    let text = crate::secret_mask::hand_on(text).text;
    let now = now_ms();
    let id = {
        use rand::Rng as _;
        format!("it-{:016x}{:016x}", rand::thread_rng().gen::<u64>(), rand::thread_rng().gen::<u64>())
    };
    // The same words kept from the same place before, or by a tool with
    // no place: once is enough, and an undone keep is not made again.
    let again = have.iter().any(|i| i.row.text.trim() == text.trim() && i.meta.source.ptr.map(|p| (p.c, p.s)) == ptr.map(|p| (p.c, p.s)));
    if again {
        return Ok(None);
    }
    let place = ptr.unwrap_or(crate::memory_block::Ptr { c: 0, s: 0, t: as_of_ms * 1000, a: 0, b: 0 });
    let k = crate::memory_items::Keep { id: id.clone(), text: &text, item_type, ptr: place, as_of: as_of_ms, by, audience, kind, why, quote, subject: None, now };
    let Ok((mut row, change)) = crate::memory_items::keep(&have, k) else { return Ok(None) };
    // The words the writer named the matter with: subjects are made from
    // where an item came from, and may take a name from these.
    if let Some(mut meta) = crate::memory_items::meta_of(&row) {
        if ptr.is_none() {
            meta.source.ptr = None;
        }
        if let Some(words) = subject_words.map(str::trim).filter(|w| !w.is_empty()) {
            meta.more.insert("subject_words".into(), serde_json::Value::String(words.chars().take(60).collect()));
        }
        if let Some(serde_json::Value::Object(o)) = row.structured.as_mut() {
            o.insert("item".into(), serde_json::to_value(&meta).map_err(|e| e.to_string())?);
        }
    }
    let row = crate::memory_subjects::settle(app, key, row).await;
    crate::memory_rows::save_and_cache(app, row).await?;
    crate::memory_items::log_change(app, key, change)?;
    crate::memory_tidying::kept(app, &id);
    Ok(Some(id))
}

/// The AI's own tools in a session (`remember`, `remember_for_project`):
/// what it asks to keep becomes an item, marked as kept by that AI and
/// not confirmed, with an undo in the list of changes. With a project, the
/// item is for turns in that project.
/// `for_itself`: the AI asked to keep it for itself alone, and the step
/// the person sees says "for <AI> only": the item is then for that AI.
pub(crate) async fn keep_by_tool(app: &AppHandle, agent_key: &str, text: &str, project: Option<&str>, for_itself: bool) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("nothing to remember - the text was empty".into());
    }
    let key = app.state::<std::sync::Arc<crate::commands_holochain::HolochainState>>().get()?.data_key()?;
    if crate::memory_tidy::tidy_is_off(&crate::memory_rows::read_cache(app, &key, crate::memory_items::SCOPE)) {
        return Ok("Not kept: the person has turned off keeping by AIs. They can keep it themselves with Remember.".into());
    }
    let founding = crate::commands_holochain::founding_key_for(app, agent_key);
    let by = format!("ai:{founding}");
    let audience = tool_audience(project, for_itself, &founding);
    let for_project = matches!(audience, Some(Audience::Project { .. }));
    let kept = keep_as_ai(app, &key, text, ItemType::Detail, None, now_ms(), &by, audience, "tool", "tool", None, None).await?;
    Ok(match (kept, for_project) {
        (None, _) => "That is already kept.".to_string(),
        (Some(_), true) => "Kept for this project. The person sees it in Memory and can undo it.".to_string(),
        (Some(_), false) if for_itself => "Kept for you alone. The person sees it in Memory and can undo it.".to_string(),
        (Some(_), false) => "Kept. The person sees it in Memory and can undo it.".to_string(),
    })
}

/// Who an item an AI keeps with its tool is for: the open project when it
/// asked for the project, itself alone when it asked for itself, and
/// otherwise all the person's AIs (none said).
pub(crate) fn tool_audience(project: Option<&str>, for_itself: bool, founding: &str) -> Option<Audience> {
    if let Some(p) = project.filter(|p| !p.is_empty()) {
        return Some(Audience::Project { project: p.to_string() });
    }
    for_itself.then(|| Audience::Ai { ai: founding.to_string() })
}

/// The job: after each recorded reply and every ten minutes, look at what
/// waits, when the computer is idle.
pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(120)).await;
        loop {
            let report = pass(&app, false).await;
            if report.ran {
                log::info!("[memory keeping] {} exchange(s) looked at, {} settled, {} kept, {} left", report.looked_at, report.settled, report.kept, report.left_in_queue);
            }
            tokio::select! {
                _ = WAKE.notified() => tokio::time::sleep(std::time::Duration::from_secs(60)).await,
                _ = tokio::time::sleep(std::time::Duration::from_secs(600)) => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_address_only_the_ai_wrote_is_not_kept() {
        use super::{address_only_the_ai_wrote, addresses_in};
        assert_eq!(addresses_in("Write to careers@example.org, or see https://Example.org/jobs."), vec!["careers@example.org", "https://example.org/jobs"]);
        assert!(addresses_in("Meet at 4 pm @ the hall. Version 2.1 is out.").is_empty());
        // The person gave the address: the item may be kept.
        let person = ["my work address is dana@northfield.example, use that one"];
        assert_eq!(address_only_the_ai_wrote("Their work address is dana@northfield.example.", person.iter().copied()), None);
        // The AI supplied one the person never wrote.
        assert_eq!(address_only_the_ai_wrote("Applications go to careers@northfield.example.", person.iter().copied()), Some("careers@northfield.example".to_string()));
        // A web address counts the same way, however it is written.
        let person = ["the page is www.northfield.example/jobs"];
        assert_eq!(address_only_the_ai_wrote("The jobs page is https://northfield.example/jobs/.", person.iter().copied()), None);
        assert!(address_only_the_ai_wrote("See https://northfield.example/apply.", person.iter().copied()).is_some());
        // No address at all: nothing to hold back.
        assert_eq!(address_only_the_ai_wrote("The audit is on 22 January.", person.iter().copied()), None);
    }

    use super::*;

    #[test]
    fn what_an_ai_keeps_for_itself_is_for_that_ai_and_the_project_comes_first() {
        assert_eq!(tool_audience(None, false, "founding-a"), None);
        assert_eq!(tool_audience(None, true, "founding-a"), Some(Audience::Ai { ai: "founding-a".into() }));
        assert_eq!(tool_audience(Some("proj-1"), false, "founding-a"), Some(Audience::Project { project: "proj-1".into() }));
        assert_eq!(tool_audience(Some("proj-1"), true, "founding-a"), Some(Audience::Project { project: "proj-1".into() }));
        assert_eq!(tool_audience(Some(""), true, "founding-a"), Some(Audience::Ai { ai: "founding-a".into() }));
    }

    #[test]
    fn the_stand_in_is_the_keeper_that_fits_best_then_the_better_judge() {
        let k = |tier, judge_right, tps| Keeper { tier, judge_right, tps };
        // One that only partly fits gives way to one that fits, though it judged better.
        assert_eq!(choose_keeper(&[k(1, 20, None), k(2, 16, None)]), Some(1));
        // Both fit: the better judge, then the faster.
        assert_eq!(choose_keeper(&[k(2, 16, Some(60.0)), k(2, 19, Some(20.0))]), Some(1));
        assert_eq!(choose_keeper(&[k(2, 19, Some(20.0)), k(2, 19, Some(60.0))]), Some(1));
        // One that does not fit is no stand-in, and with none there is none.
        assert_eq!(choose_keeper(&[k(0, 20, None)]), None);
        assert_eq!(choose_keeper(&[]), None);
    }

    #[test]
    fn a_question_answered_from_memory_is_not_looked_at() {
        let said = |seq, text: &str| Line { seq, by_person: true, at: 0, text: text.to_string(), from_memory: false };
        let reply = |seq, from_memory| Line { seq, by_person: false, at: 0, text: "The free delivery threshold is $60, from March 9.".to_string(), from_memory };
        // Asked, and answered from memory: recited.
        assert!(recites(&[said(0, "What is the free delivery threshold?"), reply(1, true)], 1));
        assert!(recites(&[said(0, "Remind me, from what order size is delivery free?"), reply(1, true)], 1));
        assert!(recites(&[said(0, "And what do orders under that pay for delivery"), reply(1, true)], 1));
        // The same question with nothing from memory in the reply is the model's to judge.
        assert!(!recites(&[said(0, "What is the free delivery threshold?"), reply(1, false)], 1));
        // A message that also tells something is looked at, whatever the reply was handed.
        assert!(!recites(&[said(0, "What did we decide on delivery? Make it $80 from now."), reply(1, true)], 1));
        assert!(!recites(&[said(0, "We have decided: delivery is free over $60. Is that what you have?"), reply(1, true)], 1));
        assert!(!recites(&[said(0, "Delivery is free over $80 from April."), reply(1, true)], 1));
        // No person's message before the reply, or no such reply: not recited.
        assert!(!recites(&[reply(1, true)], 1));
        assert!(!recites(&[said(0, "What is the threshold?"), reply(1, true)], 3));
    }

    #[test]
    fn an_answer_to_a_question_is_the_ais_and_a_request_with_the_persons_figures_is_theirs() {
        let ai = |quote: &str, message: &str| only_the_ai_said(quote, message, &[message]);
        // General knowledge, and something written for them.
        assert!(ai("100 C (212 F)", "What is the boiling point of water at sea level?"));
        assert!(ai("Soft drops tap the window pane", "Can you write a haiku about rain?"));
        assert!(ai("the capital of Australia is Canberra", "what's the capital of Australia"));
        // A request that carries the person's own figures.
        assert!(!ai("The tune-up price is $85 from Monday", "Can you make the tune-up price $85 from Monday?"));
        assert!(!ai("delivery is free over $60", "Could you note that delivery is free over $60 from March 9?"));
        assert!(!ai("Done. The tune-up price is now $85 from Monday.", "Can you make the tune-up price $85 from Monday?"));
        // The person told something: the model's verdict stands.
        assert!(!ai("Canberra", "We are moving the shop to Canberra in May."));
        assert!(!ai("ok, pear and ginger at $9", "What about the winter special? Let's say pear and ginger at $9."));
        // What they wrote earlier in the conversation counts as theirs.
        assert!(!only_the_ai_said("Hartwell Mills, forty bags", "so which one did we go with?", &["I think Hartwell Mills, forty bags a month.", "so which one did we go with?"]));
        // A piece the AI was asked to make is the AI's; a thing they asked
        // to have written down is theirs.
        assert!(ai("Grey sky holds its breath, the window weeps soft silver tears", "Write a haiku about rain."));
        assert!(ai("Dear team, the kitchen closes early on Friday for cleaning", "Could you please draft a short notice for the staff room"));
        assert!(!ai("Delivery is free over $60 from March 9.", "Write down that delivery is free over $60 from March 9."));
        assert!(!ai("We accept the Hartwell Mills offer.", "Draft a reply to Hartwell Mills saying we accept the offer"));
        assert!(!ai("Grey sky holds its breath", "Yes, go with that one."));
        // No quote: nothing to go by.
        assert!(!ai("", "Is the boiling point of water 100 C"));
        // A question about the world settles nothing, whatever was quoted
        // (a small model quotes the question itself); nor does a thank-you.
        assert!(ai("What is the boiling point of water at sea level?", "What is the boiling point of water at sea level?"));
        assert!(ai("How do airlines decide what to charge for delivering cargo?", "How do airlines decide what to charge for delivering cargo?"));
        assert!(ai("And who sets the threshold for free delivery there?", "And who sets the threshold for free delivery there?"));
        assert!(ai("", "what's the capital of Australia"));
        assert!(ai("You're welcome! Have a great day.", "thanks, that's all for now"));
        for theirs in ["How about Thursdays at 4 for the newsletter?", "What if we close at 2 on Sundays?", "so which one did we go with?", "What is our delivery threshold now?", "Can you make the tune-up price $85 from Monday?", "What greens go with red brick? I want the front green."] {
            assert!(!asks_about_the_world(theirs), "{theirs}");
        }
    }

    #[test]
    fn only_asks_reads_every_sentence() {
        for q in ["What is the threshold?", "what's the fee for orders under $6.50", "Remind me of the opening hours. When do we close on Saturday?", "ok so how does that work", "Tell me what we decided!"] {
            assert!(only_asks(q), "{q}");
        }
        for t in ["The report goes to Priya first.", "What is the threshold? I think it should be higher.", "Thanks. Change it to 8 am.", "", "  ", "?!"] {
            assert!(!only_asks(t), "{t}");
        }
    }

    fn line(seq: u32, by_person: bool, text: &str) -> Line {
        Line { seq, by_person, at: 1_768_896_000_000_000 + i64::from(seq), text: text.to_string(), from_memory: false }
    }

    fn turn<'a>(role: &'a str, stopped: bool, content: &'a str) -> RecordedTurn<'a> {
        RecordedTurn { role, stopped, own_write: false, content }
    }

    #[test]
    fn the_queue_file_is_sealed_and_opens_only_with_the_persons_key() {
        let key = [7u8; 32];
        let queue = vec![Waiting { conversation: "uhCkk-a-conversation".into(), seq: 4, ai: "uhCAk-an-ai".into(), agent: String::new(), project: Some("recipe-book".into()) }];
        let sealed = seal_queue(&key, &queue).unwrap();
        let shown = String::from_utf8_lossy(&sealed);
        assert!(!shown.contains("uhCkk-a-conversation") && !shown.contains("recipe-book"), "the file names no conversation and no project");
        assert_eq!(open_queue(&key, &sealed), queue);
        assert!(open_queue(&[8u8; 32], &sealed).is_empty(), "another key reads nothing");
        assert!(open_queue(&key, b"[]").is_empty(), "a file from before the queue was sealed is not read");
    }

    #[test]
    fn only_a_finished_reply_puts_its_exchange_in_the_queue() {
        assert!(queues(&turn("assistant", false, "Set: free delivery from $60.")));
        assert!(!queues(&turn("user", false, "Make delivery free over $60.")), "the person's message waits for its reply");
        assert!(!queues(&turn("assistant", true, "Set: free deli")), "a stopped reply makes no item");
        assert!(!queues(&turn("assistant", false, "  ")));
        assert!(!queues(&RecordedTurn { role: "assistant", stopped: false, own_write: true, content: "notes" }));
    }

    #[test]
    fn a_session_exchange_is_queued_with_its_project_and_once() {
        let w = Waiting { conversation: "c1".into(), seq: 5, ai: "founding-a".into(), agent: "agent-a".into(), project: Some("proj-1".into()) };
        let q = queued(queued(Vec::new(), w.clone()), w.clone());
        assert_eq!(q, vec![w]);
        let json = serde_json::to_string(&q).unwrap();
        assert!(json.contains("proj-1") && !json.contains("text"), "pointers only");
    }

    #[test]
    fn the_exchange_is_the_message_before_the_persons_message_and_the_reply() {
        let lines = vec![line(0, true, "Hello"), line(1, false, "Hi. What do you need?"), line(2, true, "Make   delivery free\nover $60."), line(3, false, "Set: free delivery from $60.")];
        let (text, person) = span(&lines, 3).unwrap();
        assert_eq!(text, "AI: Hi. What do you need?\nThey said: Make delivery free over $60.\nAI: Set: free delivery from $60.");
        assert_eq!(person.seq, 2);
        // The first exchange of a conversation has no message before it.
        assert_eq!(span(&lines, 1).unwrap().0, "They said: Hello\nAI: Hi. What do you need?");
        // A reply that follows a reply answers no message of the person.
        let two = vec![line(0, false, "a"), line(1, false, "b")];
        assert!(span(&two, 1).is_none());
        assert!(span(&lines, 2).is_none(), "the person's own message is not a reply");
        let long = vec![line(0, true, &"x".repeat(4000)), line(1, false, "ok")];
        assert_eq!(span(&long, 1).unwrap().0.chars().count(), "They said: ".len() + MESSAGE_CHARS + "\nAI: ok".len());
    }

    #[test]
    fn the_gate_passes_only_what_was_settled() {
        assert_eq!(read_gate(" {\"verdict\":\"settled\",\"quote\":\"free delivery from $60\"}"), Some("free delivery from $60".to_string()));
        assert_eq!(read_gate("{\"verdict\":\"in_progress\",\"quote\":\"\"}"), None);
        assert_eq!(read_gate("settled"), None);
    }

    #[test]
    fn kind_nothing_is_dropped_and_a_rule_is_never_saved_as_an_item() {
        let item = |kind: &str| read_item(&format!("{{\"kind\":\"{kind}\",\"subject\":\"Delivery\",\"statement\":\"Delivery is free over $60.\"}}"));
        assert_eq!(item("decision"), Some(Written { item_type: ItemType::Decision, subject: "Delivery".into(), statement: "Delivery is free over $60.".into() }));
        assert_eq!(item("about_person").map(|w| w.item_type), Some(ItemType::AboutPerson));
        assert_eq!(item("nothing"), None);
        assert_eq!(item("rule"), None);
        assert_eq!(read_item("{\"kind\":\"detail\",\"subject\":\"x\",\"statement\":\"  \"}"), None);
    }
}
