//! Everything memory adds to a request, built in one place for every path
//! that sends one: the chat page, the local port (as a persona and for an
//! agent), and project and tools sessions.
//!
//! `block` is the text itself, from what the stores hold; it reads nothing
//! and asks nothing, so the same input always gives the same text.

use crate::memory::MemoryFact;
use crate::memory_rows::MemoryRow;
use crate::transcript_memory::TranscriptEmbedding;

/// The always-given facts stop at this size, counted as the lines are
/// written (about 25 short facts).
pub(crate) const FACTS_BUDGET: usize = 2048;
/// How close a saved note must be to the question to be given.
const NOTE_FLOOR: f32 = 0.25;
const NOTES_AT_MOST: usize = 3;
/// How close an earlier turn or a piece of given knowledge must be, how far
/// under the best one the others may fall, and how many are given. On the
/// embedding model's scale right passages score 0.21 to 0.75 and the best
/// wrong one up to 0.32, so the floor only drops noise and the margin does
/// the separating: first-person turns cluster close together, and without
/// the margin a strong match drags in an unrelated second.
const RECALL_FLOOR: f32 = 0.25;
const RECALL_MARGIN: f32 = 0.12;
const RECALL_AT_MOST: usize = 3;

const NAME_PREDICATES: [&str; 7] = ["name_is", "name", "full_name", "first_name", "goes_by", "has_name", "is_named"];

pub(crate) fn is_name_predicate(predicate: &str) -> bool {
    NAME_PREDICATES.contains(&predicate.trim().to_lowercase().as_str())
}

/// What the stores hold for one turn.
pub(crate) struct Held<'a> {
    pub facts: &'a [MemoryFact],
    /// The rows of the scopes in play, in the order the scopes are given:
    /// the person's, then the AI's.
    pub rows: &'a [MemoryRow],
    /// The rows of the project the turn is in, when it is in one.
    pub project_rows: &'a [MemoryRow],
    /// The AI's index of earlier turns and given knowledge; `None` when the
    /// turn names no AI.
    pub recall: Option<&'a [TranscriptEmbedding]>,
    /// The question, embedded; `None` when there is no question or no
    /// embedding to be had, and then nothing is retrieved.
    pub question_vector: Option<&'a [f32]>,
    /// The open conversation, whose own turns are not "earlier".
    pub conversation: Option<&'a str>,
}

/// What a block carried, for the line under a reply.
#[derive(serde::Serialize, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Counts {
    pub rules: usize,
    pub commands: usize,
    pub locations: usize,
    pub facts: usize,
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    // A vector of another length belongs to another model: no likeness.
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0f64, 0f64, 0f64);
    for (x, y) in a.iter().zip(b) {
        dot += f64::from(*x) * f64::from(*y);
        na += f64::from(*x) * f64::from(*x);
        nb += f64::from(*y) * f64::from(*y);
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom == 0.0 { 0.0 } else { (dot / denom) as f32 }
}

fn by_score<T>(scored: &mut [(T, f32)]) {
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
}

/// The closest entries: over the floor, within the margin of the best.
fn closest<'a>(pool: impl Iterator<Item = &'a TranscriptEmbedding>, question: &[f32]) -> Vec<&'a str> {
    let mut scored: Vec<(&TranscriptEmbedding, f32)> = pool.map(|e| (e, cosine(question, &e.vector))).filter(|(_, s)| *s >= RECALL_FLOOR).collect();
    by_score(&mut scored);
    let Some(best) = scored.first().map(|s| s.1) else { return Vec::new() };
    let floor = RECALL_FLOOR.max(best - RECALL_MARGIN);
    scored.into_iter().filter(|(_, s)| *s >= floor).take(RECALL_AT_MOST).map(|(e, _)| e.text.as_str()).collect()
}

fn listed<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    lines.into_iter().map(|t| format!("- {t}")).collect::<Vec<_>>().join("\n")
}

/// The rules given with every turn stop at this size; over it, pinned rows
/// and then the newest are kept, the person's and the AI's before a
/// project's.
pub(crate) const RULES_BUDGET: usize = 2048;

pub(crate) fn is_rule_kind(kind: &str) -> bool {
    matches!(kind, "rule" | "command" | "location")
}

/// A rule that is given: of a rule kind and not turned off. The person
/// turns a rule off without removing it; the row then says when it ended.
pub(crate) fn is_live_rule(row: &MemoryRow) -> bool {
    is_rule_kind(&row.kind) && row.valid_to.is_none()
}

pub(crate) const RULES_HEADING: &str = "Rules from them, in their words - follow them in every answer:";

/// Rules and the name line as a turn words them, for rules that are not
/// the person's: the made-up person of the memory-reply set
/// (memory_reply_check). A real turn's rules come through `for_turn`.
pub(crate) fn rules_worded_for_made_up(name: &str, rules: &[String]) -> String {
    format!("{RULES_HEADING}\n{}\n{}", listed(rules.iter().map(String::as_str)), name_line(Some(name)))
}

fn layer_text(rows: &[&MemoryRow]) -> String {
    let of = |kind: &str| rows.iter().filter(|r| r.kind == kind).map(|r| r.text.as_str()).collect::<Vec<_>>();
    let mut lines: Vec<String> = Vec::new();
    for (heading, texts) in [
        (RULES_HEADING, of("rule")),
        ("Commands they use here:", of("command")),
        ("Where things are:", of("location")),
    ] {
        if !texts.is_empty() {
            lines.push(heading.to_string());
            lines.push(listed(texts));
        }
    }
    lines.join("\n")
}

pub(crate) const PROJECT_HEADING: &str = "Rules for this project:";

/// How much of a project's rules is put beside the person's prompt.
pub(crate) const RULES_BESIDE_BUDGET: usize = 1200;

/// A project's rules as a note beside the person's prompt in a session.
/// They are in the session's system message too; a small model reads what
/// is beside the question and skims a long system message. Pinned rules
/// first, then the newest, within a budget; given in their own order.
pub(crate) fn rules_beside(project_rows: &[MemoryRow]) -> Option<String> {
    let all: Vec<&MemoryRow> = project_rows.iter().filter(|r| !r.deleted && is_live_rule(r) && !r.text.trim().is_empty()).collect();
    let mut wanted = all.clone();
    wanted.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.updated_at.cmp(&a.updated_at)));
    let mut kept: Vec<&MemoryRow> = Vec::new();
    for r in wanted {
        let mut tried = kept.clone();
        tried.push(r);
        if layer_text(&in_order(&tried, &all)).len() <= RULES_BESIDE_BUDGET {
            kept = tried;
        }
    }
    let text = layer_text(&in_order(&kept, &all));
    (!text.is_empty()).then(|| format!("{PROJECT_HEADING}\n{text}"))
}

/// A project's rows without the rules its instruction files hold too: the
/// session is given those from the file, and nothing twice.
fn not_in_a_file(mut rows: Vec<MemoryRow>, project: Option<&str>) -> Vec<MemoryRow> {
    if let Some(project) = project {
        rows.retain(|r| r.kind != "rule" || !crate::project_told::in_a_file(project, &r.text));
    }
    rows
}

/// The note of a project's rules for a session's prompt, read from this
/// device's copy of the project's rows.
pub(crate) fn project_rules_beside(app: &tauri::AppHandle, project: Option<&str>) -> Option<String> {
    use tauri::Manager;
    let scope = project_scope(project)?;
    let key = app.state::<std::sync::Arc<crate::commands_holochain::HolochainState>>().get().and_then(|m| m.data_key()).ok()?;
    rules_beside(&not_in_a_file(crate::memory_rows::read_cache(app, &key, &scope), project))
}

/// An online turn's record of what was sent, with the lines the person
/// keeps about themselves counted in. A turn that searched nothing still
/// gets a record when such lines went, so the reply can say so.
pub(crate) fn sent_about(given: Option<crate::memory_block::GivenRecord>, online: bool, about: usize, today: &str) -> Option<crate::memory_block::GivenRecord> {
    if !online || about == 0 {
        return given;
    }
    let mut rec = given.unwrap_or_else(|| crate::memory_block::GivenRecord {
        v: 1,
        search: crate::memory_block::SearchReport { ran: false, why_not: None, today: today.to_string(), ..Default::default() },
        mask_version: crate::secret_mask::MASK_VERSION.to_string(),
        cut_version: crate::memory_block::CUT_VERSION.to_string(),
        ..Default::default()
    });
    let sent = rec.more.entry("sent".to_string()).or_insert_with(|| serde_json::json!({ "passages": 0, "lines": 0, "note": false }));
    if let Some(o) = sent.as_object_mut() {
        o.insert("about".into(), serde_json::json!(about));
    }
    Some(rec)
}

/// The rows of `all` that are among `kept`, in the order of `all`.
fn in_order<'a>(kept: &[&'a MemoryRow], all: &[&'a MemoryRow]) -> Vec<&'a MemoryRow> {
    all.iter().copied().filter(|r| kept.iter().any(|k| std::ptr::eq(*k, *r))).collect()
}

/// The rules layer: the person's words, first, on every turn. The rows of
/// the person and the AI, then the rows of the project the turn is in.
fn rules_layer(rows: &[MemoryRow], project_rows: &[MemoryRow]) -> (String, Counts) {
    let mut own: Vec<&MemoryRow> = rows.iter().filter(|r| is_live_rule(r)).collect();
    let mut project: Vec<&MemoryRow> = project_rows.iter().filter(|r| is_live_rule(r)).collect();
    let text_of = |own: &[&MemoryRow], project: &[&MemoryRow]| {
        let (a, b) = (layer_text(own), layer_text(project));
        match (a.is_empty(), b.is_empty()) {
            (_, true) => a,
            (true, false) => format!("{PROJECT_HEADING}\n{b}"),
            (false, false) => format!("{a}\n{PROJECT_HEADING}\n{b}"),
        }
    };
    if text_of(&own, &project).len() > RULES_BUDGET {
        // Which rows stay: pinned, then the newest; the person's and the
        // AI's before the project's. They are still given in their order.
        let mut wanted: Vec<(bool, &MemoryRow)> = Vec::new();
        for (of_project, group) in [(false, &own), (true, &project)] {
            let mut g: Vec<&MemoryRow> = group.to_vec();
            g.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.updated_at.cmp(&a.updated_at)));
            wanted.extend(g.into_iter().map(|r| (of_project, r)));
        }
        let (mut keep_own, mut keep_project): (Vec<&MemoryRow>, Vec<&MemoryRow>) = (Vec::new(), Vec::new());
        for (of_project, r) in wanted {
            let (mut o, mut p) = (keep_own.clone(), keep_project.clone());
            if of_project { p.push(r) } else { o.push(r) }
            let (o, p) = (in_order(&o, &own), in_order(&p, &project));
            if text_of(&o, &p).len() > RULES_BUDGET {
                break;
            }
            keep_own = o;
            keep_project = p;
        }
        own = keep_own;
        project = keep_project;
    }
    let count = |kind: &str| own.iter().chain(project.iter()).filter(|r| r.kind == kind).count();
    let counts = Counts { rules: count("rule"), commands: count("command"), locations: count("location"), facts: 0 };
    (text_of(&own, &project), counts)
}

/// The memory block of a turn: what the stores hold, with any password or
/// key in it hidden. What memory says is said in other conversations than
/// the one a secret was given in.
pub(crate) fn block(held: &Held) -> (String, Counts) {
    let (text, counts) = block_as_held(held);
    (crate::secret_mask::hand_on(&text).text, counts)
}

fn block_as_held(held: &Held) -> (String, Counts) {
    let live: Vec<&MemoryFact> = held.facts.iter().filter(|f| f.valid_to.is_none()).collect();
    let kind = |f: &MemoryFact, k: &str| f.entry_kind == k;

    // Always given: the facts, strongest then newest, until the budget.
    let mut ranked: Vec<&MemoryFact> = live.iter().copied().filter(|f| !kind(f, "note") && !kind(f, "synthesis") && !kind(f, "library")).collect();
    ranked.sort_by(|a, b| b.confidence.partial_cmp(&a.confidence).unwrap_or(std::cmp::Ordering::Equal).then(b.updated_at.cmp(&a.updated_at)));
    let fact_line = |f: &MemoryFact| format!("- {}: {}", f.predicate.replace('_', " "), f.value);
    let mut given: Vec<&MemoryFact> = Vec::new();
    let mut size = 0usize;
    for f in ranked {
        let line = fact_line(f).encode_utf16().count() + 1;
        if !given.is_empty() && size + line > FACTS_BUDGET {
            break;
        }
        given.push(f);
        size += line;
    }
    let name = given.iter().copied().find(|f| is_name_predicate(&f.predicate));
    let others: Vec<&MemoryFact> = given.iter().copied().filter(|f| !name.is_some_and(|n| std::ptr::eq(n, *f))).collect();

    let (rules, mut counts) = rules_layer(held.rows, held.project_rows);
    counts.facts = others.len();
    let name_line = name_line(name.map(|f| f.value.as_str()));
    let mut block = if rules.is_empty() { name_line } else { format!("{rules}\n{name_line}") };
    if let Some(f) = live.iter().find(|f| kind(f, "synthesis")) {
        block.push_str(&format!("\nAbout them, from what they've shared over time (use naturally; never recite): {}", f.value));
    }
    if let Some(f) = live.iter().find(|f| kind(f, "library")) {
        block.push_str(&format!("\nFrom the documents they write and keep in their library (use naturally; never recite): {}", f.value));
    }
    if !others.is_empty() {
        let lines = others.iter().map(|f| fact_line(f)).collect::<Vec<_>>().join("\n");
        block.push_str(&format!("\nThings you've learned about them from past conversations (use naturally where relevant; do not recite this list or claim certainty):\n{lines}"));
    }

    // Retrieved for this question: saved notes, then the AI's own.
    let Some(question) = held.question_vector else { return (block, counts) };
    let mut notes: Vec<(&MemoryFact, f32)> = live
        .iter()
        .copied()
        .filter(|f| kind(f, "note"))
        .filter_map(|f| f.embedding.as_deref().filter(|v| !v.is_empty()).map(|v| (f, cosine(question, v))))
        .filter(|(_, s)| *s >= NOTE_FLOOR)
        .collect();
    by_score(&mut notes);
    if !notes.is_empty() {
        block.push_str(&format!("\nRelevant notes they've saved (use naturally if helpful):\n{}", listed(notes.iter().take(NOTES_AT_MOST).map(|(n, _)| n.value.as_str()))));
    }
    if let Some(recall) = held.recall {
        let authored = closest(recall.iter().filter(|e| e.kind == "authored" && !e.vector.is_empty()), question);
        let earlier = closest(recall.iter().filter(|e| e.kind != "authored" && held.conversation.is_none_or(|c| e.conversation_hash != c)), question);
        if !authored.is_empty() {
            block.push_str(&format!("\nKnowledge this AI has been given (use if relevant):\n{}", listed(authored)));
        }
        if !earlier.is_empty() {
            block.push_str(&format!("\nFrom earlier conversations with this person (use naturally if relevant):\n{}", listed(earlier)));
        }
    }
    (block, counts)
}

/// Which path a turn takes to a model.
#[derive(serde::Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Surface {
    Chat,
    ApiPersona,
    ApiAgent,
    Session,
    ToolsSession,
}

/// One turn, as the path that sends it knows it.
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TurnInput {
    /// The AI's id in the profile; without one nothing of an AI's is given.
    #[serde(default)]
    pub ai_id: Option<String>,
    /// The AI's founding key: its own rules live under it.
    #[serde(default)]
    pub founding_key: Option<String>,
    pub surface: Surface,
    /// The project's identity, on any surface, when the turn is in one.
    #[serde(default)]
    pub project: Option<String>,
    /// The open conversation, when there is one.
    #[serde(default)]
    pub conversation: Option<String>,
    /// The page shows an exchange before this message, though its
    /// conversation may still be being saved (a message sent straight
    /// after the first reply): "remember that" has something to mean.
    #[serde(default)]
    pub has_earlier: bool,
    #[serde(default)]
    pub question: String,
    /// The question already embedded by the sender. Absent with
    /// `embed_here`, the question is embedded here; absent without it,
    /// nothing is retrieved.
    #[serde(default)]
    pub question_vector: Option<Vec<f32>>,
    #[serde(default)]
    pub embed_here: bool,
    /// The window the reply is made in, in tokens, and whether the model
    /// is an online one: they set how much the search block may hold.
    #[serde(default)]
    pub window_tokens: Option<u32>,
    #[serde(default)]
    pub online: bool,
    /// What the turn has left after the system prompt, the history and
    /// the reply's reserve, when the sender has counted it.
    #[serde(default)]
    pub room_tokens: Option<u32>,
    /// The local model file the reply will come from, when the sender
    /// knows it: what was found is sized to how fast that model reads here.
    #[serde(default)]
    pub model: Option<String>,
    /// The person asked memory to look further for this question: what was
    /// found is not held to the wait before the first word.
    #[serde(default)]
    pub further: bool,
    /// The person's question before this one, in the open conversation.
    #[serde(default)]
    pub previous_question: Option<String>,
    /// Did memory give the reply before this one anything it found?
    /// Absent when the sender cannot say; the follow-up rule then does
    /// not apply.
    #[serde(default)]
    pub previous_gave: Option<bool>,
    /// The start of the reply before this one: what "this data" or
    /// "there" may point at.
    #[serde(default)]
    pub previous_reply: Option<String>,
    /// The first sequence of the open conversation that is being sent with
    /// this turn: messages from there on are not "found".
    #[serde(default)]
    pub on_wire_from: Option<u32>,
    /// Build the system part only: no search (the early call of a turn,
    /// made before the model and its window are known).
    #[serde(default)]
    pub skip_search: bool,
    /// What is found rides beside the question whatever the surface (a
    /// session's turn, whose block is added at the port).
    #[serde(default)]
    pub beside: bool,
    /// The person's switch for an online AI, "Share memory with this AI".
    /// Absent or true: shared. It means nothing for a local AI, whose
    /// turns never leave the computer.
    #[serde(default)]
    pub memory_shared: Option<bool>,
}

/// What memory adds to a turn.
#[derive(serde::Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TurnMemory {
    /// Rules, the name line, what is known about the person, and what was
    /// retrieved for the question: the memory part of the system prompt.
    pub system_part: String,
    /// Text placed in the person's turn ahead of the question.
    pub before_question: Option<String>,
    /// Text placed in the person's turn after the question.
    pub after_question: Option<String>,
    pub counts: Counts,
    /// A saved note has no embedding yet (the sender embeds it for the
    /// next turn).
    pub bare_notes: bool,
    /// Knowledge given to the AI has no embedding yet.
    pub bare_knowledge: bool,
    /// What the reply is given, to be recorded with it.
    pub given: Option<crate::memory_block::GivenRecord>,
    /// The passages given, as text, one per exchange in `given` and then
    /// the dated lines. For this turn only, in memory: the reply's
    /// quotations are checked against them and the panel shows them.
    pub given_texts: Vec<String>,
    /// The person said, in fixed words, to keep something: the exchange
    /// before, or this message. The page keeps it once the turn is
    /// recorded; the turn is told so, and the reply can agree.
    pub remember: Option<crate::memory_items::SaidRemember>,
}

/// `Today is YYYY-MM-DD.` for a date.
pub(crate) fn date_line(year: i32, month: u32, day: u32) -> String {
    format!("Today is {year:04}-{month:02}-{day:02}.")
}

/// Today's date where this device is.
#[cfg(unix)]
pub(crate) fn local_date() -> (i32, u32, u32) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as libc::time_t;
    // SAFETY: `localtime_r` writes only into the `tm` it is given.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&now, &mut tm) };
    (tm.tm_year + 1900, (tm.tm_mon + 1) as u32, tm.tm_mday as u32)
}

#[cfg(windows)]
pub(crate) fn local_date() -> (i32, u32, u32) {
    // SAFETY: `GetLocalTime` writes only into the struct it is given.
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    (i32::from(t.wYear), u32::from(t.wMonth), u32::from(t.wDay))
}

/// The scopes whose rules a turn is given, in the order they are given.
pub(crate) fn rule_scopes(founding_key: Option<&str>) -> Vec<String> {
    let mut scopes = vec!["person".to_string()];
    if let Some(k) = founding_key.filter(|k| !k.is_empty()) {
        scopes.push(format!("ai:{k}"));
    }
    scopes
}

fn project_scope(project: Option<&str>) -> Option<String> {
    project.filter(|p| !p.is_empty()).map(|p| format!("project:{p}"))
}

/// The rows of each scope were last asked of the records at these times: a
/// rule saved on another device reaches the cache within a turn or two.
static ROWS_ASKED: std::sync::Mutex<Vec<(String, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());

fn refresh_rows_soon(app: &tauri::AppHandle, scope: &str) {
    {
        let mut asked = ROWS_ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if asked.iter().any(|(s, at)| s == scope && at.elapsed() < std::time::Duration::from_secs(60)) {
            return;
        }
        asked.retain(|(s, _)| s != scope);
        asked.push((scope.to_string(), std::time::Instant::now()));
    }
    let (app, scope) = (app.clone(), scope.to_string());
    tauri::async_runtime::spawn(async move {
        use tauri::Manager;
        let state = app.state::<std::sync::Arc<crate::commands_holochain::HolochainState>>();
        let _ = crate::memory_rows::list_memory_rows(app.clone(), None, scope, state).await;
    });
}

/// What changes when a rule changes: the cached rows of the scopes in
/// play. Two turns with the same answer here were given the same rules.
pub(crate) fn rules_revision(app: &tauri::AppHandle, founding_key: Option<&str>, project: Option<&str>) -> String {
    let mut scopes = rule_scopes(founding_key);
    scopes.extend(project_scope(project));
    scopes
        .iter()
        .map(|scope| {
            let stamp = crate::memory_rows::cache_path(app, scope)
                .and_then(|p| std::fs::metadata(p).ok())
                .map(|m| (m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0)));
            format!("{scope}={stamp:?}")
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Everything memory adds to one turn, on any path. Never fails a turn:
/// with the stores closed it gives the name-unknown line and the date.
pub(crate) async fn for_turn(app: &tauri::AppHandle, input: TurnInput) -> TurnMemory {
    use tauri::Manager;
    let turn_began = std::time::Instant::now();
    // The early call of a turn comes seconds before its search: the list
    // of words the name check needs is made meanwhile.
    crate::transcript_search::words_soon(app);
    let mut turn_took: Vec<(&str, u128)> = Vec::new();
    let key = app.state::<std::sync::Arc<crate::commands_holochain::HolochainState>>().get().and_then(|m| m.data_key()).ok();
    let facts = key.as_ref().and_then(|k| crate::memory::read_facts(app, k).ok()).unwrap_or_default();
    turn_took.push(("facts", turn_began.elapsed().as_millis()));
    let mut rows: Vec<MemoryRow> = Vec::new();
    let mut project_rows: Vec<MemoryRow> = Vec::new();
    if let Some(k) = &key {
        for scope in rule_scopes(input.founding_key.as_deref()) {
            rows.extend(crate::memory_rows::read_cache(app, k, &scope));
            refresh_rows_soon(app, &scope);
        }
        if let Some(scope) = project_scope(input.project.as_deref()) {
            project_rows = not_in_a_file(crate::memory_rows::read_cache(app, k, &scope), input.project.as_deref());
            refresh_rows_soon(app, &scope);
        }
    }
    turn_took.push(("rules", turn_began.elapsed().as_millis()));
    let ai_id = input.ai_id.as_deref().filter(|a| !a.is_empty());
    // Read only while it is still given (see below): on a long history it
    // is the largest read here, and the person waits for it.
    let updated = crate::memory_migrate::update_done(app);
    let recall = match (&key, ai_id) {
        (Some(k), Some(ai)) if !updated => Some(crate::transcript_memory::read_for(app, k, ai).unwrap_or_default()),
        _ => None,
    };
    turn_took.push(("earlier turns", turn_began.elapsed().as_millis()));
    // Once the update's pass has run on this profile, the older stores
    // are no longer given: what an AI had guessed about the person is set
    // aside, the short description of them is retired, and each AI's own
    // list of earlier turns is gone (whole conversations are searched).
    // Their name keeps working, and what they kept about themselves is
    // given as they kept it.
    let (facts, recall) = if updated { (after_update(facts), None) } else { (facts, recall) };
    let about_you = match (&key, updated && shares_memory(input.online, input.memory_shared)) {
        (Some(k), true) => {
            let items = crate::memory_items::items(&crate::memory_rows::read_cache(app, k, crate::memory_items::SCOPE));
            // Only the lines that bear on this question go with it.
            let question = match input.question_vector.clone() {
                Some(v) => Some(v),
                None if input.embed_here && !input.question.trim().is_empty() => crate::inference_memory::embed_for_search(app, &input.question).await.ok(),
                None => None,
            };
            let near: std::collections::HashMap<String, f32> = match question {
                Some(q) => crate::memory_reading::item_vectors(app).into_iter().map(|(id, (_, v))| (id, cosine(&q, &crate::memory_index::numbers(&v)))).collect(),
                None => Default::default(),
            };
            kept_about_them(&items, input.founding_key.as_deref().unwrap_or(""), input.project.as_deref(), input.online, &near, about_them_floor(&input.question))
        }
        _ => Vec::new(),
    };
    turn_took.push(("about them", turn_began.elapsed().as_millis()));
    let asked = !input.question.trim().is_empty();
    let live_note = |f: &&crate::memory::MemoryFact| f.valid_to.is_none() && f.entry_kind == "note";
    let has_notes = facts.iter().filter(live_note).any(|f| f.embedding.as_ref().is_some_and(|v| !v.is_empty()));
    // A turn typed to an AI gets what memory found beside the question; an
    // agent's step still gets it in the system part.
    let beside = input.beside || matches!(input.surface, Surface::Chat | Surface::ApiPersona);
    let question_vector = match (asked && !beside, input.question_vector.clone()) {
        (false, _) => None,
        (true, Some(v)) => Some(v),
        (true, None) if input.embed_here && (has_notes || recall.is_some()) => crate::inference_memory::embed_question(app, &input.question).await,
        (true, None) => None,
    };
    let (text, counts) = block(&Held {
        facts: &facts,
        rows: &rows,
        project_rows: &project_rows,
        recall: recall.as_deref(),
        question_vector: question_vector.as_deref(),
        conversation: input.conversation.as_deref().filter(|c| !c.is_empty()),
    });
    turn_took.push(("system part", turn_began.elapsed().as_millis()));
    let (y, m, d) = local_date();
    let today = date_line(y, m, d);
    // "Remember that", said in fixed words (no model reads it). With no
    // exchange before, there is nothing "that" could mean.
    let remember = crate::memory_items::said_remember(&input.question).filter(|r| *r == crate::memory_items::SaidRemember::This || input.has_earlier || input.conversation.as_deref().is_some_and(|c| !c.is_empty()));
    // A message that states something to keep is not a question about
    // the past: nothing is searched for it.
    let stated = remember == Some(crate::memory_items::SaidRemember::This);
    let (before_question, given, given_texts, after_question) = if beside && asked && !input.skip_search && !stated {
        let (text, mut record, texts, note) = found_beside(app, &input, key.is_some(), &facts, recall.as_deref(), &today).await;
        if let Some(r) = record.as_mut() {
            r.also = crate::memory_block::Also { rules: counts.rules as u32, commands: counts.commands as u32, locations: counts.locations as u32, facts: counts.facts as u32 };
        }
        (text, record, texts, note)
    } else {
        (None, None, Vec::new(), None)
    };
    // What the person keeps about themselves rides in the system part: for
    // an AI that answers elsewhere it left the computer too, and the line
    // under the reply counts it.
    turn_took.push(("search", turn_began.elapsed().as_millis()));
    log::info!("[memory] a turn's memory in {} ms ({})", turn_began.elapsed().as_millis(), turn_took.iter().map(|(w, ms)| format!("{w} by {ms}")).collect::<Vec<_>>().join(", "));
    let given = sent_about(given, input.online, about_you.len(), &today);
    let after_question = match remember {
        None => after_question,
        Some(r) => {
            let told = match r {
                crate::memory_items::SaidRemember::Before => "[The person asked for the exchange before this to be kept in memory. It is being kept, and they are shown a line that says so.]",
                crate::memory_items::SaidRemember::This => "[The person asked for this message to be kept in memory. It is being kept, and they are shown a line that says so.]",
            };
            Some(match after_question {
                Some(note) => format!("{note}\n{told}"),
                None => told.to_string(),
            })
        }
    };
    // "Forget that" and "keep this conversation out of memory", said in
    // fixed words: the app acts on them once the turn is recorded, so the
    // model is told, and does not answer that it cannot.
    let told = match crate::memory_items::said_control(&input.question) {
        Some(crate::memory_items::SaidControl::KeepOut) => Some("[The person asked for this conversation to be kept out of memory. That is being done, and they are shown a line that says so.]"),
        Some(crate::memory_items::SaidControl::OffHere) if replies_use_memory(app) => Some("[The person asked for replies on this computer to stop using memory. The app does that from their next message on, and shows them a line that says so, with Undo. Their conversations are still recorded and kept, and their rules still apply.]"),
        Some(crate::memory_items::SaidControl::OnHere) if !replies_use_memory(app) => Some("[The person asked for replies on this computer to use memory again. The app does that from their next message on, and shows them a line that says so.]"),
        Some(crate::memory_items::SaidControl::Forget) if input.conversation.as_deref().is_some_and(|c| !c.is_empty()) => Some("[The person asked memory to forget what was just said. The app does that, and shows them a line that says what it did. Do not say that you cannot forget.]"),
        _ => None,
    };
    // "Look further", pressed or said after a reply that was given only
    // the closest results: this turn carries everything memory found for
    // the question before it.
    let told = if input.further { Some("[The person asked you to look further for their question before this one. Everything memory found for it is given above this time. Answer that question from it.]") } else { told };
    let after_question = match (after_question, told) {
        (Some(note), Some(told)) => Some(format!("{note}\n{told}")),
        (None, Some(told)) => Some(told.to_string()),
        (note, None) => note,
    };
    TurnMemory {
        // A greeting is not told the date: small models answered "Good
        // morning!" with "Today is ..." (the memory conversations run,
        // 2026-12-29). Every other message is.
        system_part: {
            let date = if only_courtesy(&input.question) { String::new() } else { format!("\n{today}") };
            if about_you.is_empty() { format!("{text}{date}") } else { format!("{text}\n{}{date}", about_them_text(&about_you)) }
        },
        before_question,
        after_question,
        remember,
        counts,
        bare_notes: facts.iter().filter(live_note).any(|f| !f.embedding.as_ref().is_some_and(|v| !v.is_empty())),
        bare_knowledge: recall.as_deref().is_some_and(|r| r.iter().any(|e| e.kind == "authored" && e.source.is_none() && e.vector.is_empty())),
        given,
        given_texts,
    }
}

/// May an AI with this model setting be answered off this computer: an
/// online model, a server the person runs elsewhere, or an automatic
/// choice that may pick an online model.
pub(crate) fn may_answer_elsewhere(model: &str) -> bool {
    let m = model.trim();
    m.starts_with("online:") || m.starts_with("external:") || m == "auto:online-offline" || m == "auto:online"
}

/// Is what memory holds given to this turn's AI? Always for a local AI.
/// For an online one, unless the person turned sharing off for it.
pub(crate) fn shares_memory(online: bool, memory_shared: Option<bool>) -> bool {
    !online || memory_shared != Some(false)
}

/// The facts file after the update: only the person's name is still read
/// from it.
pub(crate) fn after_update(facts: Vec<MemoryFact>) -> Vec<MemoryFact> {
    facts.into_iter().filter(|f| f.valid_to.is_none() && f.entry_kind != "note" && f.entry_kind != "synthesis" && f.entry_kind != "library" && is_name_predicate(&f.predicate)).collect()
}

/// How much of what the person kept about themselves a turn carries.
const ABOUT_THEM_BUDGET: usize = 1500;

/// What the person kept about themselves, for a turn of this AI: current
/// items of the subject "About you" that they stand behind and that bear
/// on the question, the closest first, within the budget. `near` says how
/// alike each item is to the question, by its id; one it does not know
/// (no question, or the item's vector is not made yet) does not go with
/// the turn. A line that is beside every question is used in every answer,
/// asked for or not. The name has its own line and is not repeated.
pub(crate) fn kept_about_them(items: &[crate::memory_items::Item], ai: &str, project: Option<&str>, online: bool, near: &std::collections::HashMap<String, f32>, floor: f32) -> Vec<String> {
    let like = |i: &crate::memory_items::Item| near.get(&i.row.id).copied().unwrap_or(f32::MIN);
    let mut mine: Vec<&crate::memory_items::Item> = items
        .iter()
        .filter(|i| i.meta.subject.as_deref() == Some(crate::memory_subjects::ABOUT_YOU) && i.meta.state == crate::memory_items::ItemState::Current && i.meta.confirmed.is_some() && i.row.id != "mig-name")
        .filter(|i| crate::memory_items::may_use(&i.meta, ai, project, online))
        .filter(|i| like(i) >= floor)
        .collect();
    mine.sort_by(|a, b| like(b).partial_cmp(&like(a)).unwrap_or(std::cmp::Ordering::Equal).then(b.row.updated_at.cmp(&a.row.updated_at)).then(a.row.id.cmp(&b.row.id)));
    let mut out = Vec::new();
    let mut size = 0usize;
    for i in mine {
        let line = crate::secret_mask::hand_on(i.row.text.trim()).text;
        if !out.is_empty() && size + line.len() > ABOUT_THEM_BUDGET {
            break;
        }
        size += line.len() + 3;
        out.push(line);
    }
    out
}

/// When the name is for use. Without it a small model opens reply after
/// reply with the name, because the name is beside every question.
pub(crate) const NAME_USE: &str = "Use their name only to greet them or when they ask what you know about them; do not open replies with it or work it into answers.";

/// How alike a line the person kept about themselves must be to the
/// question to go with it. Read on the memory model with made-up lines,
/// over 55 questions the lines do not bear on (single questions and the
/// turns of four conversations) and 14 they do. A short follow-up ("Make
/// it more formal.", "What is it about, briefly?") sits near everything,
/// up to 0.28, so likeness alone needs a high floor; a question that
/// speaks of the person's own things ("near me", "my company") may be
/// taken at a lower one. With these two, none of the 55 carried a line
/// and 13 of the 14 did.
pub(crate) const ABOUT_THEM_FLOOR: f32 = 0.32;
/// The floor for a question that speaks of their own things.
pub(crate) const ABOUT_THEM_OWN_FLOOR: f32 = 0.20;

/// Does the question speak of the person's own things: "my", "mine",
/// "our", "ours", "myself", or "near me", "for me", "about me", "of me"?
/// Fixed words, no model. "I" and a bare "me" are not enough: "how would I
/// test that" and "give me three tips" ask nothing about the person.
pub(crate) fn speaks_of_their_own(question: &str) -> bool {
    let low = question.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low.split(|c: char| !(c.is_alphabetic() || c == '\'')).filter(|w| !w.is_empty()).collect();
    words.iter().any(|w| matches!(*w, "my" | "mine" | "our" | "ours" | "myself")) || words.windows(2).any(|w| w[1] == "me" && matches!(w[0], "near" | "for" | "about" | "of"))
}

/// Does the question ask what the AI knows about the person: "What do you
/// know about me?", "What do you remember about me?", "Tell me about
/// myself.", "What have I told you about me?", "Who am I?". Fixed words,
/// no model. Every line they kept bears on such a question, and likeness
/// does not say so: on the memory model "What do you know about me?" sits
/// at 0.13 beside a line about their business and 0.36 beside one about
/// where they live.
pub(crate) fn asks_what_is_known_of_them(question: &str) -> bool {
    let low = question.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low.split(|c: char| !(c.is_alphabetic() || c == '\'')).filter(|w| !w.is_empty()).collect();
    let about_me = words.windows(2).any(|w| matches!(w[0], "about" | "of") && matches!(w[1], "me" | "myself"));
    let knowing = words.iter().any(|w| matches!(*w, "know" | "remember" | "recall" | "learned" | "learnt" | "told" | "tell" | "said" | "have" | "kept" | "keep" | "hold"));
    (about_me && knowing) || words == ["who", "am", "i"]
}

/// The floor a question's lines are held to. A question that asks what is
/// known about them is given every line, a vector made for it or not.
pub(crate) fn about_them_floor(question: &str) -> f32 {
    if asks_what_is_known_of_them(question) {
        f32::MIN
    } else if speaks_of_their_own(question) {
        ABOUT_THEM_OWN_FLOOR
    } else {
        ABOUT_THEM_FLOOR
    }
}

/// The line every turn carries about the person's name.
pub(crate) fn name_line(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("Their name is {name}. {NAME_USE}"),
        None => "Their name is unknown. Do not assume or allude to it.".to_string(),
    }
}

/// The name line and the kept lines as a turn words them, for lines that
/// are not the person's: the made-up person of the memory-reply set
/// (memory_reply_check). A real turn's lines come through `for_turn`
/// alone, which decides what an AI may be given.
pub(crate) fn worded_for_made_up(name: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        name_line(Some(name))
    } else {
        format!("{}\n{}", name_line(Some(name)), about_them_text(lines))
    }
}

fn about_them_text(lines: &[String]) -> String {
    format!("About them, kept by them (use naturally where relevant; do not recite this list):\n{}", lines.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"))
}

/// A question short enough to lean on the one before it is also searched
/// together with that one.
pub(crate) fn follow_up_query(previous: Option<&str>, question: &str) -> Option<String> {
    let (prev, q) = (previous.unwrap_or("").trim(), question.trim());
    if prev.is_empty() || q.is_empty() || q.chars().count() > 200 {
        return None;
    }
    Some(format!("{}\n{q}", prev.chars().take(400).collect::<String>()))
}

/// A message with no subject of its own: every word is one a person uses
/// to carry a conversation on ("tell me more please", "why is that?", "go
/// on"). Fixed words, no model. Searched by itself, such a message finds
/// the other times the person typed the same words, whatever those
/// conversations were about: on the search model "tell me more please"
/// sits at 0.77 beside a past "tell me more please" and at 0.27 once it is
/// searched together with the question before it (a report, 2026-12-28:
/// the reply listed four conversations in which the person had said it).
/// A word outside the list, a number or a name makes it a question of
/// its own.
/// A greeting, a thank-you or a goodbye and nothing else ("Good morning!",
/// "thanks, that's all for now"). It asks nothing, so memory is not
/// searched for it: "Good morning!" sat above the related floor beside a
/// past exchange about morning opening hours, and the reply to a thank-you
/// brought up a delivery change nobody had asked about (the memory
/// conversations run, 2026-12-29). Every word must be one of these and one
/// must be the greeting or the thanks itself: "Good morning, what time do
/// we open on Saturdays?" is a question and is searched.
pub(crate) fn only_courtesy(message: &str) -> bool {
    const ANCHOR: [&str; 20] = [
        "hi", "hello", "hey", "hiya", "howdy", "morning", "afternoon", "evening", "night", "goodnight", "thanks", "thank", "cheers", "bye", "goodbye", "welcome", "appreciated", "appreciate", "ta", "greetings",
    ];
    const AROUND: [&str; 49] = [
        "a", "again", "all", "and", "are", "awesome", "back", "cool", "day", "doing", "for", "good", "got", "great", "have", "help", "how", "i", "i'm", "is", "it", "later", "lot", "lovely", "much", "nice", "now", "ok",
        "okay", "well", "perfect", "see", "so", "soon", "that", "that's", "the", "there", "this", "to", "today", "very", "you", "your", "really", "am", "that'll", "be", "everything",
    ];
    let low = message.to_lowercase().replace('\u{2019}', "'");
    if low.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let words: Vec<&str> = low.split(|c: char| !(c.is_alphabetic() || c == '\'')).filter(|w| !w.is_empty()).collect();
    !words.is_empty() && words.len() <= 10 && words.iter().any(|w| ANCHOR.contains(w)) && words.iter().all(|w| ANCHOR.contains(w) || AROUND.contains(w))
}

pub(crate) fn has_no_subject(question: &str) -> bool {
    const CARRY_ON: [&str; 96] = [
        "a", "about", "again", "ahead", "all", "also", "an", "and", "another", "any", "anything", "are", "bit", "but", "can", "carry", "come", "continue", "could", "deeper", "detail", "details", "did",
        "do", "does", "elaborate", "else", "example", "examples", "expand", "explain", "few", "further", "give", "go", "happen", "happened", "happens", "hmm", "how", "i", "in", "interesting", "is", "it",
        "its", "it's", "keep", "little", "longer", "me", "mean", "means", "meant", "more", "much", "next", "no", "not", "of", "oh", "ok", "okay", "on", "one", "please", "really", "right", "say", "see",
        "shorter", "so", "some", "sure", "tell", "than", "thank", "thanks", "that", "that's", "the", "them", "then", "there", "these", "they", "this", "those", "to", "was", "what", "what's", "why",
        "yes", "you", "going",
    ];
    let low = question.to_lowercase().replace('\u{2019}', "'");
    if low.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let mut words = low.split(|c: char| !(c.is_alphabetic() || c == '\'')).filter(|w| !w.is_empty()).peekable();
    words.peek().is_some() && words.all(|w| CARRY_ON.contains(&w))
}

/// Does the message ask for the web in so many words ("please search the
/// web", "can you look it up online")? Fixed phrases, no model. The router
/// reads it as the person's own ask for a search, and memory does not
/// search by these words (a report, 2026-12-29: "please search the web"
/// after a question the device could not answer stayed on the device and
/// was given twelve past exchanges in which a search had been asked for).
pub(crate) fn asks_for_the_web(message: &str) -> bool {
    const ASKS: [&str; 34] = [
        "search the web", "search the internet", "search the net", "search online", "search on the web", "search on the internet", "search on the net", "do a web search", "run a web search", "do an internet search", "web search it", "web search that", "web search this", "search it up", "search for it",
        "search for that", "search for this", "do a search", "look it up", "look that up", "look this up", "look them up", "look online", "look on the web", "check online", "check the web", "check the internet",
        "google it", "google that", "google this", "go online", "use the web", "use the internet", "browse the web",
    ];
    let low = message.to_lowercase();
    let flat = low.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let padded = format!(" {flat} ");
    ASKS.iter().any(|a| padded.contains(&format!(" {a} ")))
}

/// A message that asks for the web and names nothing of its own ("please
/// search the web", "ok look it up online then"): what is to be searched
/// is the question before it.
pub(crate) fn only_asks_for_the_web(message: &str) -> bool {
    const OF_THE_ASK: [&str; 16] = ["search", "web", "internet", "net", "online", "look", "up", "check", "google", "use", "browse", "for", "then", "instead", "just", "try"];
    if !asks_for_the_web(message) {
        return false;
    }
    let low = message.to_lowercase();
    let rest = low.split(|c: char| !(c.is_alphabetic() || c == '\'')).filter(|w| !w.is_empty() && !OF_THE_ASK.contains(w)).collect::<Vec<_>>().join(" ");
    rest.is_empty() || has_no_subject(&rest)
}

/// Does the question point back at the open conversation and at nothing
/// of the person's own? "And who sets the threshold for free delivery
/// there?" after a question about airlines; "Who prepares this data" after
/// an answer that spoke of data. Searched by its own words, such a
/// question finds whatever past exchange shares them (a shop's delivery
/// threshold, at 0.64), and no score tells that apart from a real question
/// about the past (measured 2026-12-29: searched together with the
/// question before it, the wrong exchanges still sat at 0.40 to 0.50 and a
/// right one at 0.37).
/// So fixed words decide, and `follows_the_conversation` uses the answer
/// only when the question before was given nothing.
/// - A word of the person's own or of the past ("we", "my", "remind me",
///   "last week") makes it a question about their past: never this.
/// - "there", unless it only says something exists ("is there", "there is").
/// - "this", "that", "these", "those", "such": when the thing named after
///   it is in the conversation ("this data"), or nothing is named ("who
///   decides that?"). "that oven repair" in a conversation with no oven in
///   it names something of the person's own and is searched as always.
pub(crate) fn points_back(question: &str, conversation: &str) -> bool {
    const OWN: [&str; 30] = [
        "i", "i'm", "i've", "i'd", "i'll", "me", "my", "mine", "we", "we're", "we've", "we'd", "we'll", "our", "ours", "us", "remind", "remember", "recall", "earlier", "previously", "ago", "last", "yesterday", "before", "past",
        "history", "memory", "conversation", "conversations",
    ];
    const POINTER: [&str; 5] = ["this", "that", "these", "those", "such"];
    const EXISTS: [&str; 12] = ["is", "are", "was", "were", "isn't", "aren't", "wasn't", "weren't", "be", "been", "any", "no"];
    // Words that can follow a pointer without naming a thing.
    const NOT_A_THING: &[&str] = &[
        "the", "a", "an", "same", "true", "right", "wrong", "why", "how", "what", "when", "where", "who", "it", "they", "also", "still", "always", "really", "not", "by", "as", "if", "then", "there",
        "is", "are", "was", "were", "be", "does", "do", "did", "can", "could", "will", "would", "should", "might", "may", "has", "have", "had", "mean", "means", "work", "works", "happen", "happens", "happened",
        "change", "changed", "and", "or", "but", "in", "on", "at", "for", "to", "of", "with", "from", "so", "too",
    ];
    let low = question.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()).collect();
    if words.is_empty() || words.iter().any(|w| OWN.contains(w)) {
        return false;
    }
    let said = conversation.to_lowercase();
    let in_conversation = |w: &str| {
        let stem = w.trim_end_matches('s');
        stem.chars().count() >= 3 && said.split(|c: char| !c.is_alphanumeric()).any(|x| x.trim_end_matches('s') == stem)
    };
    words.iter().enumerate().any(|(i, w)| {
        if *w == "there" {
            let exists = |x: Option<&&str>| x.is_some_and(|x| EXISTS.contains(x));
            return !(exists(words.get(i + 1)) || (i > 0 && exists(words.get(i - 1))));
        }
        if !POINTER.contains(w) {
            return false;
        }
        let named: Vec<&&str> = words.iter().skip(i + 1).take(2).take_while(|x| !NOT_A_THING.contains(x)).collect();
        named.is_empty() || named.iter().any(|x| in_conversation(x))
    })
}

/// A follow-up gets what the question it follows got. When the reply
/// before this one was given nothing from memory, the conversation is not
/// about the person's past, and a message that only carries it on ("tell
/// me more") or points back at it ("and who sets that there?") is not
/// searched: its words would find unrelated exchanges that share them.
/// After a greeting the rule does not apply (the first real question
/// follows it), nor when the person asked memory to look further.
pub(crate) fn follows_the_conversation(input: &TurnInput) -> bool {
    let previous = input.previous_question.as_deref().unwrap_or("").trim();
    if input.further || input.previous_gave != Some(false) || previous.is_empty() || only_courtesy(previous) {
        return false;
    }
    let conversation = format!("{previous}\n{}", input.previous_reply.as_deref().unwrap_or(""));
    has_no_subject(&input.question) || only_asks_for_the_web(&input.question) || points_back(&input.question, &conversation)
}

/// Two searches as one: each message once, at its better score, best first.
pub(crate) fn merge_hits(a: Vec<crate::memory_index::Hit>, b: Vec<crate::memory_index::Hit>, at_most: usize) -> Vec<crate::memory_index::Hit> {
    let mut all: Vec<crate::memory_index::Hit> = Vec::new();
    for h in a.into_iter().chain(b) {
        match all.iter_mut().find(|x| x.k == h.k && x.seq == h.seq) {
            Some(x) if h.score > x.score => *x = h,
            Some(_) => {}
            None => all.push(h),
        }
    }
    all.sort_by(|x, y| y.score.partial_cmp(&x.score).unwrap_or(std::cmp::Ordering::Equal));
    all.truncate(at_most);
    all
}

/// The setting's name in this computer's own settings file. It is never
/// synced: the reason to turn it off is how fast this computer is.
const OFF_HERE_KEY: &str = "memoryInRepliesOff";

/// Do replies on this computer look in memory? On unless the person
/// turned it off here. Off changes nothing else: conversations are still
/// recorded, read and kept, what they ask to be remembered is kept, and
/// their rules and what they keep about themselves go with every reply.
pub(crate) fn replies_use_memory(app: &tauri::AppHandle) -> bool {
    use tauri_plugin_store::StoreExt;
    !app.store("settings.json").ok().and_then(|s| s.get(OFF_HERE_KEY)).and_then(|v| v.as_bool()).unwrap_or(false)
}

/// Is using memory in replies on, on this computer?
#[tauri::command]
pub fn memory_in_replies(app: tauri::AppHandle) -> bool {
    replies_use_memory(&app)
}

/// Turn using memory in replies on or off, on this computer only.
#[tauri::command]
pub fn memory_in_replies_set(app: tauri::AppHandle, on: bool) -> Result<(), String> {
    use tauri_plugin_store::StoreExt;
    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    store.set(OFF_HERE_KEY, serde_json::json!(!on));
    store.save().map_err(|e| e.to_string())?;
    log::info!("[memory] replies on this computer {} memory", if on { "use" } else { "no longer use" });
    Ok(())
}

/// How long a question waits for a turn just had here to be read.
const JUST_SAID_WAIT: std::time::Duration = std::time::Duration::from_millis(2_000);

/// What memory found for the question, as the block that goes ahead of it,
/// with the record of what was given, the texts given, and the note that
/// goes after the question (what memory holds to be true now). No block at
/// all when there is nothing to search: a first message is answered as if
/// memory were not there.
async fn found_beside(
    app: &tauri::AppHandle,
    input: &TurnInput,
    stores_open: bool,
    facts: &[crate::memory::MemoryFact],
    recall: Option<&[TranscriptEmbedding]>,
    today: &str,
) -> (Option<String>, Option<crate::memory_block::GivenRecord>, Vec<String>, Option<String>) {
    use crate::memory_block::{self as mb, About, GivenRecord, SearchReport, WhyNot, Wording};
    let wording = Wording::shipped();
    let record = |search: SearchReport| GivenRecord { v: 1, search, mask_version: crate::secret_mask::MASK_VERSION.to_string(), cut_version: mb::CUT_VERSION.to_string(), ..Default::default() };
    let not_run = |why: WhyNot| (Some(mb::did_not_run(why, today, wording)), Some(record(SearchReport { ran: false, why_not: Some(why), today: today.to_string(), ..Default::default() })), Vec::new(), None);
    // The person turned sharing off for this online AI: nothing memory
    // holds goes with the turn (their rules still do, in the system part).
    if !shares_memory(input.online, input.memory_shared) {
        return not_run(WhyNot::SwitchedOffForThisAi);
    }
    if !stores_open {
        return not_run(WhyNot::VaultLocked);
    }
    // A greeting or a thank-you asks nothing: nothing is searched for it
    // and nothing is put beside it.
    if only_courtesy(&input.question) {
        log::info!("[memory] a greeting or a thank-you: not searched");
        return (None, None, Vec::new(), None);
    }
    // A follow-up in a conversation memory had nothing for: not searched.
    if follows_the_conversation(input) {
        log::info!("[memory] a follow-up that points back at a conversation memory gave nothing to: not searched");
        return (None, None, Vec::new(), None);
    }
    // What was said a moment ago in another conversation is found too: the
    // search waits, briefly, for a turn just recorded here to be read.
    let waited = std::time::Instant::now();
    if !crate::memory_reading::settle(JUST_SAID_WAIT).await {
        log::info!("[memory] a turn just had here was not read within {} ms; searched without it", waited.elapsed().as_millis());
    }
    let reading = crate::memory_reading::memory_reading_status();
    let passages = crate::memory_reading::passages(app);
    let notes: Vec<&crate::memory::MemoryFact> = facts.iter().filter(|f| f.valid_to.is_none() && f.entry_kind == "note" && f.embedding.as_ref().is_some_and(|v| !v.is_empty())).collect();
    let knowledge: Vec<&TranscriptEmbedding> = recall.unwrap_or(&[]).iter().filter(|e| e.kind == "authored" && !e.vector.is_empty()).collect();
    if passages == 0 && reading.total == 0 && notes.is_empty() && knowledge.is_empty() {
        return (None, None, Vec::new(), None);
    }
    // Turned off on this computer by the person: said only when there is
    // something memory could have looked through (the check above).
    if !replies_use_memory(app) {
        return not_run(WhyNot::OffOnThisComputer);
    }
    if crate::memory_reading::rebuilding(app) {
        return not_run(WhyNot::IndexRebuilding);
    }
    let question = match &input.question_vector {
        Some(v) => v.clone(),
        None if input.embed_here => match crate::inference_memory::embed_for_search(app, &input.question).await {
            Ok(v) => v,
            Err(why) => return not_run(why),
        },
        // The sender embeds the question itself and could not. When the
        // part that searches is not on this computer, that is the cause to
        // name: it is the one the person can do something about.
        None => return not_run(if crate::inference_memory::search_part_is_here(app) { WhyNot::DidNotStartInTime } else { WhyNot::ComponentMissing }),
    };
    // The open conversation's own messages are already being sent.
    let open_k = input.conversation.as_deref().filter(|c| !c.is_empty()).and_then(|c| crate::transcript_search::row_key(app, c).ok());
    let on_wire_from = input.on_wire_from.unwrap_or(0);
    // What the person decided about conversations and items: who a
    // conversation is for, what is kept out, what was forgotten, and what
    // was limited to other AIs: with the exchange each item came from.
    let memory_rows = {
        use tauri::Manager;
        app.state::<std::sync::Arc<crate::commands_holochain::HolochainState>>().get().and_then(|m| m.data_key()).map(|k| crate::memory_rows::read_cache(app, &k, crate::memory_items::SCOPE)).unwrap_or_default()
    };
    let uses = crate::memory_use::conv_uses(&memory_rows);
    let who = crate::memory_use::Asking { ai: input.founding_key.as_deref().unwrap_or(""), project: input.project.as_deref().filter(|p| !p.is_empty()), online: input.online };
    let held = crate::memory_reading::whole_exchanges(app, &crate::memory_use::held_sources(&crate::memory_items::items(&memory_rows), &who));
    let may_at = |started_at: i64, seq: u32| crate::memory_use::may_give(&uses, &held, started_at, seq, &who);
    let may = |c: &crate::memory_index::Candidate| may_at(c.meta.started_at, c.seq);
    let searched = |c: &crate::memory_index::Candidate| crate::memory_index::searched_by_default(c) && !(open_k.as_deref() == Some(c.k) && c.seq >= on_wire_from);
    let keep = |c: &crate::memory_index::Candidate| searched(c) && may(c) == crate::memory_use::May::Use;
    let at_most = crate::memory_index::FOUND_AT_MOST;
    // How long each part of the search takes is in the log: it is time the
    // person waits before the model is asked anything.
    let begun = std::time::Instant::now();
    let mut took: Vec<(&str, u128)> = Vec::new();
    let mut mark = |what: &'static str| took.push((what, begun.elapsed().as_millis()));
    let mut hits = match crate::memory_reading::search(app, &question, at_most, &keep) {
        Ok(f) => f.hits,
        Err(_) => return not_run(WhyNot::IndexRebuilding),
    };
    // A message with no subject of its own is not searched by itself:
    // what it would find is the same words said elsewhere. It is still
    // searched together with the question before it, below.
    // So is a message that only asks for the web: there the question
    // before it is searched alone, the ask adding nothing to look for.
    let web_only = only_asks_for_the_web(&input.question);
    if has_no_subject(&input.question) || web_only {
        hits.clear();
    }
    let follow_up = if web_only {
        input.previous_question.as_deref().map(str::trim).filter(|p| !p.is_empty()).map(|p| p.chars().take(400).collect::<String>())
    } else {
        follow_up_query(input.previous_question.as_deref(), &input.question)
    };
    let mut followed = false;
    let held_health;
    if let Some(joined) = &follow_up {
        if let Ok(v) = crate::inference_memory::embed_for_search(app, joined).await {
            if let Ok(f) = crate::memory_reading::search(app, &v, at_most, &keep) {
                hits = merge_hits(hits, f.hits, at_most);
                followed = true;
            }
        }
    }
    mark("search");
    // A turn about the person's health is never given to an AI that
    // answers off this computer: found ones stay here, and are counted.
    {
        let (kept, held) = crate::memory_health::hold_back(std::mem::take(&mut hits), input.online);
        hits = kept;
        held_health = held;
    }
    // Conversations that would have been found and that this AI may not
    // use: counted, so the person can be told and can allow it.
    let withheld = {
        let held_back = |c: &crate::memory_index::Candidate| searched(c) && may(c) == crate::memory_use::May::Withheld;
        let mut conversations: Vec<String> = crate::memory_reading::search(app, &question, at_most, &held_back).map(|f| f.hits.into_iter().map(|h| h.k).collect()).unwrap_or_default();
        conversations.sort();
        conversations.dedup();
        if uses.is_empty() { 0 } else { conversations.len() as u32 }
    };
    mark("withheld");
    let (exchanges, mut hidden) = crate::memory_reading::exchanges(app, &hits, input.online, &|started_at, seq| may_at(started_at, seq) == crate::memory_use::May::Use).unwrap_or_default();
    // Two messages found side by side are one exchange, not the same one twice.
    let exchanges = mb::without_repeats(exchanges);
    // What memory holds to be true now on this matter: the note for after
    // the question, and the found exchanges it marks as replaced, which
    // are left out of what is given and recorded as left out.
    mark("texts");
    let stand = crate::memory_state::stand_for(app, &question, &memory_rows, &who);
    // The subjects of what the note was made from came up, together.
    if let Ok(k) = tauri::Manager::state::<std::sync::Arc<crate::commands_holochain::HolochainState>>(app).get().and_then(|m| m.data_key()) {
        crate::memory_subjects::came_up(app, &k, &memory_rows, &stand.note_items);
    }
    let (exchanges, left_out) = {
        let like: Vec<Vec<f32>> = stand.superseded.iter().map(|s| s.like.clone()).collect();
        let alike: std::collections::HashMap<(i64, u32), Vec<Option<f32>>> = hits
            .iter()
            .zip(crate::memory_reading::hits_beside(app, &hits, &like))
            .filter_map(|(h, (started, alike))| started.map(|c| ((c, h.seq), alike)))
            .collect();
        let unknown: Vec<Option<f32>> = Vec::new();
        let mut stay = Vec::new();
        let mut left: Vec<mb::LeftOut> = Vec::new();
        for e in exchanges {
            match crate::memory_state::left_out(&stand, e.conversation, e.hit.seq, e.hit.at, alike.get(&(e.conversation, e.hit.seq)).unwrap_or(&unknown)) {
                Some(item) => left.push(mb::LeftOut { hit: mb::Ptr { c: e.conversation, s: e.hit.seq, t: e.hit.at, a: 0, b: 0 }, score: e.score, item: item.to_string() }),
                None => stay.push(e),
            }
        }
        (stay, left)
    };
    mark("state");
    // Saved notes and knowledge given to this AI, found by the rule they
    // were always found by, as dated lines.
    let mut dated: Vec<String> = Vec::new();
    let mut scored: Vec<(&crate::memory::MemoryFact, f32)> = notes.iter().map(|n| (*n, cosine(&question, n.embedding.as_deref().unwrap_or(&[])))).filter(|(_, s)| *s >= NOTE_FLOOR).collect();
    by_score(&mut scored);
    for (n, _) in scored.into_iter().take(NOTES_AT_MOST) {
        let m = crate::secret_mask::hand_on(&n.value);
        hidden += m.hidden;
        dated.push(mb::dated_line(n.updated_at, "a note they saved", &m.text));
    }
    for text in closest(knowledge.iter().copied(), &question) {
        let at = knowledge.iter().find(|e| e.text == text).map(|e| e.created_at).unwrap_or(0);
        let m = crate::secret_mask::hand_on(text);
        hidden += m.hidden;
        dated.push(mb::dated_line(at, "knowledge they gave this AI", &m.text));
    }
    mark("notes");
    // Names in the question that no conversation mentions. When the
    // keyword index cannot say, nothing is claimed.
    // A message that tells something names things for the first time:
    // that no conversation mentions them is not news.
    let tells = !mb::asks(&input.question);
    let absent = if tells {
        Vec::new()
    } else {
        mb::absent_names(
            &input.question,
            &|name| crate::transcript_search::mentions(app, name).unwrap_or(true),
            &|name| crate::transcript_search::has_close_spelling(app, name).unwrap_or(true),
        )
    };
    mark("names");
    // The turn in hand was recorded a moment ago and is read into the
    // index within seconds: its own messages are not "the rest".
    const IN_HAND: i64 = 2;
    let partial = (reading.total > 0 && (reading.total as i64) - (reading.read as i64) > IN_HAND).then(|| ((reading.read.max(0) * 100) / reading.total) as u8);
    let mut about = About { today: today.to_string(), absent_names: absent.clone(), partial_percent: partial, withheld, replaced_left_out: !left_out.is_empty(), closest_only: false, tells };
    let (count, cap) = mb::budget(input.window_tokens.unwrap_or(4096), input.online);
    // About three characters to a token, to stay inside the room.
    let room = input.room_tokens.map(|t| t as usize * 3);
    // A model on this computer reads all of it before its first word:
    // what is given is held to the wait that reading may add. Before a
    // model's speed has been seen here, the smallest count is given.
    let model = input.model.as_deref().filter(|m| crate::read_speed::is_local_file(m));
    let speed = if input.online || input.further { None } else { model.and_then(|m| crate::read_speed::of(app, m)) };
    let count = if !input.online && !input.further && model.is_some() && speed.is_none() { count.min(crate::read_speed::UNKNOWN_SPEED_AT_MOST) } else { count };
    let held_to_the_wait = speed.is_some() || count < mb::budget(input.window_tokens.unwrap_or(4096), input.online).0;
    let (exchanges, room) = mb::within_wait(exchanges, count, room, speed.map(crate::read_speed::wait_chars), wording);
    let mut b = mb::block_with(&exchanges, &dated, &about, count, cap, room, wording);
    // Fewer given than found, for the wait: the block says so, and that
    // the person can ask to look further (its words are not counted in
    // what the wait allows, so the same exchanges are shown).
    if held_to_the_wait && b.shown > 0 && b.shown < b.found {
        about.closest_only = true;
        b = mb::block_with(&exchanges, &dated, &about, count, cap, room, wording);
    }
    // The closest result's score is in the log: it is what decides whether
    // anything related was found (no words of anyone's are).
    let closest = exchanges.iter().map(|e| e.score).fold(0.0_f32, f32::max);
    log::info!("[memory] searched for the turn in {} ms ({}); {} of {} related given, {} found; closest {closest:.3}", begun.elapsed().as_millis(), took.iter().map(|(w, ms)| format!("{w} by {ms}")).collect::<Vec<_>>().join(", "), b.shown, b.found, exchanges.len());
    // A message that tells something, with nothing related found: there
    // is nothing to say about a search. A note that nothing was found,
    // and that no conversation mentions the names in it, reads as an
    // answer to a question nobody asked (the names are new because the
    // person is saying them for the first time).
    if b.shown == 0 && tells {
        log::info!("[memory] the message tells and nothing related was found: nothing is put beside it");
        return (None, None, Vec::new(), stand.note);
    }
    let read_share = if reading.total > 0 { reading.read as f32 / reading.total as f32 } else { 1.0 };
    let mut rec = record(SearchReport { ran: true, why_not: None, found: b.found, given: b.shown, read_share, absent_names: absent, withheld, follow_up: followed, today: today.to_string(), partial_percent: partial, closest_only: about.closest_only, tells });
    rec.exchanges = b.given;
    rec.lines = b.lines;
    rec.block = mb::fingerprint(&b.text);
    rec.masked = hidden;
    rec.left_out = left_out;
    let mut texts = b.texts;
    if let Some(note) = &stand.note {
        rec.note_items = stand.note_items.clone();
        rec.note = mb::fingerprint(note);
        // A reply that quotes the note quotes what it was given.
        texts.push(note.clone());
    }
    if input.online {
        // What left the computer with this turn, for the line under the reply,
        // and how many found messages stayed here because they are about the person's health.
        rec.more.insert("sent".into(), serde_json::json!({ "passages": rec.exchanges.len(), "lines": rec.lines.len(), "note": stand.note.is_some(), "held": held_health }));
    }
    // Nothing related was found and the search has nothing else to say:
    // a question that is not about the person's past goes to the model
    // with nothing beside it ("What is 12 times 12?" carried about 460
    // characters saying nothing was found, and a small model then answered
    // a follow-up with "no record"). A question that speaks of their own
    // things or of the past keeps the note: it is what has the model say
    // that it searched and found nothing, and not guess.
    // Names no conversation mentions do not hold the note there: "What
    // is the capital of France?" carried "No conversation anywhere
    // mentions: France".
    if rec.exchanges.is_empty() && rec.lines.is_empty() && stand.note.is_none() && rec.search.partial_percent.is_none() && rec.search.withheld == 0 && held_health == 0 && !may_be_about_their_past(&input.question) {
        log::info!("[memory] nothing related, and the question is not about their past: nothing goes beside it");
        rec.block = String::new();
        return (None, Some(rec), Vec::new(), None);
    }
    (Some(b.text), Some(rec), texts, stand.note)
}

/// Could the message be about the person's own things or their past?
/// Fixed words, no model: a word of their own ("we", "our", "my", "us"),
/// a word of the past ("remind", "remember", "last", "earlier", "decided",
/// "ago", ...), or "I" beside a past word ("did I", "I said"). Wide on
/// purpose: it only decides whether the note "nothing related was found"
/// goes beside a question the search found nothing for, and leaving the
/// note out wrongly lets a model guess about a past that is not there.
/// "How do I write a for loop?" and "give me three tips" are not this.
pub(crate) fn may_be_about_their_past(message: &str) -> bool {
    const OWN: &[&str] = &["we", "we're", "we've", "we'd", "we'll", "us", "our", "ours", "my", "mine", "myself", "ourselves"];
    const PAST: &[&str] = &[
        "remind", "remember", "remembered", "recall", "earlier", "previously", "ago", "last", "yesterday", "before", "past", "history", "memory", "memories", "conversation", "conversations", "decided",
        "decision", "agreed", "discussed", "talked", "mentioned", "chose", "chosen", "picked", "noted", "saved", "kept", "again", "already", "still",
    ];
    const WITH_I: &[&str] = &["did", "have", "had", "was", "said", "told", "asked", "wrote", "tell", "say", "ask", "set", "put", "use", "used", "go", "went", "pay", "paid", "order", "ordered", "buy", "bought"];
    let low = message.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low.split(|c: char| !(c.is_alphabetic() || c == '\'')).filter(|w| !w.is_empty()).collect();
    words.iter().any(|w| OWN.contains(w) || PAST.contains(w)) || words.windows(2).any(|w| (w[0] == "i" && WITH_I.contains(&w[1])) || (w[1] == "i" && WITH_I.contains(&w[0])))
}

/// Whether memory has something related to a question. Asked before the
/// model for the turn is chosen: the choice reads it. The search itself is
/// a few tens of milliseconds and reads no model.
#[tauri::command]
pub fn memory_related(app: tauri::AppHandle, question_vector: Vec<f32>) -> bool {
    if question_vector.is_empty() || !replies_use_memory(&app) || crate::memory_reading::rebuilding(&app) {
        return false;
    }
    let keep = |c: &crate::memory_index::Candidate| crate::memory_index::searched_by_default(c);
    crate::memory_reading::search(&app, &question_vector, 1, &keep).map(|f| f.hits.first().is_some_and(|h| h.score >= crate::memory_block::RELATED_FLOOR)).unwrap_or(false)
}

/// The chat page's door to the builder. While the stores are still opening
/// it says so, and the page asks again; a turn sent with a project folder
/// open is in that project.
#[tauri::command]
pub async fn memory_for_turn(app: tauri::AppHandle, mut input: TurnInput) -> Result<TurnMemory, String> {
    use tauri::Manager;
    app.state::<std::sync::Arc<crate::commands_holochain::HolochainState>>().get()?.data_key()?;
    if input.project.is_none() {
        let bridge = app.state::<crate::agent_bridge::AgentBridgeState>();
        if !bridge.is_tools_session().await {
            input.project = bridge.open_folder().await.map(crate::project_identity::project_identity_for).filter(|p| !p.is_empty());
        }
    }
    Ok(for_turn(&app, input).await)
}

/// The memory part of an agent's system message, kept briefly: an agent
/// calls once per step, and the part changes little within a session. A
/// kept part is given again only to the same AI in the same project under
/// the same rules, so a rule saved mid-session is in the next step.
pub(crate) struct KeptPart {
    kept: std::sync::Mutex<Option<(String, String, std::time::Instant)>>,
    for_secs: u64,
}

impl KeptPart {
    pub(crate) const fn new(for_secs: u64) -> Self {
        Self { kept: std::sync::Mutex::new(None), for_secs }
    }
    pub(crate) fn key(ai_id: &str, project: Option<&str>, rules_revision: &str) -> String {
        format!("{ai_id}|{}|{rules_revision}", project.unwrap_or(""))
    }
    pub(crate) fn get(&self, key: &str) -> Option<String> {
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.as_ref().filter(|(k, _, at)| k == key && at.elapsed() < std::time::Duration::from_secs(self.for_secs)).map(|(_, part, _)| part.clone())
    }
    pub(crate) fn put(&self, key: &str, part: &str) {
        *self.kept.lock().unwrap_or_else(|e| e.into_inner()) = Some((key.to_string(), part.to_string(), std::time::Instant::now()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old_fact(id: &str, predicate: &str, value: &str, kind: &str) -> MemoryFact {
        serde_json::from_value(serde_json::json!({
            "id": id, "subject": "user", "predicate": predicate, "value": value, "confidence": 0.9, "valid_from": 1, "source_ai_id": null,
            "owner_scope": "personal", "key_scope": "personal", "entry_kind": kind, "provenance": "extracted", "created_at": 1, "updated_at": 2,
        }))
        .unwrap()
    }

    #[test]
    fn the_sharing_switch_is_for_online_ais_only_and_is_on_unless_turned_off() {
        assert!(shares_memory(true, None));
        assert!(shares_memory(true, Some(true)));
        assert!(!shares_memory(true, Some(false)));
        assert!(shares_memory(false, Some(false)), "a local AI's turns never leave the computer");
    }

    #[test]
    fn after_the_update_the_name_keeps_working_and_nothing_else_of_the_old_facts_is_given() {
        let facts = vec![
            old_fact("f1", "name_is", "Marta", "fact"),
            old_fact("f2", "runs_business", "Crumb & Kettle", "fact"),
            old_fact("f3", "synthesis", "Marta runs a small bakery.", "synthesis"),
            old_fact("f4", "library", "Recipes and letters.", "library"),
            old_fact("f5", "note", "The flour supplier is Mill and Sons.", "note"),
        ];
        let kept = after_update(facts);
        let (text, counts) = block(&Held { facts: &kept, rows: &[], project_rows: &[], recall: None, question_vector: None, conversation: None });
        assert_eq!(text, format!("Their name is Marta. {NAME_USE}"));
        assert_eq!(counts.facts, 0);
        assert!(!text.contains("bakery") && !text.contains("Crumb"), "the portrait and the guessed facts are in no prompt");
    }

    /// Made-up profiles, each with the block the chat page's own builder
    /// gave for it before this module replaced that builder.
    #[derive(serde::Deserialize)]
    struct Profile {
        name: String,
        facts: Vec<MemoryFact>,
        rows: std::collections::HashMap<String, Vec<MemoryRow>>,
        recall: Vec<TranscriptEmbedding>,
        question: Option<String>,
        ai_id: Option<String>,
        founding_key: Option<String>,
        conversation: Option<String>,
        question_vector: Option<Vec<f32>>,
        block: String,
    }

    fn profiles() -> Vec<Profile> {
        serde_json::from_str(include_str!("memory_prompt_profiles.json")).expect("the profiles parse")
    }

    fn block_of(p: &Profile) -> (String, Counts) {
        let mut rows = p.rows.get("person").cloned().unwrap_or_default();
        if let Some(k) = &p.founding_key {
            rows.extend(p.rows.get(&format!("ai:{k}")).cloned().unwrap_or_default());
        }
        let asked = p.question.as_deref().is_some_and(|q| !q.trim().is_empty());
        block(&Held {
            facts: &p.facts,
            rows: &rows,
            project_rows: &[],
            recall: p.ai_id.as_ref().map(|_| p.recall.as_slice()),
            question_vector: if asked { p.question_vector.as_deref() } else { None },
            conversation: p.conversation.as_deref(),
        })
    }

    #[test]
    fn the_block_equals_the_chat_pages_for_every_made_up_profile() {
        let all = profiles();
        assert!(all.len() >= 10);
        for p in &all {
            assert_eq!(block_of(p).0, p.block, "profile: {}", p.name);
        }
    }

    #[test]
    fn the_counts_are_what_the_block_carried() {
        let all = profiles();
        let p = all.iter().find(|p| p.name.starts_with("rules, commands and locations")).unwrap();
        assert_eq!(block_of(p).1, Counts { rules: 3, commands: 1, locations: 1, facts: 4 });
        let p = all.iter().find(|p| p.name.starts_with("nothing known")).unwrap();
        assert_eq!(block_of(p).1, Counts::default());
    }

    fn row(scope: &str, kind: &str, text: &str, updated_at: i64, pinned: bool) -> MemoryRow {
        serde_json::from_value(serde_json::json!({
            "id": format!("{scope}-{updated_at}"), "scope": scope, "kind": kind, "text": text, "as_of": updated_at,
            "saved_by": "person", "provenance": "authored", "pinned": pinned, "deleted": false, "updated_at": updated_at,
        }))
        .expect("a row")
    }

    fn with_rows(rows: &[MemoryRow], project_rows: &[MemoryRow]) -> (String, Counts) {
        block(&Held { facts: &[], rows, project_rows, recall: None, question_vector: None, conversation: None })
    }

    #[test]
    fn the_switch_holds_for_every_ai_that_may_answer_off_this_computer() {
        for model in ["online:gpt-x", "external:llama", "auto:online-offline", "auto:online", " online:gpt-x "] {
            assert!(may_answer_elsewhere(model), "{model}");
            assert!(!shares_memory(may_answer_elsewhere(model), Some(false)), "{model}: switched off, nothing memory holds is given");
            assert!(shares_memory(may_answer_elsewhere(model), None), "{model}: sharing is on until the person turns it off");
        }
        for model in ["auto:offline", "Qwen3.5-4B-Q4_K_M.gguf", ""] {
            assert!(!may_answer_elsewhere(model), "{model}");
            assert!(shares_memory(may_answer_elsewhere(model), Some(false)), "{model}: an AI on this computer is always given its person's memory");
        }
    }

    #[test]
    fn what_the_person_keeps_about_themselves_is_counted_in_what_an_online_turn_sent() {
        // On this computer nothing is "sent": no record is made or changed.
        assert_eq!(sent_about(None, false, 3, "Today is 2026-03-02."), None);
        // Online with nothing kept about them: as it was.
        assert_eq!(sent_about(None, true, 0, "Today is 2026-03-02."), None);
        // Online, no search ran, two kept lines went in the system part: the reply has a record that says so.
        let rec = sent_about(None, true, 2, "Today is 2026-03-02.").unwrap();
        assert_eq!(rec.more["sent"], serde_json::json!({ "passages": 0, "lines": 0, "note": false, "about": 2 }));
        assert!(!rec.search.ran && rec.search.why_not.is_none());
        // Online with a search: its counts stay, and the kept lines are added.
        let mut searched = crate::memory_block::GivenRecord { v: 1, ..Default::default() };
        searched.search.ran = true;
        searched.more.insert("sent".into(), serde_json::json!({ "passages": 4, "lines": 1, "note": true }));
        let rec = sent_about(Some(searched), true, 2, "x").unwrap();
        assert_eq!(rec.more["sent"], serde_json::json!({ "passages": 4, "lines": 1, "note": true, "about": 2 }));
        assert!(rec.search.ran);
    }

    #[test]
    fn a_projects_rules_are_also_a_note_beside_a_sessions_prompt() {
        assert_eq!(rules_beside(&[]), None);
        let rows = vec![row("project:p", "rule", "Deploy with: make ship", 10, false), row("project:p", "command", "make test", 20, false), row("project:p", "note", "A note is not a rule.", 30, false)];
        let note = rules_beside(&rows).unwrap();
        assert!(note.starts_with(PROJECT_HEADING), "{note}");
        assert!(note.contains("Deploy with: make ship") && note.contains("make test") && !note.contains("A note is not a rule."), "{note}");
        // Over the budget: the newest stay, and the note stays within it.
        let many: Vec<MemoryRow> = (0..60).map(|n| row("project:p", "rule", &format!("Rule number {n} says to do a particular thing in a particular way."), n, false)).collect();
        let cut = rules_beside(&many).unwrap();
        assert!(cut.len() <= RULES_BESIDE_BUDGET + PROJECT_HEADING.len() + 1);
        assert!(cut.contains("Rule number 59 ") && !cut.contains("Rule number 0 "), "the newest are kept");
    }

    #[test]
    fn a_rule_turned_off_is_not_given_and_comes_back_when_turned_on() {
        let mut off = row("person", "rule", "Answer in French.", 5, false);
        off.valid_to = Some(6);
        let on = row("person", "rule", "Use metric units.", 4, false);
        let (text, _) = with_rows(&[off.clone(), on.clone()], &[]);
        assert!(text.contains("Use metric units."), "{text}");
        assert!(!text.contains("Answer in French."), "{text}");
        off.valid_to = None;
        let (text, _) = with_rows(&[off, on], &[]);
        assert!(text.contains("Answer in French."), "{text}");
        // The same holds for a project's rules.
        let mut p = row("project:p1", "rule", "Bread only.", 9, false);
        p.valid_to = Some(10);
        let (text, _) = with_rows(&[], &[p]);
        assert!(!text.contains("Bread only."), "{text}");
    }

    #[test]
    fn a_projects_rules_follow_the_persons_under_their_own_heading() {
        let own = [row("person", "rule", "Prices are in dollars.", 1, false)];
        let project = [
            row("project:p1", "location", "The recipes are in recipes/.", 2, false),
            row("project:p1", "rule", "Bread only: no pastry in this project.", 3, false),
            row("project:p1", "command", "Print labels: labels --all", 4, false),
            row("project:p1", "fact", "Started in March.", 5, false),
        ];
        let (text, counts) = with_rows(&own, &project);
        assert_eq!(
            text,
            "Rules from them, in their words - follow them in every answer:\n- Prices are in dollars.\n\
             Rules for this project:\n\
             Rules from them, in their words - follow them in every answer:\n- Bread only: no pastry in this project.\n\
             Commands they use here:\n- Print labels: labels --all\n\
             Where things are:\n- The recipes are in recipes/.\n\
             Their name is unknown. Do not assume or allude to it."
        );
        assert_eq!(counts, Counts { rules: 2, commands: 1, locations: 1, facts: 0 });
        // A project with rules of its own and a person with none.
        let (text, _) = with_rows(&[], &project[1..2]);
        assert!(text.starts_with("Rules for this project:\nRules from them, in their words"), "{text}");
        // No project, or a project with no rules: the block is as it was.
        assert_eq!(with_rows(&own, &[]).0, with_rows(&own, &project[3..]).0);
        assert!(!with_rows(&own, &[]).0.contains("Rules for this project"));
    }

    #[test]
    fn rules_over_the_budget_keep_the_pinned_then_the_newest_and_the_persons_before_a_projects() {
        let long = |n: i64| format!("Rule number {n}: {}", "always weigh the flour before the water goes in. ".repeat(6));
        let mut own: Vec<MemoryRow> = (1..=8).map(|n| row("person", "rule", &long(n), n, false)).collect();
        own[0].pinned = true;
        let project = [row("project:p1", "rule", "Bread only.", 99, false)];
        let (text, counts) = with_rows(&own, &project);
        assert!(text.len() <= RULES_BUDGET + "\nTheir name is unknown. Do not assume or allude to it.".len(), "{} bytes", text.len());
        assert!(text.contains("Rule number 1:"), "the pinned rule stays");
        assert!(text.contains("Rule number 8:"), "the newest stays");
        assert!(!text.contains("Rule number 2:"), "the oldest unpinned goes first");
        assert!(!text.contains("Bread only."), "the person's own come before a project's");
        assert!(counts.rules < 9 && counts.rules >= 2);
        // Kept rules are still given in their own order.
        assert!(text.find("Rule number 1:").unwrap() < text.find("Rule number 8:").unwrap());
        // Under the budget nothing is left out.
        let few = &own[..2];
        assert_eq!(with_rows(few, &project).1.rules, 3);
    }

    #[test]
    fn a_password_in_an_earlier_turn_or_a_note_is_hidden_in_the_block() {
        let all = profiles();
        let mut p = all.into_iter().find(|p| p.name.starts_with("earlier turns")).unwrap();
        p.recall[1].text = "The supplier login: password is Fl0ur&Water99, keep it.".into();
        let (text, _) = block_of(&p);
        assert!(text.contains("- The supplier login: password is [hidden: looks like a password or key], keep it."), "{text}");
        assert!(!text.contains("Fl0ur&Water99"));
    }

    #[test]
    fn a_message_with_no_subject_of_its_own_is_told_from_a_question() {
        for m in ["tell me more please", "Tell me more.", "tell me a little more please", "why is that?", "go on", "and then?", "ok, what else?", "Can you explain that a bit more?", "what does that mean", "really?", "it\u{2019}s interesting, continue"] {
            assert!(has_no_subject(m), "{m}");
        }
        for m in ["Good morning!", "thanks, that's all for now", "Hi there", "Thank you so much, have a great day", "ok thanks", "Good night", "hello, how are you doing today?", "Thanks for your help"] {
            assert!(only_courtesy(m), "{m}");
        }
        for m in ["Good morning, what time do we open on Saturdays?", "thanks, and the morning delivery?", "thanks, and the morning one?", "What did we decide this morning?", "Thanks. Now the price for 12 loaves", "morning shift", "tell me more", "Is it good?", ""] {
            assert!(!only_courtesy(m), "{m}");
        }
        for m in ["Who prepares this data", "and the 700c tubes, who supplies those?", "tell me more about the Japan trip", "why is the sky blue?", "what did we decide on 12 March?", "and Priya?", "", "  ", "?"] {
            assert!(!has_no_subject(m), "{m}");
        }
        // No question of the made-up history set is taken for one.
        let set: serde_json::Value = serde_json::from_str(include_str!("memory_reply_set.json")).unwrap();
        for group in ["questions", "plain", "said", "beside"] {
            for q in set[group].as_array().unwrap() {
                let ask = q["ask"].as_str().unwrap();
                assert!(!has_no_subject(ask), "{ask}");
            }
        }
    }

    #[test]
    fn an_ask_for_the_web_is_read_as_one_and_is_not_searched_by_its_words() {
        for m in ["please search the web", "Search the web.", "can you look it up online?", "ok, google it then", "do a web search please", "just look that up", "Please check online"] {
            assert!(super::asks_for_the_web(m), "{m}");
            assert!(super::only_asks_for_the_web(m), "{m}");
        }
        // It asks for the web and names its own subject: searched as always.
        for m in ["search the web for what we decided about the oven", "look it up online and compare with my notes on Lisbon"] {
            assert!(super::asks_for_the_web(m), "{m}");
            assert!(!super::only_asks_for_the_web(m), "{m}");
        }
        // Talk about the web or about searching is not an ask for it.
        for m in ["how does a web search engine rank pages", "what is the web", "I was searching for my keys", "who invented the internet", "look up at the sky"] {
            assert!(!super::asks_for_the_web(m), "{m}");
        }
        // After a question that was given nothing, the ask is given nothing.
        let turn = |q: &str, gave: Option<bool>| super::TurnInput {
            question: q.into(),
            previous_question: Some("what the connection to cubecl and burn".into()),
            previous_gave: gave,
            previous_reply: Some("I don't have any information connecting them.".into()),
            ..serde_json::from_value(serde_json::json!({ "surface": "chat" })).unwrap()
        };
        assert!(super::follows_the_conversation(&turn("please search the web", Some(false))));
        assert!(!super::follows_the_conversation(&turn("please search the web", Some(true))));
    }

    #[test]
    fn a_follow_up_that_points_back_gets_what_the_question_before_it_got() {
        let cargo = "How do airlines decide what to charge for delivering cargo?\nAirlines price cargo by weight, volume and route.";
        let overshoot = "what is it called when we use more than the world can regenerate\nEarth Overshoot Day. The date is worked out each year from footprint data.";
        let water = "What is the boiling point of water at sea level?\n100 degrees Celsius.";
        for (q, said) in [
            ("And who sets the threshold for free delivery there?", cargo),
            ("Who prepares this data", overshoot),
            ("who decides that?", cargo),
            ("and how do those work", cargo),
            ("Is that the same in Europe?", cargo),
        ] {
            assert!(points_back(q, said), "{q}");
        }
        for (q, said) in [
            ("and who fixed that oven, what did it cost?", water),
            ("tell me about that oven repair", water),
            ("Why is there no chocolate hot cross bun on the Easter menu?", water),
            ("is there a record of the flour order?", water),
            ("And who sets the threshold for free delivery for us there?", cargo),
            ("remind me who sets that", cargo),
            ("what did we decide about this?", cargo),
            ("Which accountant handles the books?", water),
            ("", water),
        ] {
            assert!(!points_back(q, said), "{q}");
        }
        let turn = |question: &str, previous: Option<&str>, gave: Option<bool>| TurnInput {
            question: question.into(),
            previous_question: previous.map(str::to_string),
            previous_reply: Some("Airlines price cargo by weight, volume and route.".into()),
            previous_gave: gave,
            ..serde_json::from_value(serde_json::json!({ "surface": "chat" })).unwrap()
        };
        let there = "And who sets the threshold for free delivery there?";
        let prev = "How do airlines decide what to charge for delivering cargo?";
        assert!(follows_the_conversation(&turn(there, Some(prev), Some(false))));
        assert!(follows_the_conversation(&turn("tell me more please", Some(prev), Some(false))));
        assert!(!follows_the_conversation(&turn(there, Some(prev), Some(true))), "the conversation is about their past");
        assert!(!follows_the_conversation(&turn(there, Some(prev), None)), "the sender could not say");
        assert!(!follows_the_conversation(&turn(there, None, Some(false))), "a first message");
        assert!(!follows_the_conversation(&turn("tell me about that there", Some("Good morning!"), Some(false))), "after a greeting");
        assert!(!follows_the_conversation(&turn("Which flour supplier did we pick?", Some(prev), Some(false))));
        assert!(!follows_the_conversation(&turn("What time does the bakery open on Saturdays?", Some(prev), Some(false))), "a question of its own");
        let mut further = turn(there, Some(prev), Some(false));
        further.further = true;
        assert!(!follows_the_conversation(&further), "they asked memory to look further");
    }

    #[test]
    fn the_nothing_related_note_stays_only_beside_a_message_that_may_be_about_their_past() {
        for m in [
            "Which accountant did we switch to after Bellamy?",
            "What is our delivery threshold?",
            "remind me what the fee is",
            "What did I say about the roster?",
            "did I order the flour",
            "My sister Ana is visiting next week.",
            "what was decided about the Easter menu",
            "Is the newsletter still on Thursdays?",
        ] {
            assert!(may_be_about_their_past(m), "{m}");
        }
        for m in ["What is the capital of France?", "What is 12 times 12?", "any ideas for dinner tonight?", "How do I write a for loop in JavaScript?", "give me three tips for sleeping better", "Write a haiku about rain.", "Why is the sky blue?", "How do airlines decide what to charge for cargo?", ""] {
            assert!(!may_be_about_their_past(m), "{m}");
        }
    }

    #[test]
    fn follow_up_searches_with_the_previous_question() {
        assert_eq!(follow_up_query(Some("What is the free delivery threshold?"), "and when was that?").as_deref(), Some("What is the free delivery threshold?\nand when was that?"));
        assert_eq!(follow_up_query(None, "and when was that?"), None);
        assert_eq!(follow_up_query(Some("  "), "and when was that?"), None);
        assert_eq!(follow_up_query(Some("a question"), &"long ".repeat(50)), None, "a long question stands alone");
        assert_eq!(follow_up_query(Some(&"p".repeat(500)), "why?").unwrap().chars().count(), 400 + 1 + 4);
        let hit = |k: &str, seq: u32, score: f32| crate::memory_index::Hit { k: k.into(), seq, role: 0, score, flags: 0 };
        let merged = merge_hits(vec![hit("a", 1, 0.5), hit("b", 2, 0.4)], vec![hit("b", 2, 0.7), hit("c", 3, 0.45)], 12);
        assert_eq!(merged.iter().map(|h| (h.k.as_str(), h.score)).collect::<Vec<_>>(), vec![("b", 0.7), ("a", 0.5), ("c", 0.45)]);
        assert_eq!(merge_hits(vec![hit("a", 1, 0.5), hit("b", 2, 0.4)], vec![hit("c", 3, 0.45)], 2).len(), 2);
    }

    #[test]
    fn the_date_line_is_the_local_date() {
        assert_eq!(date_line(2026, 3, 9), "Today is 2026-03-09.");
        let (y, m, d) = local_date();
        assert!(y >= 2026 && (1..=12).contains(&m) && (1..=31).contains(&d));
    }

    #[test]
    fn rule_scopes_are_the_persons_then_the_ais() {
        assert_eq!(rule_scopes(None), vec!["person"]);
        assert_eq!(rule_scopes(Some("")), vec!["person"]);
        assert_eq!(rule_scopes(Some("uhCAkF")), vec!["person", "ai:uhCAkF"]);
        assert_eq!(project_scope(Some("p1")).as_deref(), Some("project:p1"));
        assert_eq!(project_scope(Some("")), None);
    }

    #[test]
    fn a_kept_part_is_given_again_only_under_the_same_ai_project_and_rules() {
        let kept = KeptPart::new(120);
        let key = KeptPart::key("ai-1", Some("p1"), "rev-a");
        assert_eq!(kept.get(&key), None);
        kept.put(&key, "the part");
        assert_eq!(kept.get(&key).as_deref(), Some("the part"));
        assert_eq!(kept.get(&KeptPart::key("ai-1", Some("p1"), "rev-b")), None, "a rule edit");
        assert_eq!(kept.get(&KeptPart::key("ai-1", Some("p2"), "rev-a")), None, "another project");
        assert_eq!(kept.get(&KeptPart::key("ai-1", None, "rev-a")), None, "no project");
        assert_eq!(kept.get(&KeptPart::key("ai-2", Some("p1"), "rev-a")), None, "another AI");
        assert_eq!(KeptPart::new(0).get(&key), None);
        let gone = KeptPart::new(0);
        gone.put(&key, "the part");
        assert_eq!(gone.get(&key), None, "kept for no time at all");
    }

    #[test]
    fn a_turn_names_its_path_the_way_the_page_sends_it() {
        let t: TurnInput = serde_json::from_value(serde_json::json!({ "aiId": "ai-1", "foundingKey": "f", "surface": "chat", "question": "hi", "questionVector": [1.0, 0.0] })).unwrap();
        assert_eq!((t.surface, t.question_vector.as_deref(), t.embed_here), (Surface::Chat, Some(&[1.0f32, 0.0][..]), false));
        let t: TurnInput = serde_json::from_value(serde_json::json!({ "surface": "tools-session" })).unwrap();
        assert_eq!((t.surface, t.ai_id, t.question.as_str()), (Surface::ToolsSession, None, ""));
    }

    #[test]
    fn words_the_person_wrote_about_themselves_are_given_to_any_of_their_ais() {
        let (row, _) = crate::memory_items::keep_words("it-w".into(), "Vegetarian since 2019.", 5_000);
        let items = crate::memory_items::items(&[row]);
        let near = |like: f32| std::collections::HashMap::from([("it-w".to_string(), like)]);
        assert_eq!(kept_about_them(&items, "any-ai", None, true, &near(0.4), ABOUT_THEM_FLOOR), vec!["Vegetarian since 2019.".to_string()]);
    }

    #[test]
    fn what_they_kept_about_themselves_goes_only_with_a_question_it_bears_on() {
        let (food, _) = crate::memory_items::keep_words("it-food".into(), "Vegetarian since 2019.", 5_000);
        let (work, _) = crate::memory_items::keep_words("it-work".into(), "Head of operations at Northfield.", 6_000);
        let items = crate::memory_items::items(&[food, work]);
        let near = |food: f32, work: f32| std::collections::HashMap::from([("it-food".to_string(), food), ("it-work".to_string(), work)]);
        let f = ABOUT_THEM_FLOOR;
        // A question about code: neither line goes with it.
        assert!(kept_about_them(&items, "ai", None, false, &near(0.12, 0.14), f).is_empty());
        // Dinner: the food line, not the job.
        assert_eq!(kept_about_them(&items, "ai", None, false, &near(0.34, 0.11), f), vec!["Vegetarian since 2019.".to_string()]);
        // Both bear on it: the closer first.
        assert_eq!(kept_about_them(&items, "ai", None, false, &near(0.35, 0.40), f), vec!["Head of operations at Northfield.".to_string(), "Vegetarian since 2019.".to_string()]);
        // No question to hold them against (or no vector yet): none.
        assert!(kept_about_them(&items, "ai", None, false, &Default::default(), f).is_empty());
        assert_eq!(kept_about_them(&items, "ai", None, false, &near(f, f - 0.01), f).len(), 1);
        // A short follow-up sits near everything: under the floor, nothing.
        assert!(kept_about_them(&items, "ai", None, false, &near(0.27, 0.25), about_them_floor("Make it more formal.")).is_empty());
        // The same likeness for a question about their own things: given.
        assert_eq!(kept_about_them(&items, "ai", None, false, &near(0.27, 0.12), about_them_floor("Recommend a day trip near me.")).len(), 1);
    }

    #[test]
    fn a_question_about_what_is_known_of_them_is_given_every_kept_line() {
        for q in ["What do you know about me?", "What do you remember about me?", "Tell me about myself.", "What have I told you about me?", "Who am I?", "What\u{2019}s everything you have about me?"] {
            assert!(asks_what_is_known_of_them(q), "{q}");
            assert_eq!(about_them_floor(q), f32::MIN, "{q}");
        }
        for q in ["Write a two sentence bio for me.", "Recommend a weekend day trip near me.", "What do you know about Myanmar?", "Tell me about the Roman roads.", "Make it more formal.", "What is this about, briefly?", "Who am I writing to here?", ""] {
            assert!(!asks_what_is_known_of_them(q), "{q}");
        }
        // Lines far from the question, and one with no vector yet, all go.
        let (a, _) = crate::memory_items::keep_words("a".into(), "Runs a bakery.", 5_000);
        let (b, _) = crate::memory_items::keep_words("b".into(), "Vegetarian since 2019.", 6_000);
        let (c, _) = crate::memory_items::keep_words("c".into(), "Lives in Leeds.", 7_000);
        let items = crate::memory_items::items(&[a, b, c]);
        let near: std::collections::HashMap<String, f32> = [("a".to_string(), 0.13), ("b".to_string(), 0.19)].into_iter().collect();
        assert_eq!(kept_about_them(&items, "ai", None, false, &near, about_them_floor("What do you know about me?")).len(), 3);
        assert!(kept_about_them(&items, "ai", None, false, &near, about_them_floor("Recommend a day trip near me.")).is_empty());
    }

    #[test]
    fn a_question_speaks_of_their_own_things_by_fixed_words() {
        for q in ["Help me plan a birthday for my daughter.", "Recommend a weekend day trip near me.", "Write a two sentence bio for me.", "What do you know about me?", "Draft an email introducing our product.", "What\u{2019}s MY best option?"] {
            assert!(speaks_of_their_own(q), "{q}");
        }
        for q in ["How would I test that function?", "Give me three tips for writing a clear email.", "Show me the same with a named function.", "What should I name the test file?", "Why is the sky blue?", "Tell me about Myanmar.", ""] {
            assert!(!speaks_of_their_own(q), "{q}");
        }
    }
}
