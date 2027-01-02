//! Model routing for the Auto modes.
//!
//! A single Rust router that both the in-app chat (via the `route_model`
//! command) and the inference server call, so there's one source of truth and
//! no TS/Rust drift. It resolves an `auto:*` model to a concrete model (a GGUF
//! filename or `online:<id>`) for a given query; callers then run their normal
//! offline/online logic on the resolved value.
//!
//! Step 1 (this): minimal resolver — offline picks an available model; the
//! online+offline mode uses a cheap keyword freshness gate. Later steps add the
//! capability registry, exact VRAM fit, and the bge-small semantic gate.

use serde::Serialize;
use tauri::{AppHandle, Manager};

#[derive(Serialize, Clone)]
pub struct RouteResult {
    /// The concrete model to use: a GGUF filename or `online:<id>`.
    pub model: String,
    /// Short human-readable reason (for logs).
    pub reason: String,
    /// Reasoning budget as a routing output: Some(true) = think (a hard
    /// question on a model whose reasoning can be switched), Some(false) =
    /// answer directly (known easy), None = no verdict (unknown difficulty,
    /// a model with no switch, an agent turn) - the caller keeps its own rule.
    pub think: Option<bool>,
}

/// The previous completed turn, for follow-up stickiness: which side
/// answered, its routing task, the model, and the previous user turn's
/// embedding (for topic-change decay). All optional; absent = no history.
#[derive(Default, Clone)]
pub struct PrevTurn {
    pub side: Option<String>,
    pub task: Option<String>,
    pub model: Option<String>,
    pub vec: Option<Vec<f32>>,
    /// The AI's web switch is off: a question is never read as needing the
    /// live web (no search model), whatever its words say.
    pub web_off: bool,
    /// Memory has something related to this turn's question to give.
    pub memory: bool,
    /// The turn before was a health question kept on the device.
    pub health: bool,
}

/// A short, anaphoric follow-up ("more on that", "why?", "and the second
/// one?", "shorter please") that carries no signal of its own. Such a turn
/// inherits the previous turn's side and task instead of being re-routed
/// from scratch - a live-news thread stays on the search model, a coding
/// thread stays on the coder. Pure; unit-tested.
pub(crate) fn is_followup(query: &str) -> bool {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() || words.len() > 9 {
        return false;
    }
    const CUES: &[&str] = &[
        "more", "why", "how so", "and ", "what about", "that", "it ", "it?", "this",
        "shorter", "longer", "again", "expand", "elaborate", "explain that", "the second",
        "the first", "the other", "those", "them", "same", "also", "go on", "continue",
        "example", "simpler", "in detail", "sure", "yes", "ok", "please",
    ];
    let padded = format!(" {q} ");
    CUES.iter().any(|c| padded.contains(&format!(" {}", c.trim_end())) || q.starts_with(c.trim()))
}

/// Topic-change decay: the follow-up must still sit near the previous user
/// turn (cosine of the two query embeddings). Without a previous vector the
/// wording alone decides.
/// EmbeddingGemma: real follow-ups 0.21-0.45 vs unrelated pairs 0.14-0.23
/// (2026-10-12 matrix, 12 pairs - small; verify live). bge sat at 0.45.
const FOLLOWUP_TOPIC_MIN: f32 = 0.20;

/// The think verdict for a routing decision. Pure; unit-tested.
fn think_for(difficulty: &str, capable: bool, agent: bool) -> Option<bool> {
    if agent || !capable {
        return None;
    }
    match difficulty {
        "hard" => Some(true),
        "easy" => Some(false),
        _ => None,
    }
}

// The embedding model and its query prefix live in embedding_model.rs (one home).
pub(crate) use crate::embedding_model::{FILE as EMBED_MODEL, QUERY_PREFIX as QUERY_INSTRUCTION};

/// Every embed the router makes goes through here. A wedged embed server
/// (up but never healthy) used to cost each call a 30 s wait inside
/// ensure_embedding_server - on every routed turn, and thousands of times
/// in the matrix's routing leg (the Windows beta.16 "stuck" report). Now:
/// a 15 s ceiling per call, and after a failure or timeout embedding is
/// treated as unavailable for a minute (the gates fall back to keywords
/// and the fail-safe, exactly as with no embedding model) before it is
/// tried again.
static EMBED_BROKEN_UNTIL: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
const EMBED_CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const EMBED_RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

/// Milliseconds spent embedding through embed_guarded (the matrix's routing
/// leg reports it per 100 decisions).
pub(crate) static EMBED_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Embedding pauses (a failure or a slow answer: keywords only for a
/// minute) counted since the last reset - the matrix's routing leg.
pub(crate) static EMBED_PAUSES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

async fn embed_guarded(app: &AppHandle, texts: Vec<String>) -> Result<Vec<Vec<f32>>, String> {
    let t0 = std::time::Instant::now();
    let r = embed_guarded_inner(app, texts).await;
    EMBED_MS.fetch_add(t0.elapsed().as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
    r
}

/// Said once per app run: the memory model is simply not installed. Every
/// routing decision asks for it (two warnings per decision filled a
/// 500-line diagnostics tail with 1,224 matrix decisions), and "failure"
/// was the wrong word for a file that is not there.
static EMBED_NOT_INSTALLED_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn embed_model_installed(app: &AppHandle) -> bool {
    crate::llm::get_models_dir(app).map(|d| d.join(EMBED_MODEL).is_file()).unwrap_or(true)
}

async fn embed_guarded_inner(app: &AppHandle, texts: Vec<String>) -> Result<Vec<Vec<f32>>, String> {
    if !embed_model_installed(app) {
        if !EMBED_NOT_INSTALLED_SAID.swap(true, std::sync::atomic::Ordering::SeqCst) {
            log::info!("[router] the memory model is not installed - freshness and health checks use keywords only (Settings › Components adds it)");
        }
        return Err("memory model not installed".into());
    }
    if let Ok(g) = EMBED_BROKEN_UNTIL.lock() {
        if let Some(until) = *g {
            if std::time::Instant::now() < until {
                return Err("embedding paused after a failure (retrying in under a minute)".into());
            }
        }
    }
    let state = app.state::<crate::llm::LLMState>();
    let result = match tokio::time::timeout(
        EMBED_CALL_TIMEOUT,
        crate::llm::embed_texts(app.clone(), state, texts, EMBED_MODEL.to_string()),
    )
    .await
    {
        Ok(r) => r,
        Err(_) => Err(format!("embedding took longer than {} s", EMBED_CALL_TIMEOUT.as_secs())),
    };
    if let Err(e) = &result {
        log::warn!("[router] embedding unavailable: {e} - keyword gates only for the next minute");
        EMBED_PAUSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut g) = EMBED_BROKEN_UNTIL.lock() {
            *g = Some(std::time::Instant::now() + EMBED_RETRY_AFTER);
        }
    }
    result
}

/// How much better (on the 0–9 task scale) a candidate must be than the loaded
/// model to justify a reload. Generous so near-equal models don't thrash; small
/// enough that a real coder (coding 9) beats a general model (coding 6) on code.
pub(crate) const SWITCH_MARGIN: u8 = 2;

/// The one online dial ("How much goes online", Settings > Routing):
/// `frontier` (default - ordinary questions go to the Everyday online
/// model, the device answers only when it is as good) | `balanced` (the
/// device answers when it is nearly as good) | `local` (online only for
/// live-web needs, hard questions stay home). The pre-0.7.0 "eagerness"
/// values map onto it so old callers and stored settings keep working.
/// Returns "" for an unknown/absent value (the caller falls back to the
/// store, then to frontier).
pub(crate) fn normalize_share(s: &str) -> &'static str {
    match s.trim().to_lowercase().as_str() {
        "frontier" | "freshness" => "frontier",
        "local" | "privacy" => "local",
        "balanced" => "balanced",
        "hard" => "hard",
        _ => "",
    }
}

/// The dial position "Hard questions only": online for a hard question
/// and for the live web, everything else on the person's own hardware
/// (this computer or their server). For someone whose own hardware is
/// good enough for everyday questions.
fn own_hardware_for_everyday(share: &str) -> bool {
    share == "hard"
}

/// Freshness threshold (max cosine vs the reference phrases) per dial
/// position, on EmbeddingGemma's scale (2026-10-17; the old bars were
/// bge-small's and caught 4 in 10 live questions). The contrast margin
/// does most of the separating; the bar keeps faint matches home. Measured
/// with the fresh-bench tool - held-out set B: frontier and balanced
/// 55/60 live caught, 3/60 ordinary sent online; local-first 50/60, 3/60.
fn threshold_for(share: &str) -> f32 {
    match share {
        "local" => 0.44,
        "frontier" => 0.30,
        _ => 0.32, // balanced
    }
}

/// Does the device take an easy question instead of the Everyday online
/// model? Frontier-first: only when the model that would answer here is
/// genuinely BETTER on this task (the rule: replace online where offline
/// is genuinely better). Balanced: when it is as good. Local-first never
/// decides on capability (freshness alone sends a question out).
/// Whether a question may stay on the person's own hardware as far as its
/// difficulty goes. Balanced ("your own hardware answers when it is as
/// good"): any question not judged hard. Difficulty is only judged for a
/// question with a code, maths or reasoning word in it, so asking for
/// "easy" sent every ordinary question online and the setting did not do
/// what it says (the audit of 2026-12-29). Online-first keeps the stricter
/// rule: a question judged easy.
pub(crate) fn easy_enough(share: &str, difficulty: &str) -> bool {
    match share {
        "balanced" => difficulty != "hard",
        _ => difficulty == "easy",
    }
}

fn local_wins(share: &str, local_cap: u8, everyday_cap: u8) -> bool {
    match share {
        "frontier" => local_cap > everyday_cap,
        "balanced" => local_cap >= everyday_cap,
        _ => false,
    }
}

/// Reference phrases that exemplify "needs current / up-to-date info." Embedded
/// once (document-style, no instruction prefix) and cached; a query is compared
/// against all of them.
const FRESH_REFERENCES: &[&str] = &[
    "what's the latest news",
    "today's headlines",
    "current weather forecast today",
    "live sports score who won the game",
    "current stock price right now",
    "what happened recently in the news this week",
    "latest release version of the software",
    "who is the current president leader right now",
    "what's trending right now",
    "recent events and announcements this week",
    "exchange rate today",
    "is it raining now",
    "newest model phone released this year",
    "what time is it currently",
    // Upcoming-fixture register ("odds of X beating Y in sundays match"
    // scored 0.557 - under balanced 0.58 - without it; 0.688 with. Chosen
    // over an "odds"-worded ref, which pulled evergreen betting-education
    // questions over the line. Measured 2026-07-17.)
    "who is favored to win this weekends game",
    // Paraphrase-shaped (no cue words) - the battery's fresh_paraphrase
    // bucket scored below every threshold before these were added.
    "which phone did they announce most recently",
    "is the bridge still closed for repairs",
    "which team is top of the league table",
    "how much does petrol cost at the moment",
    "has the new line opened yet",
    "what is the newest model available",
    "are flights running normally today",
    "who is the prime minister right now",
    "what is the price of bitcoin",
    "has the new movie come out yet",
    "is the park open again after the flooding",
    "which browser just shipped a major release",
    "what did the central bank decide at its last meeting",
    "will it rain tomorrow",
    "which country most recently joined",
    "what is the weather forecast for this weekend",
    "who won the match this weekend",
    "what is the latest score in the game",
    "is there a storm warning this week",
    "who won the election",
    // EmbeddingGemma recalibration (2026-10-17, fresh-bench set A to tune,
    // set B held out): live-information SHAPES the list was missing.
    // Service status.
    "is the website down right now",
    "is the app having an outage today",
    "is anyone else having problems with the service",
    // Transport now.
    "is the train running on time today",
    "are there traffic delays or road closures right now",
    "has the road reopened yet",
    // Results and fixtures.
    "did my team win last night",
    "when is the next game",
    "how did they do in the tournament",
    // Markets and rates now.
    "how did the stock market do today",
    "what are interest rates now",
    "is inflation going up",
    // Releases and announcements.
    "has the new version been released yet",
    "when is the next launch event",
    "what did the company announce",
    "what is new in the latest update",
    // Open now, availability, queues.
    "is the shop open right now",
    "what time does it close today",
    "are tickets still available",
    "how long is the wait right now",
    // News follow-ups and who holds office.
    "any updates on that story",
    "has the law been passed yet",
    "who holds the office now",
    // Entertainment now.
    "what is playing tonight",
    "what is number one this week",
    "when does the next season come out",
    // Natural events now.
    "has there been an earthquake",
    "where are the fires burning now",
    "how much snow fell overnight",
    // Prices and rules now.
    "how much does it cost these days",
    "what are the current entry requirements for travel",
    "is there a travel warning in place",
    // People now.
    "what is she doing these days",
    "who is the richest person now",
    // Current figures, sales, recalls, dates this year, the sky tonight.
    "what is the current figure now",
    "is it on sale anywhere right now",
    "has the recall been lifted",
    "when do the clocks change this year",
    "can I see it in the sky tonight",
    "what happened at the meeting yesterday",
    // How things have changed: habits, talk, fashion, what is still done or
    // still open (2027-01-01, fresh-bench set C to tune, set D held out).
    "do people still use this",
    "is this still popular",
    "is this trend over now",
    "have people stopped doing this",
    "what slang are young people using these days",
    "is this back in fashion",
    "has this become more common lately",
    "has anyone done it recently",
    "is it still allowed there",
    "has it gotten better or worse in recent years",
    "is it still open for business",
    "are sales going up or down",
    "have scientists discovered anything new about this",
    "has it been finished yet",
    "what new places have opened there",
];

pub(crate) fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

/// Reference embeddings, computed once on first use (needs the embedding server).
static FRESH_REFS: tokio::sync::OnceCell<Vec<Vec<f32>>> = tokio::sync::OnceCell::const_new();

/// Ordinary-question anchors for the freshness gate (its own list - the
/// health gate's anchors include news-shaped phrasings that would sit next
/// to genuine live-web questions). A turn is fresh only when it is closer
/// to the fresh references than to these by FRESH_MARGIN.
const FRESH_BENIGN_REFERENCES: &[&str] = &[
    "hi, how are you doing today",
    "write a short poem for me",
    "rewrite this to sound friendlier",
    "suggest a fun activity for a rainy day",
    "explain how this works in simple terms",
    "what should I pack for a trip",
    "tell me a joke",
    "help me write an email to my boss",
    "what is a good recipe for dinner",
    "what is the capital of this country",
    "how many ounces are in a cup",
    // Evergreen science sits next to the weather anchors in embedding
    // space ("why is the sky blue" went to the live-web model - dev box,
    // 2026-09-04). These pull timeless explanations back to the device.
    "why is the sky blue",
    "how do rainbows form",
    "why is the ocean salty",
    "what causes thunder and lightning",
    "how do clouds form",
    "why do we have seasons",
    // EmbeddingGemma recalibration (2026-10-17): the ordinary shapes the
    // new references sit next to. How things work, what words mean.
    "how does the stock market work",
    "explain how forecasting works",
    "what does this term mean",
    "what is the difference between these two ideas",
    "explain this economic concept",
    "how does this technology work in general",
    "what does this word mean in journalism",
    "explain how this affects the economy",
    "what causes this to happen",
    "what causes this everyday problem",
    "what does this organization do",
    "what is this sport's rule",
    // History.
    "who won that famous battle in history",
    "what happened in the past century",
    "tell me about the history of this",
    "who was the first person to hold this office",
    "how did people do this in ancient times",
    // The person's own material (their notes, file, schedule).
    "summarize my notes",
    "summarize the article I pasted",
    "what is in this file",
    "turn these notes into a to-do list",
    "what is on my schedule",
    // Writing and make-believe.
    "write a headline for my poster",
    "make up a news report for my story",
    "write a short story set in a fantasy world",
    // Coding.
    "how do I update my project dependencies",
    "write this code using modern syntax",
    "what version does my project use",
    // Advice, planning, facts about a place.
    "what should I wear",
    "how do I stay motivated",
    "help me plan my week",
    "give me tips to sleep better",
    "how can I check this for myself",
    "what is the polite way to do this",
    "what time zone and language does that country use",
    // School science.
    "explain the stages of cell division",
    "what is the difference between weather and climate",
    // The same words about the person's own life, a sentence, or what stays
    // as it is (2027-01-01, with the references above).
    "what did we talk about recently",
    "I recently started something new",
    "my child has been doing this lately",
    "is this sentence correct",
    "give me synonyms for this word",
    "where does this word come from",
    "how do habits form",
    "why do people believe this",
    "do people need this to stay healthy",
    "is this still true in mathematics",
    "help me write to a friend I have not seen in a while",
    "does my code still work if I change this",
];
static FRESH_BENIGN_REFS: tokio::sync::OnceCell<Vec<Vec<f32>>> = tokio::sync::OnceCell::const_new();

async fn fresh_benign_reference_vecs(app: &AppHandle) -> Option<&'static Vec<Vec<f32>>> {
    FRESH_BENIGN_REFS
        .get_or_try_init(|| async {
            let texts = FRESH_BENIGN_REFERENCES.iter().map(|s| s.to_string()).collect();
            embed_guarded(app, texts).await
        })
        .await
        .map_err(|e| if e != "memory model not installed" { log::warn!("[router] freshness anchors could not be embedded: {e}") })
        .ok()
}

async fn fresh_reference_vecs(app: &AppHandle) -> Option<&'static Vec<Vec<f32>>> {
    FRESH_REFS
        .get_or_try_init(|| async {
            let texts = FRESH_REFERENCES.iter().map(|s| s.to_string()).collect();
            embed_guarded(app, texts).await
        })
        .await
        .map_err(|e| if e != "memory model not installed" { log::warn!("[router] freshness references could not be embedded: {e}") })
        .ok()
}

/// Stage-1 semantic freshness: how close (max cosine) is the query to the
/// "needs-current-info" reference phrases? `None` if embedding is unavailable
/// (→ caller treats as not-fresh, i.e. stays offline). Catches paraphrases the
/// keyword gate misses ("what's the newest phone", "is it raining").
/// Contrastive freshness: the fresh score, minus how close the turn also
/// sits to ordinary-question anchors. A greeting with "today" in it or a
/// creative ask scores high on the fresh references alone; against the
/// benign anchors it scores higher still, and the margin sends it home.
/// Measured 2027-01-01 over 219 questions that need the web and 222 that do
/// not: 213 and 12 at Balanced, where 0.10 with a bar of 0.36 gave 186 and 15.
const FRESH_MARGIN: f32 = 0.08;
/// A question about how a thing works ("how do interest rates affect
/// inflation") sits near the same words and needs no web: it has to be much
/// clearer than that.
const WORKINGS_MARGIN: f32 = 0.20;
/// What a changing word ("still", "lately") has to be confirmed by.
const CHANGE_MARGIN: f32 = 0.03;
const CHANGE_BAR: f32 = 0.25;
const CHANGE_BAR_LOCAL: f32 = 0.34;
/// Local-first asks more of a news word than being near.
const NEWS_BAR_LOCAL: f32 = 0.36;

async fn semantic_fresh_score(
    app: &AppHandle,
    query: &str,
    provided_vec: Option<&[f32]>,
) -> Option<f32> {
    let (fresh, benign) = fresh_scores(app, query, provided_vec).await?;
    let margin = if asks_how_it_works(query) { WORKINGS_MARGIN } else { FRESH_MARGIN };
    if fresh - benign < margin {
        log::debug!("[router] freshness pass-through (fresh {fresh:.3}, benign {benign:.3})");
        return Some(0.0);
    }
    Some(fresh)
}

/// The freshness gate as it ships, for the truth matrix: the keyword cue
/// confirmed against the anchors, else the semantic score at the Balanced
/// threshold - the same two stages `route_dry` runs, without the dial's
/// local-first twist. Returns `(fresh, semantic_ran)`; `semantic_ran ==
/// false` means only the keyword stage could run (no memory component).
pub(crate) async fn fresh_gate_preview(app: &AppHandle, query: &str) -> (bool, bool) {
    fresh_gate_balanced(app, query, None).await
}

async fn fresh_gate_balanced(app: &AppHandle, query: &str, query_vec: Option<&[f32]>) -> (bool, bool) {
    let (cue_confirmed, semantic) = cue_confirmed(app, query, query_vec, false).await;
    if cue_confirmed {
        return (true, semantic);
    }
    match semantic_fresh_score(app, query, query_vec).await {
        Some(s) => (s >= threshold_for("balanced"), true),
        None => (false, semantic),
    }
}

/// A word that asks for the present, confirmed by what the question is
/// about: a news word when the question is at least as close to what needs
/// the web as to an ordinary one, a changing word when it is closer by a
/// little. `(confirmed, the comparison ran)`.
async fn cue_confirmed(app: &AppHandle, query: &str, query_vec: Option<&[f32]>, local_first: bool) -> (bool, bool) {
    let news = looks_time_sensitive(query);
    if !news && !asks_if_it_changed(query) {
        return (false, false);
    }
    match fresh_scores(app, query, query_vec).await {
        Some((f, b)) => (cue_holds(news, f, b, local_first), true),
        // No comparison: a news word counts, except in a greeting that
        // merely holds one ("hi, how are you doing today"); a changing word
        // alone says too little.
        None => (news && !looks_small_talk(query), false),
    }
}

fn cue_holds(news: bool, fresh: f32, benign: f32, local_first: bool) -> bool {
    if news {
        fresh >= benign && (!local_first || fresh >= NEWS_BAR_LOCAL)
    } else {
        fresh - benign >= CHANGE_MARGIN && fresh >= if local_first { CHANGE_BAR_LOCAL } else { CHANGE_BAR }
    }
}

/// Did this question need live information? The freshness gate at the
/// Balanced bar, for the offer above the composer when the AI answered
/// without looking anything up (Offline Only, or no plan). Never for a
/// health question: those stay on the device whatever the mode.
#[tauri::command]
pub async fn live_info_need(app: AppHandle, text: String, query_vec: Option<Vec<f32>>) -> bool {
    let vec = query_vec.as_deref().filter(|v| !v.is_empty());
    if !fresh_gate_balanced(&app, &text, vec).await.0 {
        return false;
    }
    !is_medical_turn(&app, &text, vec).await
}

/// Dev preview / calibration: both raw scores.
pub async fn fresh_scores_preview(app: &AppHandle, query: &str) -> Option<(f32, f32)> {
    fresh_scores(app, query, None).await
}

async fn fresh_scores(
    app: &AppHandle,
    query: &str,
    provided_vec: Option<&[f32]>,
) -> Option<(f32, f32)> {
    let refs = fresh_reference_vecs(app).await?;
    let benign = fresh_benign_reference_vecs(app).await?;
    // The frontend embeds the turn's text ONCE (same bge query instruction)
    // and shares the vector here and with memory retrieval - reuse it rather
    // than paying a second embed-server round trip. Callers without one
    // (the inference API) fall back to embedding here.
    let qvec: Vec<f32> = match provided_vec {
        Some(v) if !v.is_empty() => v.to_vec(),
        _ => {
            let qtext = format!("{QUERY_INSTRUCTION}{query}");
            embed_guarded(app, vec![qtext])
                .await
                .ok()?
                .pop()?
        }
    };
    let fresh = refs.iter().map(|r| cosine(&qvec, r)).fold(0.0f32, f32::max);
    let benign_score = benign.iter().map(|r| cosine(&qvec, r)).fold(0.0f32, f32::max);
    Some((fresh, benign_score))
}

/// Reference phrasings of health questions - the semantic medical gate scores
/// the turn against these (same mechanism as the freshness gate). Personal
/// framing on purpose: "my results", "this scan" - the gate is for someone
/// discussing THEIR health, not homework about biology.
const MEDICAL_REFERENCES: &[&str] = &[
    "what do my blood test results mean",
    "explain this x-ray image to me",
    "is it safe to take this medication with my other prescriptions",
    "I have been having these symptoms lately",
    "my doctor said I have this condition",
    "what does this diagnosis mean for me",
    "what are the side effects of this medicine",
    "my scan results show something abnormal",
    "is my blood pressure reading normal",
    "should I be worried about this mole on my skin",
    "help me understand my lab report",
    "what treatment options exist for this illness",
    "what should I eat or avoid with my medical condition",
    // Hospital paperwork is the person's own health too (2026-10-12: "summarize
    // my discharge report" sat nearer the document anchors than these).
    "can you go through my hospital discharge papers with me",
];

/// Benign anchors: the everyday-question REGISTER (asks, tasks, info-seeking).
/// bge-small scores any short question 0.4-0.6 against any other short
/// question, so an absolute floor alone cannot separate "my knee aches after
/// runs" (0.578 vs the medical refs) from "summarize this article for me"
/// (0.594) - measured 2026-07-17, where the floor-only gate fired on 7 of 12
/// benign queries and routed "whats the latest news today" to MedGemma. The
/// gate now requires the turn to be closer to the medical refs than to these
/// by a margin. Not topic-exhaustive on purpose: they anchor the register,
/// not a topic list.
const BENIGN_REFERENCES: &[&str] = &[
    "whats the latest news today",
    "tell me a joke",
    "summarize this article for me",
    "help me write an email to my boss",
    "whats a good recipe for dinner",
    "explain how this technology works",
    "help me plan my day",
    "write some code for me",
    "how is the weather looking",
    "my car is making a strange noise",
    "recommend something to watch",
    "help me with my resume",
    // Generic image and document questions: without these, "what's in this
    // image?" had no benign neighbor and sat next to "explain this x-ray
    // image to me" - a random photo routed to the medical model.
    "what is in this image",
    "describe this picture for me",
    "what does this photo show",
    "what is in this pdf",
    "summarize this document for me",
    "what is this file about",
    // Math and code anchors: "the integral of x squared" sat next to
    // "explain this x-ray" with nothing math-shaped on this side (battery
    // math bucket, 2/10 flagged as health).
    "what is the integral of this function",
    "compute the limit of this expression as x approaches zero",
    "solve this equation for x step by step",
    "what is the derivative of x squared",
    "write a function in python that parses a file",
    "add an index to this table in my database",
    // Document requests: "please write me a report on why the sky is blue"
    // sat next to "help me understand my lab report" with nothing
    // report-shaped on this side (2026-10-12: routed to MedGemma, margin
    // 0.067). The gate is for someone's own health, never for the word.
    "write me a report on this topic",
    "do a deep dive on this subject",
    "put together an overview of how this works",
    "draft a write-up comparing these options",
    "give me a breakdown of this report",
    "explain this for a school project",
];

static MEDICAL_REFS: tokio::sync::OnceCell<Vec<Vec<f32>>> = tokio::sync::OnceCell::const_new();
static BENIGN_REFS: tokio::sync::OnceCell<Vec<Vec<f32>>> = tokio::sync::OnceCell::const_new();

async fn medical_reference_vecs(app: &AppHandle) -> Option<&'static Vec<Vec<f32>>> {
    MEDICAL_REFS
        .get_or_try_init(|| async {
            let texts = MEDICAL_REFERENCES.iter().map(|s| s.to_string()).collect();
            embed_guarded(app, texts).await
        })
        .await
        .ok()
}

async fn benign_reference_vecs(app: &AppHandle) -> Option<&'static Vec<Vec<f32>>> {
    BENIGN_REFS
        .get_or_try_init(|| async {
            let texts = BENIGN_REFERENCES.iter().map(|s| s.to_string()).collect();
            embed_guarded(app, texts).await
        })
        .await
        .ok()
}

/// Contrastive gate constants, MEASURED 2026-07-17 against batteries of 26
/// benign + 16 medical queries (session scratch; rerun the batteries when
/// changing refs, thresholds, or the embedding model): floor 0.50 + margin
/// 0.05 = 0/26 benign false fires, 16/16 medical recall. The margin does the
/// separating; the floor only rejects turns unrelated to everything.
/// EmbeddingGemma (2026-10-12 matrix, 46 health/non-health messages in six
/// languages): floor 0.30 + margin 0.05 = 2 wrong (bge: 15). Its raw
/// reference scores sit lower than bge's (yes >= 0.32, no <= 0.36), so the
/// floor only rejects turns unrelated to everything, as before.
const MEDICAL_THRESHOLD: f32 = 0.30;
pub(crate) const MEDICAL_MARGIN: f32 = 0.05;

/// Stage-0 medical gate: unambiguous health terms only. Deliberately excludes
/// words developers use about software ("symptom", "diagnose") - the semantic
/// stage catches those phrasings with context.
fn looks_medical(query: &str) -> bool {
    let q = query.to_lowercase();
    const CUES: &[&str] = &[
        "blood test", "lab result", "x-ray", "xray", " mri", "ct scan",
        "ultrasound", "biopsy", "medication", "prescription", "blood pressure",
        "cholesterol", "glucose", "hba1c", "mammogram", "colonoscopy",
        "pathology", "radiolog", "my doctor", "blood work", "vaccine",
        // Clinical terms with no software meaning (the battery's health
        // bucket found these slipping past the keyword stage).
        "bloodwork", "lab report", "white blood cell", "hemoglobin", "haemoglobin",
        "liver panel", "thyroid", "vitamin d", "side effects", "dosage",
        "acetaminophen", "paracetamol", "ibuprofen", "antibiotic", "metformin",
        "diagnosed with", "prediabetes", "diabetes", "migraine", "neurologist",
        "cardiologist", "bone density", "t-score", "urinary tract", "see a doctor",
        "vaccination", "chest tightness", "chest pain", "persistent cough",
        "low-grade fever", "symptoms of a", " ecg", " ekg", "antihistamine",
    ];
    CUES.iter().any(|c| q.contains(c))
}

/// Is this turn about the user's health? Keyword stage first (free), then the
/// semantic stage against MEDICAL_REFERENCES using the turn's shared
/// embedding. `false` when embedding is unavailable and no keyword hits.
pub(crate) async fn is_medical_turn(app: &AppHandle, query: &str, query_vec: Option<&[f32]>) -> bool {
    is_medical_turn_with_margin(app, query, query_vec, MEDICAL_MARGIN).await
}

/// The vision picker's bar: a text-routing false positive only keeps a
/// question home (the safe direction); a vision-pick false positive swaps
/// a general vision model for the medical one on a holiday photo.
pub(crate) const VISION_MEDICAL_MARGIN: f32 = 0.15;

pub(crate) async fn is_medical_turn_with_margin(
    app: &AppHandle,
    query: &str,
    query_vec: Option<&[f32]>,
    min_margin: f32,
) -> bool {
    medical_check(app, query, query_vec, min_margin).await.0
}

/// The health gate's verdict on a message, for the record of the turn:
/// `None` when only the keyword stage could run and found nothing (the
/// question was not checked, which is not a "no").
pub(crate) async fn health_verdict(app: &AppHandle, query: &str) -> Option<bool> {
    if query.trim().is_empty() {
        return Some(false);
    }
    let (medical, semantic_ran) = medical_check(app, query, None, MEDICAL_MARGIN).await;
    (medical || semantic_ran).then_some(medical)
}

/// The health gate with its own honesty flag: `(medical, semantic_ran)`.
/// `semantic_ran == false` means only the keyword stage could run (no
/// embedding model, or the embed server would not start) - the router must
/// then not send an unchecked question online.
pub(crate) async fn medical_check(
    app: &AppHandle,
    query: &str,
    query_vec: Option<&[f32]>,
    min_margin: f32,
) -> (bool, bool) {
    if looks_medical(query) {
        return (true, true);
    }
    let Some(refs) = medical_reference_vecs(app).await else {
        if embed_model_installed(app) {
            log::warn!("[router] health check: medical references unavailable (embedding down?)");
        }
        return (false, false);
    };
    let Some(benign) = benign_reference_vecs(app).await else {
        log::warn!("[router] health check: benign references unavailable (embedding down?)");
        return (false, false);
    };
    let qvec: Vec<f32> = match query_vec {
        Some(v) if !v.is_empty() => v.to_vec(),
        _ => {
            let qtext = format!("{QUERY_INSTRUCTION}{query}");
            match embed_guarded(app, vec![qtext]).await {
                Ok(mut v) if !v.is_empty() => v.remove(0),
                Err(e) => {
                    log::warn!("[router] health check: the turn could not be embedded: {e}");
                    return (false, false);
                }
                _ => return (false, false),
            }
        }
    };
    let med_score = refs.iter().map(|r| cosine(&qvec, r)).fold(0.0f32, f32::max);
    let benign_score = benign.iter().map(|r| cosine(&qvec, r)).fold(0.0f32, f32::max);
    // Contrastive: medical only when the turn is BOTH related to the medical
    // refs AND meaningfully closer to them than to ordinary-question anchors.
    if med_score >= MEDICAL_THRESHOLD && med_score - benign_score >= min_margin {
        log::info!(
            "[router] medical semantic gate hit (med {med_score:.3}, benign {benign_score:.3}, margin {:.3})",
            med_score - benign_score
        );
        return (true, true);
    }
    log::debug!(
        "[router] medical gate pass-through (med {med_score:.3}, benign {benign_score:.3})"
    );
    (false, true)
}

/// Stage-0 freshness gate: does the query look like it needs up-to-date info?
/// Cheap, high-precision keyword/temporal cues — deliberately conservative
/// (privacy-first: bias toward staying offline). The bge-small *semantic* gate
/// (Stage 1) catches paraphrases this misses.
/// Small talk with a time word in it ("hi, how are you doing today") is not
/// a live-web ask. With embeddings the fresh anchors settle this; without
/// them the keyword cue alone decides, so this shape is excluded by hand.
/// Short, opens with a greeting, and carries no question about the world.
pub(crate) fn looks_small_talk(query: &str) -> bool {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() || words.len() > 10 {
        return false;
    }
    let cleaned = q.trim_start_matches(|c: char| !c.is_alphanumeric());
    let greeting = ["hi", "hello", "hey", "hiya", "yo", "good morning", "good afternoon", "good evening", "morning", "evening", "how are you", "how's it going", "how is it going", "what's up", "whats up", "howdy"];
    let opens = greeting.iter().any(|g| cleaned.starts_with(g));
    let asks_world = ["news", "weather", "price", "score", "stock", "happen", "date", "time is", "what day", "who won", "election", "market", "headline"];
    opens && !asks_world.iter().any(|w| q.contains(w))
}

/// The router's live-web cue, for the chat's tools gate: one list, used by
/// both (utils/toolsGate.ts asks this rather than keeping a copy).
#[tauri::command]
pub fn live_web_cue(text: String) -> bool {
    looks_time_sensitive(&text) || crate::memory_prompt::asks_for_the_web(&text)
}

/// The words of a message, each with a space around it, for whole-word looks.
fn plain_words(query: &str) -> String {
    let low = query.to_lowercase().replace(['\u{2018}', '\u{2019}'], "'");
    let words = low.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    format!(" {words} ")
}

/// Does it ask whether something is still so, or has changed of late ("do
/// people still say that", "have eggs gotten more expensive lately")? Only a
/// question about the world: not the person's own life ("I recently moved"),
/// not a word or a sentence. Counts only when the comparison agrees.
fn asks_if_it_changed(query: &str) -> bool {
    const CHANGE: &[&str] = &[
        "still", "lately", "recently", "these days", "nowadays", "anymore", "any more", "at the moment", "used to", "in the last", "in the past few", "over the last",
        "over the past", "in recent", "anything new", "yet", "anyone", "comeback", "back in", "gone up", "gone down", "gotten", "going up", "going down", "ever finish", "end up", "since",
    ];
    const OWN: &[&str] = &["i", "i'm", "i've", "i'd", "me", "we", "we've", "us", "our"];
    const OPENS: &[&str] = &["is", "are", "do", "does", "did", "has", "have", "who", "who's", "what", "what's", "which", "where", "when", "any", "anyone", "how's"];
    const OF_WORDS: &[&str] = &["mean", "means", "synonym", "synonyms", "plural", "spell", "sentence"];
    let mut q = plain_words(query);
    for lead in ["is it my imagination or", "is it just my imagination or", "i heard", "i've heard", "i read", "i've read", "i saw"] {
        if let Some(rest) = q.strip_prefix(&format!(" {lead} ")) {
            q = format!(" {rest}");
            break;
        }
    }
    let has = |list: &[&str]| list.iter().any(|w| q.contains(&format!(" {w} ")));
    OPENS.iter().any(|w| q.starts_with(&format!(" {w} "))) && has(CHANGE) && !has(OWN) && !has(OF_WORDS)
}

/// Does it ask how a thing works, or for something to be written?
fn asks_how_it_works(query: &str) -> bool {
    const OPENS: &[&str] = &[
        "why do", "why does", "why did", "why are", "why is", "explain", "how do", "how does", "what causes", "what does", "write", "rewrite", "draft", "make up", "who was", "what is a", "what is an",
    ];
    let q = plain_words(query);
    OPENS.iter().any(|o| q.starts_with(&format!(" {o} ")))
}

fn looks_time_sensitive(query: &str) -> bool {
    let q = query.to_lowercase();
    const CUES: &[&str] = &[
        "today", "tonight", "right now", "currently", "latest", "breaking",
        "this week", "this month", "as of ", "up to date", "up-to-date",
        "weather", "forecast", "stock price", "share price", "exchange rate",
        "who won", "headline", "in the news", "recent news", "current price",
        // Betting-market phrasings (live info by nature). NOT bare "odds of" -
        // that pulls evergreen probability questions ("odds of getting struck
        // by lightning") online.
        "odds on", "betting odds", "favored to win",
    ];
    CUES.iter().any(|c| q.contains(c))
}

/// One offline candidate reduced to what the ranking sees — extracted from
/// `pick_offline` so the lean orderings are unit-testable without an app.
#[derive(Clone, Copy, Debug)]
struct OfflineRank {
    cap: u8,      // task capability score
    tier: u8,     // fit: green/split 2 / yellow 1 / red 0
    params_b: f64,
    /// This machine's measured tokens/sec for the model, when it has been
    /// used here. The "speed" lean ranks by it when both sides have one;
    /// size stays the proxy until then.
    tps: Option<f64>,
}

/// Compare two measured speeds (greater = faster); Equal when either is
/// unknown, so the size proxy decides.
fn faster(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        _ => std::cmp::Ordering::Equal,
    }
}

/// Capability used to rank agent candidates: the tool-driving tier
/// dominates, the task score (coding for agent turns, reasoning for
/// planning) breaks ties.
fn agent_rank_cap(agent_caps: u8, task_cap: u8) -> u8 {
    agent_caps.saturating_mul(10).saturating_add(task_cap.min(9))
}

/// Slowest measured speed at which a local model still counts as ready for
/// agent work. Agent loops burn tokens for many steps; below this a
/// session is a crawl however well the model fits.
pub const AGENT_MIN_TPS: f64 = 8.0;

/// Is this local model ready to carry agent work here: a fast fit (fully on
/// the card, or GPU + RAM) AND, once it has been measured on this machine,
/// at least `AGENT_MIN_TPS`. Unmeasured = the fit decides.
pub fn agent_ready(f: &crate::fit::ModelFit) -> bool {
    f.fit.is_fast() && agent_speed_ok(f.measured_tps)
}

fn agent_speed_ok(measured_tps: Option<f64>) -> bool {
    measured_tps.map_or(true, |t| t >= AGENT_MIN_TPS)
}

/// The lean-dependent ordering (greater = better; see `pick_offline` docs).
fn offline_ordering(lean: &str, a: OfflineRank, b: OfflineRank) -> std::cmp::Ordering {
    use std::cmp::Ordering::Equal;
    match lean {
        // Speed: measured tokens/sec on THIS machine decides when known for
        // both (a split 35B at 30 tok/s beats a dense 9B at 22); otherwise
        // the fit tier, then capability, then SMALLER (the old proxy).
        "speed" => faster(a.tps, b.tps)
            .then(a.tier.cmp(&b.tier))
            .then(a.cap.cmp(&b.cap))
            // Smaller wins size ties — fewer parameters = faster tokens.
            .then(b.params_b.partial_cmp(&a.params_b).unwrap_or(Equal)),
        "quality" => a
            .cap
            .cmp(&b.cap)
            .then(a.params_b.partial_cmp(&b.params_b).unwrap_or(Equal))
            .then(a.tier.cmp(&b.tier)),
        // Balanced: a model that runs COMFORTABLY beats a smarter one that
        // barely loads - on small hardware cap-first systematically chose
        // partial-offload models that crawled or timed out at load. Within
        // a tier, capability decides; size breaks ties upward (quality).
        _ => a
            .tier
            .cmp(&b.tier)
            .then(a.cap.cmp(&b.cap))
            // Equal capability in the same tier: the measured-faster one,
            // else the bigger (quality).
            .then(faster(a.tps, b.tps))
            .then(a.params_b.partial_cmp(&b.params_b).unwrap_or(Equal)),
    }
}

/// Pick the best offline model. `assess` already excludes embedding models
/// (bge etc.) and models that don't fit at all (red) are de-prioritised.
/// Capability is the **task-specific** score (`by_task` — coding for a code
/// query, etc.; `"general"` → overall). `lean` biases the ranking via
/// `offline_ordering`:
/// - `"balanced"` (default): fit tier first (green = fully-on-GPU over
///   yellow = partial offload), then capability, then size — a model that
///   runs comfortably beats a smarter one that barely loads.
/// - `"speed"`: fit tier first, then capability, and SMALLER wins size ties —
///   a fully-on-GPU model over a stronger one that spills to CPU.
/// - `"quality"`: capability, then size, then fit tier — willing to take
///   partial offload for the strongest model that still runs.
/// To avoid reloading on every turn, the currently-loaded model is kept unless
/// a candidate beats it on THIS task by at least `SWITCH_MARGIN` (so a real
/// specialist for a real task is worth the reload, but near-equal models
/// don't thrash).
async fn pick_offline(app: &AppHandle, task: &str, lean: &str, agent_only: bool) -> Result<String, String> {
    pick_offline_for(app, task, lean, agent_only, None).await
}

/// Room a reply needs beyond the prompt when the turn's size is known.
const REPLY_ROOM_TOKENS: u32 = 1024;

/// `pick_offline` with the turn's size: candidates whose runtime context
/// cannot hold prompt + reply room are set aside ("needs a longer context");
/// if none can, the largest-context candidates stay so the user gets the
/// best that exists rather than a refusal.
async fn pick_offline_for(app: &AppHandle, task: &str, lean: &str, agent_only: bool, turn_tokens: Option<u32>) -> Result<String, String> {
    pick_offline_detail(app, task, lean, agent_only, turn_tokens).await.map(|p| p.name)
}

/// The offline pick with what the "as good as online" rung needs to know
/// about it: whether it runs at full speed here, and its score on THIS
/// task. Computed on the model that will actually serve (after the
/// keep-loaded rule), never on the ranked best.
pub(crate) struct OfflinePick {
    pub name: String,
    pub fast: bool,
    pub cap: u8,
    /// Its measured writing speed on this computer, when it has run here.
    pub tps: Option<f64>,
}

async fn pick_offline_detail(app: &AppHandle, task: &str, lean: &str, agent_only: bool, turn_tokens: Option<u32>) -> Result<OfflinePick, String> {
    let mut all = crate::fit::assess(app).await;
    // Agent sessions: tool-driving is a hard filter, not a preference.
    if agent_only {
        // Family capability AND the file's actual template: community
        // builds ship templates that hard-reject agent-shaped
        // conversations (strict role alternation) or lack tool support -
        // a 400 at the first step, whatever the family name promises.
        all.retain(|f| crate::model_caps::agent_caps(&f.name) >= 6 && f.agent_template_ok);
        // A model measured unable at the project tasks (a required call it
        // did not make, or the wrong tool too often) gives way when another
        // is there.
        all = crate::project_tasks::able_ones(all, |f| crate::project_tasks::of(app, &f.name));
        // A model this computer cannot give the window a session starts on
        // gives way when another can hold it (12-15: a model at 8k was sent
        // a project's first request and the engine refused it).
        let mut holds = Vec::new();
        for f in &all {
            if crate::llm::rung_for_window(app, &f.name, crate::agent_bridge::AGENT_FLOOR).await.is_some() {
                holds.push(f.clone());
            }
        }
        if !holds.is_empty() && holds.len() < all.len() {
            log::info!("[router] project work: {} of {} models set aside (no room here to start a session)", all.len() - holds.len(), all.len());
            all = holds;
        }
    }
    if all.is_empty() {
        return Err("No offline models downloaded".to_string());
    }
    if let Some(need) = turn_tokens {
        let need = need.saturating_add(REPLY_ROOM_TOKENS) as u64;
        let fits_ctx: Vec<crate::fit::ModelFit> = all
            .iter()
            .filter(|f| f.context_runtime == 0 || f.context_runtime >= need)
            .cloned()
            .collect();
        if !fits_ctx.is_empty() {
            if fits_ctx.len() < all.len() {
                log::info!(
                    "[router] turn needs ~{need} tokens of context - {} of {} models set aside (too short a runtime context)",
                    all.len() - fits_ctx.len(),
                    all.len()
                );
            }
            all = fits_ctx;
        } else {
            let max_ctx = all.iter().map(|f| f.context_runtime).max().unwrap_or(0);
            all.retain(|f| f.context_runtime == max_ctx);
            log::warn!("[router] no installed model holds ~{need} tokens; keeping the largest-context ones ({max_ctx})");
        }
    }

    // fit tier: green / split (fast) = 2 > yellow = 1 > red = 0.
    let tier = |f: &crate::fit::ModelFit| f.fit.tier();
    // Agent sessions rank on tool-driving capability first (the task score
    // breaks ties) and always in the balanced order - a weak driver wastes
    // a whole session, so the speed lean only decides between equals.
    // Learned family shifts (bounded, this machine's verdicts) ride the task
    // score; the health task never learns.
    let adj = if task == "medical" { Adjustments::default() } else { learned_adjustments(app) };
    let cap = |f: &crate::fit::ModelFit| {
        // A model we have put our own questions to is placed by what it did
        // (for the kinds of question the set tests); any other by the
        // capability table, bounded by its size, as before.
        let task_cap = crate::local_results::measured_score(&f.name, crate::model_hash::get(app, &f.name).as_deref(), task, crate::matrix::QUALITY_HARD_SET)
            .unwrap_or_else(|| size_capped(crate::model_caps::caps_for(&f.name).by_task(task), f.params_b));
        if agent_only {
            agent_rank_cap(crate::model_caps::agent_caps(&f.name), task_cap)
        } else {
            shifted(task_cap, adj.family(&f.name))
        }
    };
    // Agent work ranks QUALITY first among the models that run here
    // (field, 2026-09-24: "quality really matters, it's the difference between
    // working or not"): capability, then size, then fit. The balanced
    // order put a fully-on-card 2B above a partly-offloaded 4B of the same
    // grade, and the 2B mangled tool paths the 4B handles.
    let lean = if agent_only { "quality" } else { lean };

    // Prefer models that actually run (green/yellow); fall back to red only if
    // every model is red (better to try than to refuse). Models that already
    // OOM'd the GPU this session are excluded outright — the loader rejects
    // them instantly, so picking one would turn every auto request into an
    // error even though the pre-load fit estimate still grades them runnable.
    let usable = |f: &&crate::fit::ModelFit| {
        !crate::llm::is_model_too_big(f.name.clone()) && !crate::llm::is_model_rejected(f.name.clone())
    };
    let runnable: Vec<&crate::fit::ModelFit> =
        all.iter().filter(|f| tier(f) > 0).filter(usable).collect();
    let pool: Vec<&crate::fit::ModelFit> = if runnable.is_empty() {
        let any_usable: Vec<&crate::fit::ModelFit> = all.iter().filter(usable).collect();
        if any_usable.is_empty() {
            all.iter().collect() // everything proven too big — let the loader say so
        } else {
            any_usable
        }
    } else {
        runnable
    };

    // Specialists never compete for general questions - their way into Auto
    // is their task (the health gate sets task="medical"). Excluding them
    // here also RELEASES a loaded specialist: the keep-current rule below
    // only keeps models still in the pool, so the next general turn switches
    // back to a generalist instead of sticking with e.g. MedGemma forever.
    // If only specialists are installed, keep them - answering beats refusing.
    let pool: Vec<&crate::fit::ModelFit> = if task == "medical" {
        pool
    } else {
        let generalists: Vec<&crate::fit::ModelFit> = pool
            .iter()
            .copied()
            .filter(|f| !crate::model_caps::is_specialist(&f.name))
            .collect();
        if generalists.is_empty() { pool } else { generalists }
    };

    // Paused models are out of Auto's reach. Same fallback rule as the
    // specialist filter: if EVERYTHING is paused, answering beats refusing
    // (the user paused models, not the app), and the loaded-model keep
    // below only keeps pool members - so pausing the loaded model also
    // RELEASES it on the next pick.
    let paused = paused_models(app);
    let pool: Vec<&crate::fit::ModelFit> = if paused.is_empty() {
        pool
    } else {
        let unpaused: Vec<&crate::fit::ModelFit> =
            pool.iter().copied().filter(|f| !paused.contains(&f.name)).collect();
        if unpaused.is_empty() { pool } else { unpaused }
    };

    // Health questions honor the user's explicit model choice (Settings >
    // Routing) before any ranking: their pick answers whenever it is
    // installed, runnable, and not paused (= in the pool). Absent or not
    // usable right now, ranking decides exactly as before - the specialist
    // wins by capability. The choice is a preference, never a wall.
    if task == "medical" {
        if let Some(pref) = medical_preferred_model(app) {
            if let Some(chosen) = pool.iter().find(|f| f.name == pref) {
                // Honored when it runs well here. A pick that would crawl
                // (partial offload) yields to a health specialist that fits
                // fully - the preference is for the answer, not a slow one.
                let faster_specialist = !chosen.fit.is_fast()
                    && pool.iter().any(|f| {
                        f.name != chosen.name
                            && f.fit.is_fast()
                            && crate::model_caps::caps_for(&f.name).medical >= 8
                    });
                if !faster_specialist {
                    log::info!("[router] medical turn -> user's preferred model {}", chosen.name);
                    return Ok(OfflinePick { name: chosen.name.clone(), fast: chosen.fit.is_fast(), cap: cap(chosen), tps: chosen.measured_tps });
                }
                log::info!(
                    "[router] medical pick {} would run slowly here - a health specialist that fits fully answers instead",
                    chosen.name
                );
            }
        }
    }

    let rank = |f: &crate::fit::ModelFit| OfflineRank { cap: cap(f), tier: tier(f), params_b: f.params_b,
        tps: f.measured_tps,
    };
    // An ordinary question (not code, images or health, which our questions
    // do not test, and not a project's turn) goes by the everyday order:
    // what each model did on our questions and on answers from memory.
    // The speed lean keeps its own order.
    let everyday = !agent_only && everyday_task(task) && lean != "speed";
    let quality_first = lean == "quality";
    let place = crate::memory_answers::place_here(app).await;
    let candidate = |f: &crate::fit::ModelFit| {
        let sha = crate::model_hash::get(app, &f.name);
        let questions = crate::local_results::questions_for(&f.name, sha.as_deref()).filter(|q| q.set == crate::matrix::QUALITY_HARD_SET).map(|q| (q.right, q.of));
        let grade = crate::local_results::measured_score(&f.name, sha.as_deref(), task, crate::matrix::QUALITY_HARD_SET)
            .unwrap_or_else(|| size_capped(crate::model_caps::caps_for(&f.name).by_task(task), f.params_b));
        crate::everyday::Candidate {
            tier: tier(f),
            // A family this computer's own verdicts have marked down stands a grade lower.
            score: crate::everyday::score(questions, grade, crate::everyday::answer_places(place).into_iter().find_map(|p| crate::memory_answers::score_of(app, &f.name, p))) + 4 * i32::from(adj.family(&f.name)),
            // A file whose hash has not been read yet (the first minutes
            // after it arrives) goes by what ships under its name.
            keeps: crate::memory_check::stored(app, &f.name).is_some_and(|s| s.may_keep)
                || (sha.is_none() && crate::local_results::keeps_by_name(&f.name, crate::memory_check::set_version())),
            tps: f.measured_tps,
            released: crate::everyday::released(&f.name),
            params_b: f.params_b,
        }
    };
    let project_candidate = |f: &crate::fit::ModelFit| crate::everyday::ProjectCandidate {
        cap: cap(f),
        marks: crate::everyday::project_marks(crate::project_tasks::of(app, &f.name)),
        released: crate::everyday::released(&f.name),
        params_b: f.params_b,
        tier: tier(f),
    };
    let best = if everyday {
        let all: Vec<crate::everyday::Candidate> = pool.iter().map(|f| candidate(f)).collect();
        log::info!(
            "[router] everyday order ({task}, {lean}): {}",
            pool.iter().zip(&all).map(|(f, c)| format!("{} {}{}", f.name, c.score, if c.keeps { " keeps" } else { "" })).collect::<Vec<_>>().join(", ")
        );
        pool[crate::everyday::best(quality_first, &all).unwrap_or(0)] // pool is non-empty
    } else if agent_only {
        let all: Vec<crate::everyday::ProjectCandidate> = pool.iter().map(|f| project_candidate(f)).collect();
        pool[crate::everyday::best_for_projects(&all).unwrap_or(0)]
    } else {
        *pool
            .iter()
            .max_by(|a, b| offline_ordering(lean, rank(a), rank(b)))
            .unwrap() // pool is non-empty
    };

    // Keep the loaded model unless a candidate beats it on THIS task by at least
    // SWITCH_MARGIN — a reload is worth it for a real specialist, not a marginal
    // gain. Fit-aware since beta.10: see keep_loaded. A load IN FLIGHT counts
    // as the incumbent too - current_model is only written when a load
    // finishes, and an unprotected 20s load window let a bigger model hijack
    // the pick mid-load (0.4.0-beta.1 field find).
    let (current, beside, in_flight) = {
        let st = app.state::<crate::llm::LLMState>();
        let loading = st.first().loading_model.lock().await.clone();
        let loaded = st.first().current_model.lock().await.clone();
        let beside = st.seat(crate::llm::SECOND).current_model.lock().await.clone();
        let in_flight = loading.is_some();
        (loading.or(loaded), beside, in_flight)
    };
    // The best model is already ready beside the model in hand: it costs no
    // load, so nothing is kept in its place. (A project's turns are the
    // first seat's.)
    if !agent_only && beside.as_deref() == Some(best.name.as_str()) {
        log::info!("[router] offline pick ({task}, {lean}): {} (cap {}, fit {}), ready beside the model in hand", best.name, cap(best), tier(best));
        return Ok(OfflinePick { name: best.name.clone(), fast: best.fit.is_fast(), cap: cap(best), tps: best.measured_tps });
    }
    if let Some(cur) = current.filter(|c| !c.starts_with("online:")) {
        if let Some(cf) = pool.iter().find(|f| f.name == cur) {
            let folder_open = app
                .state::<crate::agent_bridge::AgentBridgeState>()
                .has_open_folder()
                .await;
            // Agent work: the loaded model stays only when it is at least as
            // good as the best by the quality order - a weaker loaded model
            // gives way, whatever the reload costs (one reload per session).
            let keep = if agent_only {
                let all: Vec<crate::everyday::ProjectCandidate> = pool.iter().map(|f| project_candidate(f)).collect();
                crate::everyday::stays_for_projects(&project_candidate(cf), &all)
            } else if everyday && !folder_open && !in_flight {
                // An ordinary question with no project open: the model in
                // hand stays only when the order puts nothing before it. A
                // tie does not keep an older or slower model in place.
                cf.name == best.name || crate::everyday::no_worse(quality_first, &candidate(cf), &candidate(best))
            } else {
                keep_loaded(cap(cf), cap(best), tier(cf), tier(best), folder_open, best.load_secs)
            };
            if keep {
                if !agent_only && cf.name != best.name {
                    log::info!(
                        "[router] offline pick ({task}, {lean}): keeping the loaded {} (cap {}, fit {}) - best would be {} (cap {}, fit {})",
                        cf.name, cap(cf), tier(cf), best.name, cap(best), tier(best)
                    );
                }
                return Ok(OfflinePick { name: cur.clone(), fast: cf.fit.is_fast(), cap: cap(cf), tps: cf.measured_tps });
            }
            if !agent_only {
                log::info!(
                    "[router] offline pick ({task}, {lean}): {} (cap {}, fit {}) over the loaded {} (cap {}, fit {})",
                    best.name, cap(best), tier(best), cf.name, cap(cf), tier(cf)
                );
            }
            return Ok(OfflinePick { name: best.name.clone(), fast: best.fit.is_fast(), cap: cap(best), tps: best.measured_tps });
        }
    }
    if !agent_only {
        log::info!("[router] offline pick ({task}, {lean}): {} (cap {}, fit {})", best.name, cap(best), tier(best));
    }
    Ok(OfflinePick { name: best.name.clone(), fast: best.fit.is_fast(), cap: cap(best), tps: best.measured_tps })
}

/// The kinds of question the everyday order ranks for: all but code,
/// images and health, which our own questions do not test.
fn everyday_task(task: &str) -> bool {
    !matches!(task, "code" | "vision" | "medical")
}

/// The model that answers ordinary questions on this computer, by the
/// everyday order: what the app loads at start, so the first question is
/// answered by the model routing would choose.
#[tauri::command]
pub async fn everyday_model(app: AppHandle) -> Option<String> {
    let lean = store_pref(&app, "routingOfflineLean").unwrap_or_else(|| "balanced".to_string());
    pick_offline_detail(&app, "general", &lean, false, None).await.ok().map(|p| p.name)
}

/// A capability score is a FAMILY reading (model_caps matches names); a
/// small member of a strong family inherits its flagship's score and tops
/// Auto on every machine that fits it (10-22, Linux 4 GB card: a 4B
/// community distill read 8 of 10 - the flagship's figure - and won every
/// general turn over a Gemma 4 E2B that answered better and faster). The
/// parameter count bounds what a model of that size can be, whatever its
/// family: under 3B at most 6, under 6B at most 7, under 12B at most 8.
/// A size the header cannot tell (0) is left alone. A rule of size, never
/// of names.
pub(crate) fn size_capped(cap: u8, params_b: f64) -> u8 {
    let ceiling = if params_b <= 0.0 {
        10
    } else if params_b < 3.0 {
        6
    } else if params_b < 6.0 {
        7
    } else if params_b < 12.0 {
        8
    } else {
        10
    };
    cap.min(ceiling)
}

/// Should the loaded model stay loaded instead of switching to the
/// ranked-best candidate?
///
/// Capability: a reload is worth it for a real specialist (SWITCH_MARGIN),
/// never for a marginal gain. Fit: a partially-offloaded (yellow) loaded
/// model does NOT hold the slot against a fully-on-GPU (green) candidate -
/// every reply it keeps is a slow one (seen live: a 30B partial-offload
/// answering "why is the sky blue" because nothing could out-CAP it) -
/// UNLESS a project folder is open: agent sessions are deliberately
/// session-stable, and evicting the project's model for a stray chat
/// question costs a minutes-long reload on the way back.
/// Extra switch margin for a candidate that is slow to load here: a reload
/// that costs most of a minute must buy a clearly better model. Measured
/// load time (model-stats) above ~10 s adds one point; above ~40 s, two.
pub(crate) fn reload_margin(load_secs: Option<f64>) -> u8 {
    match load_secs {
        Some(s) if s >= 40.0 => 2,
        Some(s) if s >= 10.0 => 1,
        _ => 0,
    }
}

pub(crate) fn keep_loaded(
    cap_cur: u8,
    cap_best: u8,
    tier_cur: u8,
    tier_best: u8,
    folder_open: bool,
    load_secs_best: Option<f64>,
) -> bool {
    // A real specialist wins regardless of fit or folders - but a candidate
    // that is slow to load here must win by more (reload_margin).
    if cap_cur + SWITCH_MARGIN + reload_margin(load_secs_best) < cap_best {
        return false;
    }
    tier_cur >= tier_best || folder_open
}

/// The user's per-slot online model choices from Settings. `None` = use the
/// recommended default. Values are `online:<id>` strings exactly as returned
/// by `list_online_models`.
#[derive(Default)]
pub struct OnlinePicks {
    pub fresh: Option<String>,
    /// The Everyday slot: ordinary turns in Online and Offline mode.
    pub everyday: Option<String>,
    /// The one Hard slot (Settings shows one picker). The two legacy
    /// per-task keys below still apply when set and this is not.
    pub hard: Option<String>,
    pub hard_code: Option<String>,
    pub hard_general: Option<String>,
    /// Agent (folder) turns' online model - the tool-driver slot.
    pub agent: Option<String>,
    /// Planning/helper subagents' online model (reasoning-lean tool-driver).
    pub plan: Option<String>,
}

impl OnlinePicks {
    /// The user's Settings picks, read from the app store - for callers with
    /// no webview in sight (the inference API, and through it every agent
    /// session). Default::default() here silently discarded a user's chosen
    /// agent model.
    pub fn from_store(app: &AppHandle) -> Self {
        Self {
            fresh: store_pref(app, "routingOnlineFresh"),
            everyday: store_pref(app, "routingOnlineEveryday"),
            hard: store_pref(app, "routingOnlineHard"),
            hard_code: store_pref(app, "routingOnlineHardCode"),
            hard_general: store_pref(app, "routingOnlineHardGeneral"),
            agent: store_pref(app, "routingOnlineAgent"),
            plan: store_pref(app, "routingOnlinePlanning"),
        }
    }
}

/// "Models automatic routing may use" (Settings > Routing, and the switch
/// on each Online Models card). settings.json `routingAutoAllow` holds only
/// what the person changed: `{providers: {id: bool}, models: {id: bool}}`.
/// A model's own switch wins, then its provider's, then the catalog's
/// default for the provider (the providers block of /v1/models); a provider
/// the catalog does not describe is allowed.
pub(crate) fn auto_allowed(
    model_id: &str,
    provider: Option<&str>,
    model_switches: &std::collections::HashMap<String, bool>,
    provider_switches: &std::collections::HashMap<String, bool>,
    providers: &[crate::flowsta::OnlineProvider],
) -> bool {
    let id = model_id.strip_prefix("online:").unwrap_or(model_id);
    if let Some(on) = model_switches.get(id) {
        return *on;
    }
    let Some(p) = provider else { return true };
    if let Some(on) = provider_switches.get(p) {
        return *on;
    }
    providers.iter().find(|x| x.id == p).map_or(true, |x| x.auto_default)
}

/// The person's switches from settings.json (model ids without "online:").
pub(crate) fn auto_switches(
    app: &AppHandle,
) -> (std::collections::HashMap<String, bool>, std::collections::HashMap<String, bool>) {
    use tauri_plugin_store::StoreExt;
    let v = app.store("settings.json").ok().and_then(|s| s.get("routingAutoAllow")).unwrap_or_default();
    let map = |k: &str| -> std::collections::HashMap<String, bool> {
        v.get(k)
            .and_then(|o| o.as_object())
            .map(|o| {
                o.iter()
                    .filter_map(|(id, on)| on.as_bool().map(|b| (id.strip_prefix("online:").unwrap_or(id).to_string(), b)))
                    .collect()
            })
            .unwrap_or_default()
    };
    (map("models"), map("providers"))
}

/// The online models automatic routing may choose from: the allowed ones
/// that are not paused (Pause on an Online Models card), plus every model
/// the person picked by name - an explicit pick is theirs to use whatever
/// the switches say. None when the catalog is unreachable.
pub(crate) async fn routing_models(app: &AppHandle, picks: &[Option<&str>]) -> Option<Vec<crate::flowsta::OnlineModel>> {
    routing_models_with(app, picks, false).await
}

/// routing_models for a single chat turn, without the models the proxy
/// flags as failing right now (unless picked by name). Agent sessions do
/// not use it: a health change must not switch a session's model midway.
pub(crate) async fn routing_models_now(app: &AppHandle, picks: &[Option<&str>]) -> Option<Vec<crate::flowsta::OnlineModel>> {
    routing_models_with(app, picks, true).await
}

async fn routing_models_with(app: &AppHandle, picks: &[Option<&str>], skip_failing: bool) -> Option<Vec<crate::flowsta::OnlineModel>> {
    let (models, providers) = crate::flowsta::online_catalog().await.ok()?;
    let (model_switches, provider_switches) = auto_switches(app);
    let paused = paused_models(app);
    let bare = |id: &str| id.strip_prefix("online:").unwrap_or(id).to_string();
    let picked: std::collections::HashSet<String> = picks.iter().flatten().map(|p| bare(p)).collect();
    Some(
        models
            .into_iter()
            .filter(|m| {
                picked.contains(&bare(&m.id))
                    || (!paused.contains(&m.id)
                        && !(skip_failing && m.health.as_deref() == Some("failing"))
                        && auto_allowed(&m.id, m.provider.as_deref(), &model_switches, &provider_switches, &providers))
            })
            .collect(),
    )
}

/// Each catalog model's standing for automatic routing ("online:<id>" ->
/// allowed), by the same rule the router uses - Settings and the Online
/// Models page draw their switches from it.
#[tauri::command]
pub async fn online_auto_allowed(app: AppHandle) -> std::collections::HashMap<String, bool> {
    let Ok((models, providers)) = crate::flowsta::online_catalog().await else { return Default::default() };
    let (model_switches, provider_switches) = auto_switches(&app);
    let paused = paused_models(&app);
    models
        .iter()
        .map(|m| {
            let on = !paused.contains(&m.id)
                && auto_allowed(&m.id, m.provider.as_deref(), &model_switches, &provider_switches, &providers);
            (m.id.clone(), on)
        })
        .collect()
}

/// The catalog's own default for a slot: the first listed model whose
/// routing block names the slot. None when the catalog is silent (older
/// catalog) - the baked defaults below are the floor.
fn catalog_slot_default(models: &[crate::flowsta::OnlineModel], slot: &str) -> Option<String> {
    models
        .iter()
        .find(|m| m.routing.as_ref().is_some_and(|r| r.slots.iter().any(|s| s == slot)))
        .map(|m| m.id.clone())
}

/// Recommended defaults per routing slot. Ids match the proxy catalog; if one
/// is missing (the catalog moved on) selection falls back to the capability
/// registry, so routing never breaks. The Settings page names these same
/// models as "Recommended" - keep the two in sync.
/// These mirror the catalog's slots as seeded 2026-09-25 (Grok 4.7 (Web)
/// took Fresh, GPT-6 Luna took Everyday, GPT-6.3 Astra holds the four hard
/// slots since 2026-12-12, after GPT-6.3 Astra and GPT-6 Astra). The catalog wins whenever it speaks; these are
/// the floor for an older catalog.
pub(crate) const DEFAULT_FRESH: &str = "online:grok-4.7-search";
/// The Everyday slot: frontier-class quality at the lowest price in the
/// catalog - what an ordinary question gets in Online and Offline mode.
pub(crate) const DEFAULT_EVERYDAY: &str = "online:gpt-6-luna";
const DEFAULT_HARD_CODE: &str = "online:gpt-6.3-astra";
const DEFAULT_HARD_GENERAL: &str = "online:gpt-6.3-astra";
/// The agent slot: the strongest proven tool-driver, through the Responses
/// passthrough (forced-tool calls measured ~1.7s with zero reasoning tokens
/// on simple steps - it scales thinking to the step), so the flagship
/// drives projects by default.
const DEFAULT_AGENT: &str = "online:gpt-6.3-astra";
/// Planning leans reasoning; must still drive tools (planners read files).
const DEFAULT_PLAN: &str = "online:gpt-6.3-astra";

/// Pick an online model for one routing decision. Order: the user's explicit
/// choice for this slot (when still in the catalog) → the recommended default
/// → a registry fallback. For a FRESH query the fallback must see live web, so
/// it prefers a **web-search-capable** model (Grok-with-search → Sonar → any
/// per-search-fee → anything). For a difficulty escalation the fallback is the
/// best online model FOR THE TASK via the online capability registry.
fn select_online(
    models: &[crate::flowsta::OnlineModel],
    task: &str,
    fresh: bool,
    pref: Option<&str>,
) -> Option<String> {
    // Ids arrive in two shapes: list_online_models prefixes "online:",
    // stored picks and slot defaults may carry it or not. Normalize BOTH
    // sides - comparing a stripped needle against prefixed ids (or vice
    // versa) silently kills every match and the alphabetical fallback
    // takes over.
    let by_id = |id: &str| {
        let want = id.strip_prefix("online:").unwrap_or(id);
        models
            .iter()
            .find(|m| m.id.strip_prefix("online:").unwrap_or(&m.id) == want)
            .map(|m| m.id.clone())
    };
    let text = |m: &crate::flowsta::OnlineModel| {
        format!("{} {} {}", m.id, m.display_name, m.description).to_lowercase()
    };
    let has_search_fee = |m: &crate::flowsta::OnlineModel| {
        m.pricing.as_ref().and_then(|p| p.search_per_call_usd).is_some()
    };
    // The live-web slot needs a model that can actually search: a stored
    // pick that cannot (a plain chat model) is not honored for fresh turns.
    let search_capable = |id: &str| {
        models.iter().find(|m| m.id == id).map_or(false, |m| {
            let t = text(m);
            m.routing.as_ref().and_then(|r| r.tier.as_deref()) == Some("search")
                || t.contains("search")
                || t.contains("sonar")
                || t.contains("perplexity")
                || has_search_fee(m)
        })
    };
    if let Some(hit) = pref.and_then(|p| by_id(p)) {
        if !fresh || search_capable(&hit) {
            return Some(hit);
        }
        log::info!("[router] live-web pick {hit} cannot search - using the recommended search model");
    }

    if fresh {
        if let Some(hit) = catalog_slot_default(models, "fresh").filter(|id| search_capable(id)) {
            log::debug!("[router] live-web slot from the catalog: {hit}");
            return Some(hit);
        }
        if let Some(hit) = by_id(DEFAULT_FRESH) {
            return Some(hit);
        }
        return models
            .iter()
            .find(|m| {
                let t = text(m);
                t.contains("grok") && (t.contains("search") || has_search_fee(m))
            })
            .or_else(|| {
                models
                    .iter()
                    .find(|m| { let t = text(m); t.contains("sonar") || t.contains("perplexity") })
            })
            .or_else(|| models.iter().find(|m| has_search_fee(m)))
            .or_else(|| models.first())
            .map(|m| m.id.clone());
    }

    let technical = matches!(task, "code" | "math" | "reasoning");
    let catalog_slot = if technical { "hard_code" } else { "hard_general" };
    if let Some(hit) = catalog_slot_default(models, catalog_slot).or_else(|| catalog_slot_default(models, "hard")) {
        log::debug!("[router] {catalog_slot} slot from the catalog: {hit}");
        return Some(hit);
    }
    let slot_default = if technical { DEFAULT_HARD_CODE } else { DEFAULT_HARD_GENERAL };
    if let Some(hit) = by_id(slot_default) {
        return Some(hit);
    }
    models.iter().max_by_key(|m| online_rank(m, task)).map(|m| m.id.clone())
}

/// How many of our own questions a model may miss before its grade for a job
/// counts one lower. The best models miss none to two of 36.
const MEASURED_MISSES_ALLOWED: u16 = 2;

/// The order of online models for a job when no slot names one (the slot's
/// model is not among those the person lets automatic routing use): the
/// grade for the job, one lower when the model clearly missed on our own
/// questions; then the share it got right (a model never asked comes after
/// one that was); then the cheaper to have answered them.
fn online_rank(m: &crate::flowsta::OnlineModel, task: &str) -> (u8, u32, i64) {
    let grade = crate::model_caps::online_caps_of(m).by_task(task);
    match m.routing.as_ref().and_then(|r| r.measured.as_ref()) {
        Some(d) => (
            if d.right + MEASURED_MISSES_ALLOWED < d.of { grade.saturating_sub(1) } else { grade },
            1 + d.right as u32 * 1000 / d.of as u32,
            d.cost_usd.map_or(i64::MIN, |c| -((c * 1_000_000.0) as i64)),
        ),
        None => (grade, 0, i64::MIN),
    }
}

/// Online model for an agent session: the user's slot pick -> the default
/// tool-driver -> the best agent-capable model by the online registry. A
/// tools-blind model is never returned - a broken session is worse than none.
fn select_online_agent(
    models: &[crate::flowsta::OnlineModel],
    pref: Option<&str>,
) -> Option<String> {
    select_online_agent_slot(models, pref, "agent")
}

/// The tool-driver for a slot ("agent" | "plan"): the user's pick → the
/// catalog's default for the slot (a plan falls back to the catalog's
/// agent) → the baked default → the best tool-capable model listed.
fn select_online_agent_slot(
    models: &[crate::flowsta::OnlineModel],
    pref: Option<&str>,
    slot: &str,
) -> Option<String> {
    let by_id = |id: &str| {
        let want = id.strip_prefix("online:").unwrap_or(id);
        models
            .iter()
            .find(|m| m.id.strip_prefix("online:").unwrap_or(&m.id) == want)
            .map(|m| m.id.clone())
    };
    if let Some(hit) = pref.and_then(|p| by_id(p)) {
        return Some(hit);
    }
    if let Some(hit) = catalog_slot_default(models, slot)
        .or_else(|| if slot == "plan" { catalog_slot_default(models, "agent") } else { None })
    {
        log::debug!("[router] {slot} slot from the catalog: {hit}");
        return Some(hit);
    }
    if let Some(hit) = by_id(if slot == "plan" { DEFAULT_PLAN } else { DEFAULT_AGENT }) {
        return Some(hit);
    }
    models
        .iter()
        .filter(|m| crate::model_caps::online_agent_caps_of(m) >= 6)
        .max_by_key(|m| crate::model_caps::online_agent_caps_of(m))
        .map(|m| m.id.clone())
}

/// The context window the agent should believe for a folder session on
/// this AI: the SERVING model's window, resolved the same deterministic
/// way agent turns route. Local serving keeps the true loaded size
/// (compaction must fire before a real 16k window overflows); online
/// serving takes the catalog's number - Sol is a million-token model, and
/// believing a local 16k there compacted constantly for nothing.
/// The window of the model that will serve this AI's agent turns LOCALLY:
/// a pinned local file, else the agent pick for this kind of work (the
/// same pick the first agent turn makes), sized the way the loader will
/// size it. The running window only when that model is the loaded one.
/// The local file that will serve this AI's agent turns (a pinned local
/// file, else the agent pick for code work); None for an online AI.
pub async fn local_agent_serving_model(app: &AppHandle, ai_model: &str) -> Option<String> {
    if ai_model.starts_with("online:") || ai_model.starts_with("external:") {
        return None;
    }
    if ai_model.ends_with(".gguf") {
        Some(ai_model.to_string())
    } else {
        pick_offline(app, "code", "balanced", true).await.ok()
    }
}

async fn local_agent_window(app: &AppHandle, ai_model: &str, plan: bool) -> u64 {
    let running = crate::llm::current_ctx_size() as u64;
    let serving = if ai_model.ends_with(".gguf") {
        Some(ai_model.to_string())
    } else {
        pick_offline(app, if plan { "reasoning" } else { "code" }, "balanced", true).await.ok()
    };
    let Some(name) = serving else { return running };
    match crate::llm::window_if_loaded(app, &name).await {
        Some((w, loaded)) => {
            log::info!(
                "[agent] {} window {w} from '{name}' ({})",
                if plan { "planning" } else { "agent" },
                if loaded { "loaded now" } else { "sized as the loader will on the first agent turn" }
            );
            w
        }
        None => running,
    }
}

/// `agent_serving_context` with whether the figure is a LOCAL window (the
/// inference server holds a local load to it when the model switches for
/// an agent turn); an online model's window is never held locally.
pub async fn agent_serving_window(
    app: &AppHandle,
    ai_model: &str,
    eagerness: &str,
    plan: bool,
) -> (u64, bool) {
    let local = local_agent_window(app, ai_model, plan).await;
    let catalog_ctx = |models: &[crate::flowsta::OnlineModel], id: &str| -> Option<u64> {
        models
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.context_window)
            .filter(|c| *c > 0)
    };
    if ai_model.starts_with("online:") {
        if let Ok(models) = crate::flowsta::list_online_models().await {
            if let Some(c) = catalog_ctx(&models, ai_model) {
                return (c, false);
            }
        }
        return (local, true);
    }
    if ai_model.starts_with("external:") {
        // The person's server: the window it reported at connect, else a
        // default the harness's overflow handling can live with.
        return (crate::engine::external_ctx_cached(app).unwrap_or(crate::engine::EXTERNAL_CTX_DEFAULT), false);
    }
    let Some(mode) = ai_model.strip_prefix("auto:") else {
        return (local, true); // pinned local model: local truth
    };
    if mode != "online-offline" {
        return (local, true);
    }
    // Mirror route_inner's agent branch: privacy with a capable local model
    // serves locally; otherwise the Agent/Planning slot chain decides.
    let offline_task = if plan { "reasoning" } else { "code" };
    // Same bar as route_inner: the picked local model must be READY for
    // agent work (fast fit, measured speed), not merely installed.
    let offline_ok = match pick_offline(app, offline_task, "balanced", true).await {
        Ok(name) => crate::fit::assess(app).await.iter().any(|f| f.name == name && agent_ready(f)),
        Err(_) => false,
    };
    // The lead set to the person's server: the session is told the
    // server's window.
    if job_place(app, Job::Lead) == JobPlace::Server && !crate::engine::external_models_cached(app).0.is_empty() {
        return (crate::engine::external_ctx_cached(app).unwrap_or(crate::engine::EXTERNAL_CTX_DEFAULT), false);
    }
    if (normalize_share(eagerness) == "local" || lead_at_home(app)) && offline_ok {
        return (local, true);
    }
    {
        let pref = if plan {
            // "Writing a plan first" with no pick of its own is the lead's.
            store_pref(app, "routingOnlinePlanning").or_else(|| store_pref(app, "routingOnlineAgent"))
        } else {
            agent_online_override()
                .or_else(|| store_pref(app, "routingOnlineAgent"))
                .or_else(|| {
                    store_pref(app, "routingOnlineHardCode")
                        .filter(|id| crate::model_caps::online_agent_caps(id) >= 6)
                })
        };
        if let Some(models) = routing_models(app, &[pref.as_deref()]).await {
            if let Some(id) = select_online_agent_slot(&models, pref.as_deref(), if plan { "plan" } else { "agent" }) {
                if let Some(c) = catalog_ctx(&models, &id) {
                    return (c, false);
                }
            }
        }
    }
    (local, true)
}

/// Should simple project side-work (explore subagents) run on the device?
/// Defaults ON - but only takes effect when a capable local model runs
/// COMFORTABLY: green fit (fully on GPU). "Capable and loads" is not
/// enough - a partial-offload model turns every explore fan-out into
/// minutes of critical-path crawl, worse than the cheap online driver it
/// replaces. Free and private when it engages; the leader stays in charge.
/// Documented in the routing explainer.
/// May a search run for an AI on this model setting? A web search is
/// answered by an online search model through the proxy, so it follows the
/// MODEL setting, not the web switch: "Offline Only" (and a pinned local
/// file) never searches; reading a page the AI is pointed at is local and
/// stays with the switch. (10-19: an Offline Only AI's search query
/// went to an online model because the switch was on.)
pub(crate) fn model_may_search(model: &str) -> bool {
    model.starts_with("online:") || model == "auto:online-offline"
}

#[cfg(test)]
mod search_rule_tests {
    use super::model_may_search;
    #[test]
    fn only_a_setting_that_answers_online_may_search() {
        assert!(model_may_search("auto:online-offline"));
        assert!(model_may_search("online:gpt-6.3-astra"));
        assert!(!model_may_search("auto:offline"));
        assert!(!model_may_search("auto:my-hardware"));
        assert!(!model_may_search("Qwen3.5-4B-Opus-Distilled-Q4_K_M.gguf"));
        assert!(!model_may_search(""));
    }
}

pub async fn device_subagents_enabled(app: &AppHandle) -> bool {
    if !helpers_at_home(app, Job::Reading) {
        return false;
    }
    if project_pref(app, Job::Reading) != ServerPref::Device && worker_server_pick(app).is_some() {
        return true;
    }
    crate::fit::assess(app)
        .await
        .iter()
        .any(|f| crate::model_caps::agent_caps(&f.name) >= DEVICE_WORKER_BAR && agent_ready(f))
}

/// The agent grade a model on the person's own hardware needs before the
/// HANDS-ON steps of a project (file changes, builds, tests) are given to
/// it. Reading and searching ask for 6; changing files asks for more, since
/// a wrong edit costs more than a wrong search. First figure (2026-12-28),
/// to be set from real project runs.
pub const HANDS_BAR: u8 = 8;

/// Where a hands-on helper runs on the person's own hardware.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HandsPlace {
    Device(String),
    Server(String),
}

/// Which of the person's own machines takes a hands-on helper, from what
/// each can offer now (a model at `HANDS_BAR` or above, with its grade) and
/// Settings > Routing "Project work runs on". On Auto the stronger model
/// wins and this computer wins a tie (no trip over the network). None =
/// neither qualifies: the helper takes the leader's route, as before.
pub(crate) fn hands_place(pref: ServerPref, device: Option<(String, u8)>, server: Option<(String, u8)>) -> Option<HandsPlace> {
    let device = device.filter(|(_, g)| *g >= HANDS_BAR);
    let server = server.filter(|(_, g)| *g >= HANDS_BAR);
    match pref {
        ServerPref::Device => device.map(|(m, _)| HandsPlace::Device(m)),
        ServerPref::Server => server.map(|(m, _)| HandsPlace::Server(m)),
        ServerPref::Auto => match (device, server) {
            (Some((d, dg)), Some((s, sg))) => Some(if sg > dg { HandsPlace::Server(s) } else { HandsPlace::Device(d) }),
            (Some((d, _)), None) => Some(HandsPlace::Device(d)),
            (None, Some((s, _))) => Some(HandsPlace::Server(s)),
            (None, None) => None,
        },
    }
}

/// The model on this computer a hands-on helper would use: graded at
/// `HANDS_BAR` or above for agent work, a fast fit here, not paused. The
/// loaded model wins among equals, so no load is paid for nothing.
pub(crate) async fn hands_local_pick(app: &AppHandle, loaded: Option<&str>) -> Option<(String, u8)> {
    let paused = paused_models(app);
    crate::fit::assess(app)
        .await
        .iter()
        .filter(|f| !paused.contains(&f.name) && f.agent_template_ok && agent_ready(f))
        // Bounded by size, as every local grade is: a small model named
        // for coding is not given a project's file changes on its name.
        // A file whose size the header cannot tell gets no ceiling from
        // `size_capped`, so it is left out here.
        .filter(|f| f.params_b > 0.0)
        .map(|f| (f.name.clone(), size_capped(crate::model_caps::agent_caps(&f.name), f.params_b)))
        .filter(|(_, g)| *g >= HANDS_BAR)
        .max_by_key(|(name, g)| (*g, loaded == Some(name.as_str())))
}

/// The model on the person's own server a hands-on helper would use: a
/// family we recognize, graded at `HANDS_BAR` or above. From the cached
/// list; whether the server answers is asked per call.
pub(crate) fn hands_server_pick(app: &AppHandle) -> Option<(String, u8)> {
    let (ext_models, _) = crate::engine::external_models_cached(app);
    best_agent_external(&ext_models, HANDS_BAR)
}

/// The agent grade reading and searching helpers ask of a model.
pub const DEVICE_WORKER_BAR: u8 = 6;

/// The model on the person's own server a reading and searching helper
/// would use when this computer cannot take it.
pub(crate) fn worker_server_pick(app: &AppHandle) -> Option<(String, u8)> {
    let (ext_models, _) = crate::engine::external_models_cached(app);
    best_agent_external(&ext_models, DEVICE_WORKER_BAR)
}

/// The server's best model for agent work at `bar` or above. A name we do
/// not recognize is never given a project's work on its name alone, and
/// the grade is bounded by the size the name states, as a local file's is
/// by its header ("Qwen2.5-Coder-1.5B" is a coder by name and too small to
/// be given file changes). For hands-on work a name that states no size
/// is left out.
fn best_agent_external(models: &[String], bar: u8) -> Option<(String, u8)> {
    models
        .iter()
        .filter(|id| crate::model_caps::known_caps(id).is_some())
        .filter_map(|id| {
            let size = params_b_in_name(id);
            if bar >= HANDS_BAR && size <= 0.0 {
                return None;
            }
            Some((id.clone(), size_capped(crate::model_caps::agent_caps(id), size)))
        })
        .filter(|(_, g)| *g >= bar)
        .max_by_key(|(_, g)| *g)
}

/// The parameter count a model's name states, in billions: the largest
/// "<number>B" part ("Qwen3-Coder-30B-A3B" is 30; the "A3B" is the active
/// share and "E4B" an edition, neither a size). 0 when the name states none.
pub(crate) fn params_b_in_name(name: &str) -> f64 {
    name.to_lowercase()
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
        .filter_map(|part| part.strip_suffix('b')?.parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n > 0.0 && *n < 2000.0)
        .fold(0.0, f64::max)
}

/// Where hands-on helpers would run when a project session opens, or None
/// when the switch is off or nothing on the person's own hardware
/// qualifies (then they inherit the leader's model, as before).
pub async fn hands_place_at_open(app: &AppHandle) -> Option<HandsPlace> {
    if !helpers_at_home(app, Job::Hands) {
        return None;
    }
    let pref = project_pref(app, Job::Hands);
    let loaded = app.state::<crate::llm::LLMState>().first().current_model.lock().await.clone();
    let device = if pref == ServerPref::Server { None } else { hands_local_pick(app, loaded.as_deref()).await };
    let server = if pref == ServerPref::Device { None } else { hands_server_pick(app) };
    hands_place(pref, device, server)
}

/// A slot preference from the Rust-readable settings store (mirrored there
/// by the Settings page so non-webview callers see user choices).
/// Models the user PAUSED on the models pages (mirrored from the
/// frontend's localStorage into the store on every change + at launch).
/// Pause hides a model from every chooser; the router honors it too -
/// "hide it from me" and "don't hand it to me" are the same intent.
/// The user's preferred offline model for health questions (Settings >
/// Routing). Empty/absent = no explicit choice - ranking decides (the
/// medical specialist wins by capability when installed).
fn medical_preferred_model(app: &AppHandle) -> Option<String> {
    use tauri_plugin_store::StoreExt;
    let store = app.store("settings.json").ok()?;
    store
        .get("medicalPreferredModel")
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|s| !s.is_empty())
}

pub(crate) fn paused_models(app: &AppHandle) -> std::collections::HashSet<String> {
    use tauri_plugin_store::StoreExt;
    let Ok(store) = app.store("settings.json") else { return Default::default() };
    store
        .get("pausedModels")
        .and_then(|v| v.as_array().cloned())
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// Boolean settings mirrored from the frontend (stored as "true"/"false"
/// strings or JSON bools). Absent = false.
pub(crate) fn store_pref_bool(app: &AppHandle, key: &str) -> bool {
    use tauri_plugin_store::StoreExt;
    let Ok(store) = app.store("settings.json") else { return false };
    match store.get(key) {
        Some(v) => v.as_bool().unwrap_or_else(|| v.as_str() == Some("true")),
        None => false,
    }
}

pub(crate) fn store_pref(app: &AppHandle, key: &str) -> Option<String> {
    use tauri_plugin_store::StoreExt;
    let store = app.store("settings.json").ok()?;
    store
        .get(key)
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
}

/// Can any runnable model on this device hold `need` tokens - at the
/// context it runs at, or at a rung it could grow to (the same test
/// `ensure_context` applies before a send)?
async fn local_can_hold(app: &AppHandle, need: u64) -> bool {
    let runnable: Vec<crate::fit::ModelFit> = crate::fit::assess(app)
        .await
        .into_iter()
        .filter(|f| !matches!(f.fit, crate::fit::Fit::Red))
        .collect();
    if runnable.is_empty() {
        return false;
    }
    if runnable.iter().any(|f| f.context_runtime >= need) {
        return true;
    }
    let Ok(dir) = crate::llm::get_models_dir(app) else {
        return false;
    };
    let sys = sysinfo::System::new_with_specifics(
        sysinfo::RefreshKind::nothing().with_memory(sysinfo::MemoryRefreshKind::everything()),
    );
    let total_ram_gb = sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let free_vram_gb = crate::llm::available_vram_mib(app).await.map(|m| m as f64 / 1024.0);
    for f in runnable {
        let path = dir.join(&f.name);
        let Ok(meta) = crate::gguf::read_meta(&path) else { continue };
        // Every part of a model in several parts, not the first alone.
        let size = crate::fit::model_bytes_on_disk(&path, &meta);
        if size == 0 {
            continue;
        }
        if crate::fit::ctx_for_need(&meta, size, total_ram_gb, free_vram_gb, need).is_some() {
            return true;
        }
    }
    false
}

/// An online model whose context holds `need` tokens: the user's slot pick
/// when it does, else the best general pick among those that do.
async fn pick_online_holding(app: &AppHandle, need: u64, task: &str, difficulty: &str, hard: Option<&str>, everyday: Option<&str>) -> Option<String> {
    let models = routing_models_now(app, &[hard, everyday]).await?;
    select_online_holding(&models, need, task, difficulty, hard, everyday)
}

/// The online model for a turn too long for any model on this device
/// (pure). Length is not difficulty: the Everyday model takes it when its
/// window holds the turn, and the Hard chooser only when the question was
/// judged hard or nothing cheaper holds it (every long message went to the
/// Hard model, the audit of 2026-12-29).
pub(crate) fn select_online_holding(
    models: &[crate::flowsta::OnlineModel],
    need: u64,
    task: &str,
    difficulty: &str,
    hard: Option<&str>,
    everyday: Option<&str>,
) -> Option<String> {
    let roomy: Vec<crate::flowsta::OnlineModel> = models.iter().filter(|m| m.context_window >= need).cloned().collect();
    if roomy.is_empty() {
        return None;
    }
    if difficulty != "hard" {
        if let Some(m) = select_online_everyday(&roomy, everyday) {
            return Some(m.id);
        }
    }
    select_online(&roomy, task, false, hard)
}

/// Whether a follow-up keeps the online model that answered the turn
/// before (pure). The live-web model keeps its follow-ups (they need the live
/// web too) and so does the Everyday model (nothing is cheaper). Any other
/// model - the Hard pick, or one the person asked for once with "Try this
/// answer online" - keeps only a turn with no subject of its own ("tell me
/// more", "why?"). "And what is the capital of France?" is a new question:
/// it is routed afresh, and comes back to the Hard model only when it is
/// judged hard itself (the audit of 2026-12-29).
pub(crate) fn followup_keeps_model(query: &str, prev_is_search: bool, prev_is_everyday: bool) -> bool {
    prev_is_search || prev_is_everyday || crate::memory_prompt::has_no_subject(query)
}

async fn pick_online(app: &AppHandle, task: &str, fresh: bool, pref: Option<&str>) -> Option<String> {
    let models = routing_models_now(app, &[pref]).await?;
    select_online(&models, task, fresh, pref)
}

/// Follow-up inheritance (see is_followup). Returns the decision when the
/// turn is a same-topic follow-up with usable history, else None so the
/// normal ladder runs.
async fn inherit_followup(
    app: &AppHandle,
    query: &str,
    query_vec: Option<&[f32]>,
    task: &str,
    lean: &str,
    turn_tokens: Option<u32>,
    prev: &PrevTurn,
    picks: &OnlinePicks,
    may_go_online: bool,
) -> Option<RouteResult> {
    let prev_side = prev.side.as_deref()?;
    // The turn before was answered online, and this one may not be: the
    // AI was set to Offline Only since, or the plan ended. A follow-up
    // inherits a side only where that side is still allowed (found by the
    // promises table, 2026-12-29: "tell me more" after an online turn went
    // online on an Offline Only AI).
    if prev_side == "online" && !may_go_online {
        return None;
    }
    if !is_followup(query) || looks_time_sensitive(query) || (!prev.web_off && crate::memory_prompt::asks_for_the_web(query)) {
        return None;
    }
    if let (Some(pv), Some(qv)) = (prev.vec.as_deref(), query_vec) {
        if !pv.is_empty() && !qv.is_empty() && cosine(qv, pv) < FOLLOWUP_TOPIC_MIN {
            log::info!("[router] follow-up wording but the topic moved - routing afresh");
            return None;
        }
    }
    let prev_task = prev.task.as_deref().filter(|t| !t.is_empty()).unwrap_or(task);
    match prev_side {
        "online" => {
            let models = crate::flowsta::list_online_models().await.ok()?;
            let by_id = |id: &str| {
                let want = id.strip_prefix("online:").unwrap_or(id);
                models.iter().find(|m| m.id.strip_prefix("online:").unwrap_or(&m.id) == want).map(|m| m.id.clone())
            };
            // The same model when it is still there; else the slot for the
            // previous task (a search model stays a search model).
            let same = prev.model.as_deref().and_then(by_id);
            if let Some(kept) = same.as_deref() {
                let bare = |id: &str| id.strip_prefix("online:").unwrap_or(id).to_string();
                // The model that answers the live web now. A strong model
                // that can also search is not one by that alone: GPT-6.3
                // Astra has a search price in the catalog, and a new
                // question after a hard answer stayed on it (the routing
                // spend check, 2026-12-29).
                let web_now = pick_online(app, prev_task, true, picks.fresh.as_deref()).await;
                let is_search = web_now.as_deref().is_some_and(|w| bare(w) == bare(kept));
                // The web switch was turned off since: a follow-up does not
                // stay on the model that searches.
                if prev.web_off && (is_search || models.iter().find(|m| bare(&m.id) == bare(kept)).is_some_and(is_search_model)) {
                    log::info!("[router] a follow-up to a search, with the web switch off now - routing afresh");
                    return None;
                }
                let is_everyday = pick_online_everyday(app, picks.everyday.as_deref()).await.is_some_and(|(id, _)| bare(&id) == bare(kept));
                if !followup_keeps_model(query, is_search, is_everyday) {
                    log::info!("[router] a follow-up with a subject of its own, after a stronger model - routing afresh");
                    return None;
                }
            }
            let model = match same {
                Some(m) => m,
                None => {
                    let pool = routing_models_now(app, &[picks.fresh.as_deref(), picks.everyday.as_deref(), picks.hard.as_deref()]).await?;
                    orphaned_followup_model(&pool, prev.model.as_deref(), prev_task, picks)?
                }
            };
            Some(RouteResult { think: None, model, reason: "online: continuing the conversation".to_string() })
        }
        "device" => {
            let pick = pick_offline_detail(app, prev_task, lean, false, turn_tokens).await.ok()?;
            // The model that answered, when it still runs here; else the
            // best for the previous task.
            let model = match prev.model.as_deref() {
                Some(m) if crate::fit::assess(app).await.iter().any(|f| f.name == m && f.fit.tier() > 0) => m.to_string(),
                _ => pick.name,
            };
            Some(RouteResult { think: None, model, reason: "kept on your device: continuing the conversation".to_string() })
        }
        _ => None,
    }
}

/// The Everyday slot's model. Order: the user's pick → the recommended
/// default → the cheapest priced chat model that is not a search model →
/// None (the device answers). Deliberately never the Hard slot: an absent
/// Everyday default must not cost Hard-slot prices.
fn select_online_everyday(
    models: &[crate::flowsta::OnlineModel],
    pref: Option<&str>,
) -> Option<crate::flowsta::OnlineModel> {
    let by_id = |id: &str| {
        let want = id.strip_prefix("online:").unwrap_or(id);
        models
            .iter()
            .find(|m| m.id.strip_prefix("online:").unwrap_or(&m.id) == want)
            .cloned()
    };
    if let Some(hit) = pref.and_then(|p| by_id(p)) {
        return Some(hit);
    }
    if let Some(hit) = catalog_slot_default(models, "everyday").and_then(|id| by_id(&id)) {
        log::debug!("[router] everyday slot from the catalog: {}", hit.id);
        return Some(hit);
    }
    if let Some(hit) = by_id(DEFAULT_EVERYDAY) {
        return Some(hit);
    }
    let is_search = |m: &crate::flowsta::OnlineModel| {
        let t = format!("{} {} {}", m.id, m.display_name, m.description).to_lowercase();
        m.routing.as_ref().and_then(|r| r.tier.as_deref()) == Some("search")
            || t.contains("search")
            || t.contains("sonar")
            || t.contains("perplexity")
            || m.pricing.as_ref().and_then(|p| p.search_per_call_usd).is_some()
    };
    let cost = |m: &crate::flowsta::OnlineModel| {
        m.pricing.as_ref().map(|p| p.input_per_mtok + p.output_per_mtok)
    };
    // What our own questions cost on the model, thinking included: a model
    // with a low price per token can write eight times as many.
    let measured_cost = |m: &crate::flowsta::OnlineModel| m.routing.as_ref().and_then(|r| r.measured.as_ref()).and_then(|d| d.cost_usd);
    let cheapest = |pool: Vec<&crate::flowsta::OnlineModel>| {
        // Measured cost when every candidate has one (the two figures are
        // not comparable with each other), else the list price.
        let by_measure = !pool.is_empty() && pool.iter().all(|m| measured_cost(m).is_some());
        let of = |m: &crate::flowsta::OnlineModel| if by_measure { measured_cost(m) } else { cost(m) };
        pool.into_iter()
            .min_by(|a, b| {
                of(a)
                    .unwrap_or(f64::MAX)
                    .partial_cmp(&of(b).unwrap_or(f64::MAX))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .cloned()
    };
    // The cheapest CAPABLE chat model - on the Chat shelf, 7+ overall - else
    // the cheapest non-search model at all. Price alone picked a coding-only
    // model for "why do cats purr" once the everyday tier's other models
    // were off for automatic routing (fallback e2e, 2026-10-17).
    let priced: Vec<&crate::flowsta::OnlineModel> = models.iter().filter(|m| !is_search(m) && cost(m).is_some()).collect();
    cheapest(
        priced
            .iter()
            .copied()
            .filter(|m| m.categories.iter().any(|c| c == "chat") && crate::model_caps::online_caps_of(m).overall >= 7)
            .collect(),
    )
    .or_else(|| cheapest(priced))
}

/// The Everyday model and its capability scores (for the as-good rung).
/// A follow-up whose previous online model has left the catalog: the slot
/// this kind of turn would get. Search stays search; an ordinary question
/// goes to the Everyday chooser (it went through the Hard chooser, which -
/// with no Everyday pick of the person's - landed every such follow-up on
/// the flagship); a code, maths or reasoning turn keeps its task's chooser.
pub(crate) fn orphaned_followup_model(
    models: &[crate::flowsta::OnlineModel],
    prev_model: Option<&str>,
    prev_task: &str,
    picks: &OnlinePicks,
) -> Option<String> {
    let was_search = prev_model.is_some_and(|m| m.contains("search") || m.contains("sonar"));
    if was_search {
        select_online(models, prev_task, true, picks.fresh.as_deref())
    } else if prev_task == "general" {
        select_online_everyday(models, picks.everyday.as_deref()).map(|m| m.id.clone())
    } else {
        select_online(models, prev_task, false, picks.hard.as_deref())
    }
}

async fn pick_online_everyday(app: &AppHandle, pref: Option<&str>) -> Option<(String, crate::model_caps::Caps)> {
    let models = routing_models_now(app, &[pref]).await?;
    let m = select_online_everyday(&models, pref)?;
    Some((m.id.clone(), crate::model_caps::online_caps_of(&m)))
}

/// Should the connected external server take this query instead of the
/// local pick? Pure decision (unit-tested): the external model wins only
/// when its capability is RECOGNIZED and beats the local best by
/// `SWITCH_MARGIN` (the beefier-box case), or when nothing local runs at
/// all (rescue). With capabilities within the margin, `lean == "speed"`
/// defers to the external only when its measured speed is known and beats
/// the local estimate. Unknown external families never win on confidence.
fn external_beats_local(
    lean: &str,
    local_best_cap: Option<u8>,
    external_cap: Option<u8>,
    external_tps: Option<f64>,
    local_tps_estimate: Option<f64>,
) -> bool {
    let Some(ext) = external_cap else { return local_best_cap.is_none() };
    match local_best_cap {
        None => true, // nothing local runs — any recognized external is a rescue
        Some(local) => {
            if ext >= local.saturating_add(SWITCH_MARGIN) {
                return true;
            }
            if lean == "speed" && ext + SWITCH_MARGIN > local {
                if let (Some(et), Some(lt)) = (external_tps, local_tps_estimate) {
                    return et > lt;
                }
            }
            false
        }
    }
}

/// Best external candidate for a task from the cached scan: highest
/// RECOGNIZED capability (unknown families are skipped — they can still be
/// picked explicitly, never confidently by the router).
fn best_external(models: &[String], task: &str) -> Option<(String, u8)> {
    models
        .iter()
        .filter_map(|id| {
            crate::model_caps::known_caps(id).map(|c| (id.clone(), c.by_task(task)))
        })
        .max_by_key(|(_, cap)| *cap)
}

/// What the person chose for chat when their own server is connected
/// (Settings, Routing, "Your server"): the stronger model wins, never the
/// server, or the server whenever it answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServerPref {
    Auto,
    Device,
    Server,
}

/// One job on Settings > Routing, "Where each job runs". The chat jobs
/// that go online by a pick keep that pick in their own keys
/// (routingOnline...); these are the jobs a person can also send to this
/// computer or to their server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Job {
    Everyday,
    Hard,
    Lead,
    Reading,
    Hands,
    Review,
}

impl Job {
    fn key(self) -> &'static str {
        match self {
            Job::Everyday => "routingPlaceEveryday",
            Job::Hard => "routingPlaceHard",
            Job::Lead => "routingPlaceLead",
            Job::Reading => "routingPlaceReading",
            Job::Review => "routingPlaceReview",
            Job::Hands => "routingPlaceHands",
        }
    }
}

/// What the person chose for a job: nothing (Recommended), this computer,
/// their server, or, for a project's helpers, the lead's own model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JobPlace {
    Recommended,
    Device,
    Server,
    Lead,
}

pub(crate) fn job_place_of(stored: Option<&str>) -> JobPlace {
    match stored {
        Some("device") => JobPlace::Device,
        Some("server") => JobPlace::Server,
        Some("lead") => JobPlace::Lead,
        _ => JobPlace::Recommended,
    }
}

pub(crate) fn job_place(app: &AppHandle, job: Job) -> JobPlace {
    job_place_of(store_pref(app, job.key()).as_deref())
}

/// This computer or the server for one project job: the job's own choice,
/// else the one setting for all project work.
pub(crate) fn project_pref_of(place: JobPlace, all: ServerPref) -> ServerPref {
    match place {
        JobPlace::Device => ServerPref::Device,
        JobPlace::Server => ServerPref::Server,
        _ => all,
    }
}

pub(crate) fn project_pref(app: &AppHandle, job: Job) -> ServerPref {
    project_pref_of(job_place(app, job), server_pref(store_pref(app, "projectServerPref").as_deref()))
}

/// Whether a project's helpers for a job may run on the person's own
/// hardware. "The lead's model" says no; this computer or the server says
/// yes; Recommended follows the switch from before the job list (on unless
/// the person turned it off).
pub(crate) fn helpers_at_home_of(place: JobPlace, old_switch: Option<&str>) -> bool {
    match place {
        JobPlace::Lead => false,
        JobPlace::Device | JobPlace::Server => true,
        JobPlace::Recommended => old_switch != Some("0"),
    }
}

fn helpers_at_home(app: &AppHandle, job: Job) -> bool {
    helpers_at_home_of(job_place(app, job), store_pref(app, "routingProjectDeviceSubagents").as_deref())
}

/// Whether a project's lead stays on the person's own hardware when a
/// model there can lead: their choice for the job, or the cost-saver
/// switch from before the job list.
pub(crate) fn lead_at_home_of(place: JobPlace, old_switch: Option<&str>) -> bool {
    matches!(place, JobPlace::Device | JobPlace::Server) || old_switch == Some("1")
}

fn lead_at_home(app: &AppHandle) -> bool {
    lead_at_home_of(job_place(app, Job::Lead), store_pref(app, "routingProjectThrifty").as_deref())
}

/// The place the person chose for a chat question, when they chose one:
/// the Hard job's for a question judged hard, the Everyday job's for any
/// other. None = Recommended, and the dial decides.
pub(crate) fn chat_place_of(difficulty: &str, everyday: JobPlace, hard: JobPlace) -> Option<ServerPref> {
    match if difficulty == "hard" { hard } else { everyday } {
        JobPlace::Device => Some(ServerPref::Device),
        JobPlace::Server => Some(ServerPref::Server),
        _ => None,
    }
}

/// The model on the person's server that leads a project, when the server
/// has one and answers.
async fn server_lead_pick(app: &AppHandle, task: &str) -> Option<String> {
    let (ext_models, _) = crate::engine::external_models_cached(app);
    let id = best_external(&ext_models, task).map(|(id, _)| id).or_else(|| ext_models.first().cloned())?;
    crate::engine::external_reachable(app).await.then_some(id)
}

/// The model the web search tool asks: the person's pick for "Needs
/// current information" when it can search, else the recommended one.
pub(crate) async fn search_model_now(app: &AppHandle) -> String {
    pick_online(app, "general", true, store_pref(app, "routingOnlineFresh").as_deref()).await.unwrap_or_else(|| DEFAULT_FRESH.to_string())
}

pub(crate) fn server_pref(stored: Option<&str>) -> ServerPref {
    match stored {
        Some("device") => ServerPref::Device,
        Some("server") => ServerPref::Server,
        _ => ServerPref::Auto,
    }
}

/// A server that wrote at least this fast when it was connected answers
/// an everyday question without a wait worth going online for.
const SERVER_FAST_TPS: f64 = 10.0;

/// The server model that takes an offline chat turn, with the reason, or
/// none when this computer answers. `local` is the model that would answer
/// here: its grade for the task and its measured speed.
fn server_takes(pref: ServerPref, lean: &str, models: &[String], task: &str, local: Option<(u8, Option<f64>)>, server_tps: Option<f64>) -> Option<(String, &'static str)> {
    if models.is_empty() || pref == ServerPref::Device {
        return None;
    }
    let best = best_external(models, task);
    if pref == ServerPref::Server {
        // Their word: any model of the server's, a recognized one first.
        return best.map(|(id, _)| id).or_else(|| models.first().cloned()).map(|id| (id, "your server: you chose it for chat"));
    }
    let Some((local_cap, local_tps)) = local else {
        // Nothing here runs: the server is the rescue, recognized or not.
        return best.map(|(id, _)| id).or_else(|| models.first().cloned()).map(|id| (id, "your server: no local model fits"));
    };
    let (id, cap) = best?;
    if cap >= local_cap.saturating_add(SWITCH_MARGIN) {
        return Some((id, "your server: stronger for this task"));
    }
    external_beats_local(lean, Some(local_cap), Some(cap), server_tps, local_tps).then_some((id, "your server: faster for this task"))
}

/// Is the person's server as good as the everyday online model for an
/// easy question? The same rule as for a model on this computer
/// (`local_wins`): a recognized model, measured fast enough.
fn server_as_good(share: &str, difficulty: &str, server_cap: Option<u8>, server_tps: Option<f64>, everyday_cap: u8) -> bool {
    easy_enough(share, difficulty) && server_tps.is_some_and(|t| t >= SERVER_FAST_TPS) && server_cap.is_some_and(|c| local_wins(share, c, everyday_cap))
}

/// Resolve an Auto mode to a concrete model for this query.
/// `mode` = `"offline"` | `"online-offline"` | `"my-hardware"` (this device
/// plus the user's connected server — never the online proxy). `eagerness`
/// tunes the online FRESHNESS threshold only: `"privacy"` | `"balanced"` |
/// `"freshness"`.
/// `lean` biases the offline pick (`"speed"` | `"balanced"` | `"quality"`).
/// Difficulty escalation is inherent to online-offline mode: choosing the
/// mode IS the consent to go online when it helps, so a hard query always
/// may use a stronger online model. `picks` carries the user's per-slot
/// online model overrides (Settings → Routing).
/// The live routing ledger: the last decisions with reasons, for the
/// Settings transparency view. The DURABLE audit is per answer in the
/// Holochain transcript (routing_reason/routing_task in provenance) - this
/// is just a fast window onto recent activity.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct RoutingDecision {
    pub at_ms: i64,
    pub model: String,
    pub reason: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub share: String,
    #[serde(default)]
    pub task: String,
    #[serde(default)]
    pub difficulty: String,
    /// "online" | "device" | "server"
    #[serde(default)]
    pub side: String,
    #[serde(default)]
    pub think: Option<bool>,
    /// Learned adjustments were in effect for this decision.
    #[serde(default)]
    pub adjusted: bool,
    /// The person asked for a web search right after an answer from this
    /// device: that question should have gone online (`missed_search`).
    #[serde(default)]
    pub missed_search: bool,
}

/// "Please search the web", and nothing else, straight after an answer from
/// this device. The question before it needed the web and was not seen to.
fn missed_search(mode: &str, query: &str, prev: &PrevTurn) -> bool {
    mode == "online-offline" && !prev.web_off && !prev.health && prev.side.as_deref() == Some("device") && crate::memory_prompt::only_asks_for_the_web(query)
}

/// How often that happened, for a diagnostic report: numbers only, never
/// what was asked. `None` when nothing was decided yet.
pub(crate) fn missed_searches_line(log: &[RoutingDecision]) -> Option<String> {
    if log.is_empty() {
        return None;
    }
    let missed = log.iter().filter(|d| d.missed_search).count();
    let unknown = log.iter().filter(|d| d.reason == DID_NOT_KNOW_SEARCHED || d.reason == DID_NOT_KNOW_ASKED).count();
    Some(format!("Of the last {}: a web search asked for right after an answer from this device {missed}, the device said it did not know and the question went online {unknown}", log.len()))
}

pub(crate) fn missed_searches(app: &AppHandle) -> Option<String> {
    missed_searches_line(&read_routing_log(app))
}

/// On-disk ring of real routing decisions (last LOG_KEEP), the source for
/// the Settings line "about N in 10 questions went online" and, later, for
/// per-machine learning. Preview/matrix calls never write here.
const LOG_KEEP: usize = 200;
fn routing_log_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("routing-log.json"))
}
fn read_routing_log(app: &AppHandle) -> Vec<RoutingDecision> {
    routing_log_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}
fn append_routing_log(app: &AppHandle, d: &RoutingDecision) {
    let Some(path) = routing_log_path(app) else { return };
    let mut log = read_routing_log(app);
    log.insert(0, d.clone());
    log.truncate(LOG_KEEP);
    if let Ok(text) = serde_json::to_string(&log) {
        let _ = std::fs::write(path, text);
    }
}

// ── The evidence loop ────────────────────────────────────────────────────
// What the user does with an answer is the only ground truth the router
// gets: "Redo on your device" says the online answer was not worth it,
// "Try this answer online" says the device answer was not good enough,
// regenerate says the answer missed. These land in a local file and move
// two numbers per machine, slowly and within bounds: the as-good margin
// (±1 after 20 verdicts) and a model family's task score (−1 after 10 bad
// verdicts that are a third of its answers). Never across the health gate,
// never a side decision in Offline Only (it may reorder the offline pick).

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct RoutingVerdict {
    pub at_ms: i64,
    /// "redo_device" | "try_online" | "regenerate"
    pub verdict: String,
    pub task: String,
    /// "online" | "device"
    pub side: String,
    pub model: String,
    pub family: String,
}

const FEEDBACK_KEEP: usize = 1000;
fn routing_feedback_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("routing-feedback.json"))
}
fn read_routing_feedback(app: &AppHandle) -> Vec<RoutingVerdict> {
    routing_feedback_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// A stable family key for a model id: online ids as they are (sans
/// prefix); local files by their first two name tokens ("qwen3.5-4b").
pub(crate) fn family_key(model: &str) -> String {
    let m = model.to_lowercase();
    if let Some(id) = m.strip_prefix("online:").or_else(|| m.strip_prefix("external:")) {
        return id.to_string();
    }
    let stem = m.trim_end_matches(".gguf");
    stem.split('-').take(2).collect::<Vec<_>>().join("-")
}

/// Record what the user did with an answer.
#[tauri::command]
pub fn routing_feedback(app: AppHandle, verdict: String, task: String, side: String, model: String) -> Result<(), String> {
    if !matches!(verdict.as_str(), "redo_device" | "try_online" | "regenerate") {
        return Err("unknown verdict".into());
    }
    let path = routing_feedback_path(&app).ok_or("no app data dir")?;
    let mut list = read_routing_feedback(&app);
    list.insert(
        0,
        RoutingVerdict {
            at_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|t| t.as_millis() as i64)
                .unwrap_or(0),
            verdict,
            task,
            side,
            family: family_key(&model),
            model,
        },
    );
    list.truncate(FEEDBACK_KEEP);
    let text = serde_json::to_string(&list).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// Forget what routing has learned on this machine.
#[tauri::command]
pub fn routing_feedback_reset(app: AppHandle) -> Result<(), String> {
    if let Some(p) = routing_feedback_path(&app) {
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

/// The as-good margin shift from redo-vs-try counts. Pure; unit-tested.
pub(crate) fn margin_shift(redo_device: u32, try_online: u32) -> i8 {
    let n = redo_device + try_online;
    if n < 20 {
        return 0;
    }
    let quarter = n / 4;
    if redo_device >= try_online + quarter {
        1
    } else if try_online >= redo_device + quarter {
        -1
    } else {
        0
    }
}

/// A family's task-score shift from bad verdicts on its device answers.
pub(crate) fn family_shift(bad: u32, answers: u32) -> i8 {
    if bad >= 10 && bad * 10 >= answers * 3 {
        -1
    } else {
        0
    }
}

#[derive(Default, Clone)]
pub(crate) struct Adjustments {
    pub margin: i8,
    pub families: std::collections::HashMap<String, i8>,
}
impl Adjustments {
    pub fn any(&self) -> bool {
        self.margin != 0 || self.families.values().any(|v| *v != 0)
    }
    pub fn family(&self, model: &str) -> i8 {
        self.families.get(&family_key(model)).copied().unwrap_or(0)
    }
}

/// What this machine's verdicts say, bounded (see the section comment).
pub(crate) fn learned_adjustments(app: &AppHandle) -> Adjustments {
    let verdicts = read_routing_feedback(app);
    if verdicts.is_empty() {
        return Adjustments::default();
    }
    let redo = verdicts.iter().filter(|v| v.verdict == "redo_device").count() as u32;
    let try_online = verdicts.iter().filter(|v| v.verdict == "try_online").count() as u32;
    let mut families = std::collections::HashMap::new();
    let log = read_routing_log(app);
    let mut fams: std::collections::HashSet<String> = verdicts.iter().map(|v| v.family.clone()).collect();
    fams.retain(|f| !f.is_empty());
    for f in fams {
        let bad = verdicts
            .iter()
            .filter(|v| v.family == f && v.side == "device" && matches!(v.verdict.as_str(), "try_online" | "regenerate"))
            .count() as u32;
        let answers = log.iter().filter(|d| d.side == "device" && family_key(&d.model) == f).count() as u32;
        let shift = family_shift(bad, answers.max(bad));
        if shift != 0 {
            families.insert(f, shift);
        }
    }
    Adjustments { margin: margin_shift(redo, try_online), families }
}

fn shifted(cap: u8, shift: i8) -> u8 {
    (cap as i16 + shift as i16).clamp(0, 10) as u8
}

/// The share of recent real Online-and-Offline decisions that went online.
#[derive(serde::Serialize)]
pub struct OnlineShareRecent {
    pub online: u32,
    pub total: u32,
}

#[tauri::command]
pub fn routing_online_share_recent(app: AppHandle) -> OnlineShareRecent {
    let mut online = 0u32;
    let mut total = 0u32;
    for d in read_routing_log(&app).iter().filter(|d| d.mode == "online-offline").take(50) {
        total += 1;
        if d.side == "online" {
            online += 1;
        }
    }
    OnlineShareRecent { online, total }
}

#[derive(serde::Serialize, Default, Clone, Copy)]
pub struct BreakdownGroup {
    pub requests: u64,
    pub cost_usd: f64,
}

/// "Where your answers came from" (Settings > Routing): the last decisions
/// on this computer, and this plan period's online use by kind of model.
#[derive(serde::Serialize, Default)]
pub struct RoutingBreakdown {
    /// The last routing decisions here (up to the log's 200).
    pub recent_total: u32,
    pub recent_device: u32,
    pub recent_server: u32,
    pub recent_online: u32,
    /// The online ones among them, by the kind of model that answered.
    pub recent_everyday: u32,
    pub recent_hard: u32,
    pub recent_web: u32,
    /// This period online, from the proxy's per-model totals.
    pub everyday: BreakdownGroup,
    pub strong: BreakdownGroup,
    pub search: BreakdownGroup,
    /// At list prices, the period's everyday and strong questions all on
    /// the strongest model: an ESTIMATE (caching, reasoning and answer
    /// length change real costs), shown only labelled as one.
    pub estimate_all_strong_usd: Option<f64>,
    pub strongest_name: Option<String>,
}

/// The kind of model, for the breakdown: search, everyday (the catalog's
/// everyday tier), else strong.
fn breakdown_kind(m: Option<&crate::flowsta::OnlineModel>) -> &'static str {
    match m {
        Some(m) if is_search_model(m) => "search",
        Some(m) if m.routing.as_ref().and_then(|r| r.tier.as_deref()) == Some("everyday") => "everyday",
        _ => "strong",
    }
}

/// The kind of online model one logged decision went to: by the model
/// when the catalog knows it, else by the decision's own words (the log
/// outlives a model's place in the catalog, and is read with no network).
pub(crate) fn decision_kind(m: Option<&crate::flowsta::OnlineModel>, reason: &str) -> &'static str {
    if m.is_some() {
        return breakdown_kind(m);
    }
    let r = reason.to_lowercase();
    if r.contains("current info") || r.contains("up-to-date") || r.contains("web") {
        "search"
    } else if r.contains("hard question") || r.contains("agent work") || r.contains("project") {
        "strong"
    } else {
        "everyday"
    }
}

#[tauri::command]
pub async fn routing_breakdown(app: AppHandle) -> RoutingBreakdown {
    let mut out = RoutingBreakdown::default();
    let catalog = crate::flowsta::list_online_models().await.unwrap_or_default();
    let find = |id: &str| catalog.iter().find(|m| m.id.strip_prefix("online:").unwrap_or(&m.id) == id.strip_prefix("online:").unwrap_or(id));
    for d in read_routing_log(&app) {
        out.recent_total += 1;
        match d.side.as_str() {
            "online" => {
                out.recent_online += 1;
                match decision_kind(find(&d.model), &d.reason) {
                    "search" => out.recent_web += 1,
                    "everyday" => out.recent_everyday += 1,
                    _ => out.recent_hard += 1,
                }
            }
            "server" => out.recent_server += 1,
            _ => out.recent_device += 1,
        }
    }
    let Ok(Some(usage)) = crate::flowsta::flowsta_usage(app.clone()).await else { return out };
    let strongest = routing_models(&app, &[]).await.and_then(|pool| select_online(&pool, "general", false, None)).and_then(|id| find(&id).cloned());
    let mut est = 0.0f64;
    let mut est_tokens = 0u64;
    for (id, u) in &usage.by_model {
        let kind = breakdown_kind(find(id));
        let g = match kind {
            "search" => &mut out.search,
            "everyday" => &mut out.everyday,
            _ => &mut out.strong,
        };
        g.requests += u.requests;
        g.cost_usd += u.cost_usd;
        if kind != "search" {
            if let Some(p) = strongest.as_ref().and_then(|s| s.pricing.as_ref()) {
                est += (u.input_tokens as f64 * p.input_per_mtok + u.output_tokens as f64 * p.output_per_mtok) / 1e6
                    + u.requests as f64 * p.request_fee_usd;
                est_tokens += u.input_tokens + u.output_tokens;
            }
        }
    }
    if est_tokens > 0 {
        out.estimate_all_strong_usd = Some((est * 100.0).round() / 100.0);
        out.strongest_name = strongest.map(|s| s.display_name);
    }
    out
}

static RECENT_DECISIONS: std::sync::OnceLock<std::sync::Mutex<std::collections::VecDeque<RoutingDecision>>> =
    std::sync::OnceLock::new();

fn remember_decision(app: &AppHandle, mode: &str, share: &str, task: &str, difficulty: &str, model: &str, reason: &str, think: Option<bool>, missed_search: bool) {
    let adjusted = learned_adjustments(app).any();
    let side = if model.starts_with("online:") {
        "online"
    } else if model.starts_with("external:") {
        "server"
    } else {
        "device"
    };
    let d = RoutingDecision {
        at_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|t| t.as_millis() as i64)
            .unwrap_or(0),
        model: model.to_string(),
        reason: reason.to_string(),
        mode: mode.to_string(),
        share: share.to_string(),
        task: task.to_string(),
        difficulty: difficulty.to_string(),
        side: side.to_string(),
        think,
        adjusted,
        missed_search,
    };
    let ledger = RECENT_DECISIONS.get_or_init(|| std::sync::Mutex::new(std::collections::VecDeque::new()));
    if let Ok(mut q) = ledger.lock() {
        q.push_front(d.clone());
        q.truncate(20);
    }
    append_routing_log(app, &d);
}

#[tauri::command]
pub fn recent_routing_decisions() -> Vec<RoutingDecision> {
    RECENT_DECISIONS
        .get()
        .and_then(|l| l.lock().ok().map(|d| d.iter().cloned().collect()))
        .unwrap_or_default()
}

/// Session-scoped online-agent override: set when the user accepts the
/// overload offer card ("<model>'s provider is overloaded - use <alt> for
/// this session?"). It wins over the Agent slot for non-planning agent
/// turns, so the user's explicit pick holds for the rest of the workspace
/// session - an accepted card, never a silent switch. Cleared when the
/// workspace closes (and naturally on app restart).
static AGENT_ONLINE_OVERRIDE: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
    std::sync::OnceLock::new();

fn agent_online_override() -> Option<String> {
    AGENT_ONLINE_OVERRIDE
        .get()
        .and_then(|l| l.lock().ok().and_then(|v| v.clone()))
}

pub fn clear_agent_online_override() {
    set_agent_online_override(None);
}

#[tauri::command]
pub fn set_agent_online_override(model: Option<String>) {
    let cell = AGENT_ONLINE_OVERRIDE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut v) = cell.lock() {
        *v = model.filter(|m| !m.is_empty());
    }
    // A pick the person accepted, or none: no stand-in's reason goes with it.
    set_stand_in_why(None);
}

/// Why the session's model is a stand-in ("<A> was busy, so <B> took
/// over"): every later step of the session says it, so the reply does.
static STAND_IN_WHY: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn stand_in_why() -> Option<String> {
    STAND_IN_WHY.lock().ok().and_then(|v| v.clone())
}

fn set_stand_in_why(why: Option<String>) {
    if let Ok(mut v) = STAND_IN_WHY.lock() {
        *v = why;
    }
}

/// The local model agent work would run on right now (quality first among
/// the models that run here) - so a turn that struggled on a PINNED smaller
/// model can name the better one this computer already has.
#[tauri::command]
pub async fn agent_best_local(app: AppHandle) -> Option<String> {
    agent_local_pick(&app, "code", "balanced").await
}

/// A model on this computer, other than `not`, that is able enough to check
/// code and that this computer runs with the room a check needs.
async fn local_reviewer(app: &AppHandle, not: &str) -> Option<String> {
    const ROOM: u64 = 16_384;
    let all = crate::fit::assess(app).await;
    let able = |f: &crate::fit::ModelFit| size_capped(crate::model_caps::caps_for(&f.name).by_task("code"), f.params_b);
    let did = all.iter().find(|f| f.name.eq_ignore_ascii_case(not)).map(able);
    let mut best: Option<(u8, u64, String)> = None;
    for f in all.iter().filter(|f| !f.name.eq_ignore_ascii_case(not) && !matches!(f.fit, crate::fit::Fit::Red)) {
        let cap = able(f);
        // One well below the model that did the work would find fault where
        // there is none: that model checks its own work in a fresh session.
        if !reviews(cap, did) || crate::llm::rung_for_window(app, &f.name, ROOM).await.is_none() {
            continue;
        }
        let rank = (cap, (f.params_b * 10.0) as u64, f.name.clone());
        if best.as_ref().is_none_or(|b| (rank.0, rank.1) > (b.0, b.1)) {
            best = Some(rank);
        }
    }
    best.map(|(_, _, name)| name)
}

/// An online model's name as the app shows it.
pub async fn online_name(app: &AppHandle, model: &str) -> Option<String> {
    let id = model.strip_prefix("online:")?;
    let bare = |m: &str| m.strip_prefix("online:").unwrap_or(m).to_string();
    routing_models_now(app, &[Some(id)]).await?.into_iter().find(|m| bare(&m.id) == id).map(|m| m.display_name)
}

fn reviews(cap: u8, did: Option<u8>) -> bool {
    cap >= 6 && did.is_none_or(|d| cap + 1 >= d)
}

/// Said back instead of a reviewer when nothing on this computer can check
/// the work and an online model could: its name follows. The page asks the
/// person, and only their yes sends anything.
pub const ASK_ONLINE: &str = "ask-online:";

/// Where a check of a turn's changes may run.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum CheckPlace {
    /// On this computer, whatever is found.
    Here,
    /// On this computer; the person may be asked when nothing here can.
    HereOrAsk,
    /// Online: the person chose a model for it, or said yes this time.
    Online,
}

/// A check is never sent online by itself, also when an online model did the
/// work (Eric, 2027-01-02). An AI on Offline Only, and "This computer"
/// chosen for reviewing, are never asked about going online.
fn check_place(offline_only: bool, place: JobPlace, chosen: bool, agreed: bool) -> CheckPlace {
    if offline_only || place == JobPlace::Device {
        CheckPlace::Here
    } else if chosen || agreed {
        CheckPlace::Online
    } else {
        CheckPlace::HereOrAsk
    }
}

/// Who checks a turn's changes (Settings > Routing, "Reviewing changes").
/// On Recommended: a model on this computer other than the one that did the
/// work, else that same one. `agreed`: the person said yes to an online
/// model for this one check.
pub async fn reviewer(app: &AppHandle, ai: &str, did: &str, agreed: bool) -> Result<crate::review::Who, String> {
    let own = crate::inference_server::model_of(app, ai).unwrap_or_default();
    let offline_only = own == "auto:offline" || own == "auto:my-hardware";
    let local = |model: String| crate::review::Who { model, name: None };
    let place = job_place(app, Job::Review);
    if place == JobPlace::Server {
        let (models, _) = crate::engine::external_models_cached(app);
        if let Some(id) = best_external(&models, "code").map(|(id, _)| id).or_else(|| models.first().cloned()) {
            return Ok(crate::review::Who { model: format!("external:{id}"), name: Some(id) });
        }
    }
    let chosen = store_pref(app, "routingOnlineReview").filter(|p| !p.is_empty());
    let at = check_place(offline_only, place, chosen.is_some(), agreed);
    if at == CheckPlace::Online {
        if let Some(who) = online_reviewer(app, did, chosen.as_deref(), agreed).await {
            return Ok(who);
        }
    }
    if let Some(m) = local_reviewer(app, did).await {
        return Ok(local(m));
    }
    if did.ends_with(".gguf") {
        return Ok(local(did.to_string()));
    }
    if at == CheckPlace::HereOrAsk {
        if let Some(who) = online_reviewer(app, did, None, true).await {
            return Err(format!("{ASK_ONLINE}{}", who.name.unwrap_or(who.model)));
        }
    }
    agent_local_pick(app, "code", "balanced").await.map(local).ok_or_else(|| "No model on this computer can check these changes.".to_string())
}

/// The online model that checks: the chosen one when it can be had, else,
/// when `any`, a strong one other than the one that did the work.
async fn online_reviewer(app: &AppHandle, did: &str, chosen: Option<&str>, any: bool) -> Option<crate::review::Who> {
    let pool = routing_models_now(app, &[chosen]).await?;
    let bare = |id: &str| id.strip_prefix("online:").unwrap_or(id).to_string();
    let same = |a: &str, b: &str| bare(a) == bare(b);
    let worker = pool.iter().find(|m| same(&m.id, did));
    let id = match chosen.filter(|c| pool.iter().any(|m| same(&m.id, c))) {
        Some(c) => Some(c.to_string()),
        // The person allowed that one model, not another.
        None if !any => None,
        None => fallback_model(&pool, did, worker, "code", 32_000, false).or_else(|| worker.map(|m| m.id.clone())),
    }?;
    pool.iter().find(|m| same(&m.id, &id)).map(|m| crate::review::Who { model: format!("online:{}", bare(&m.id)), name: Some(m.display_name.clone()) })
}

/// Search-capable: the catalog's search tier, or the marks the live-web
/// slot looks for (select_online).
fn is_search_model(m: &crate::flowsta::OnlineModel) -> bool {
    let t = format!("{} {} {}", m.id, m.display_name, m.description).to_lowercase();
    m.routing.as_ref().and_then(|r| r.tier.as_deref()) == Some("search")
        || t.contains("search")
        || t.contains("sonar")
        || t.contains("perplexity")
        || m.pricing.as_ref().and_then(|p| p.search_per_call_usd).is_some()
}

/// The stand-in for an online model that failed before its first word
/// (pure; see online_fallback): the same kind of model - a search model for
/// a search model, the Everyday chooser for an everyday model, the task's
/// Hard chooser otherwise - from ANOTHER provider, able to hold the turn and
/// to see its image. `failed` is None when the model has left the catalog.
pub(crate) fn fallback_model(
    pool: &[crate::flowsta::OnlineModel],
    failed_id: &str,
    failed: Option<&crate::flowsta::OnlineModel>,
    task: &str,
    need_tokens: u64,
    vision: bool,
) -> Option<String> {
    let bare = |id: &str| id.strip_prefix("online:").unwrap_or(id).to_string();
    let failed_provider = failed.and_then(|f| f.provider.clone());
    let others: Vec<crate::flowsta::OnlineModel> = pool
        .iter()
        .filter(|m| bare(&m.id) != bare(failed_id))
        .filter(|m| failed_provider.is_none() || m.provider != failed_provider)
        .filter(|m| m.context_window == 0 || m.context_window >= need_tokens)
        .filter(|m| !vision || m.vision)
        .cloned()
        .collect();
    if failed.is_some_and(is_search_model) {
        let searchers: Vec<_> = others.into_iter().filter(is_search_model).collect();
        return select_online(&searchers, task, true, None);
    }
    let plain: Vec<_> = others.into_iter().filter(|m| !is_search_model(m)).collect();
    if failed.and_then(|f| f.routing.as_ref()).and_then(|r| r.tier.as_deref()) == Some("everyday") {
        if let Some(m) = select_online_everyday(&plain, None) {
            return Some(m.id);
        }
    }
    select_online(&plain, task, false, None)
}

#[derive(serde::Serialize)]
pub struct OnlineFallback {
    pub model: String,
    pub name: String,
    pub failed_name: String,
    /// For the reply's routing note and the decision log.
    pub reason: String,
}

/// A chat turn's online model failed before its first word (busy, down,
/// timing out, or gone from the catalog): the model to ask instead, from
/// the models automatic routing may use. The decision log names it. None =
/// nothing fits, and the error stays on the reply. `offer_only`: an AI
/// pinned to the failed model - the error line offers the model, nothing is
/// switched or logged.
#[tauri::command]
pub async fn online_fallback(
    app: AppHandle,
    failed: String,
    code: String,
    task: Option<String>,
    need_tokens: Option<u64>,
    vision: Option<bool>,
    offer_only: Option<bool>,
) -> Option<OnlineFallback> {
    let (all, _) = crate::flowsta::online_catalog().await.ok()?;
    let bare = |id: &str| id.strip_prefix("online:").unwrap_or(id).to_string();
    let failed_m = all.iter().find(|m| bare(&m.id) == bare(&failed));
    let pool = routing_models_now(&app, &[]).await?;
    let task = task.filter(|t| !t.is_empty()).unwrap_or_else(|| "general".to_string());
    let id = fallback_model(&pool, &failed, failed_m, &task, need_tokens.unwrap_or(0), vision.unwrap_or(false))?;
    let name_of = |id: &str| {
        all.iter()
            .find(|m| bare(&m.id) == bare(id))
            .map(|m| m.display_name.clone())
            .unwrap_or_else(|| bare(id))
    };
    let failed_name = name_of(&failed);
    let name = name_of(&id);
    let why = did_not_answer(&code);
    let reason = format!("online: {failed_name} {why}, so {name} answered");
    if offer_only == Some(true) {
        // A pinned model is never switched: the error line offers this one.
        return Some(OnlineFallback { model: id, name, failed_name, reason });
    }
    log::info!("[router] fallback: {failed} ({code}) -> {id}");
    remember_decision(&app, "online-offline", &current_share(&app), &task, "", &id, &reason, None, false);
    Some(OnlineFallback { model: id, name, failed_name, reason })
}

/// The device answered that it does not know (the chat reads that from
/// the reply's words): the online model that takes the question once. The
/// model that searches when the AI's web switch is on, since a name the
/// device has never heard of is most often recent or niche; the Everyday
/// model when the web is off. None for a person with no plan, and under
/// the most private setting, where only a question that needs the live
/// web leaves (the chat does not ask then either).
#[tauri::command]
pub async fn online_when_device_did_not_know(
    app: AppHandle,
    task: Option<String>,
    web_off: Option<bool>,
    online_fresh: Option<String>,
    online_everyday: Option<String>,
) -> Option<OnlineFallback> {
    if store_pref(&app, "onlineEntitled").as_deref() == Some("no") || current_share(&app) == "local" {
        return None;
    }
    let task = task.filter(|t| !t.is_empty()).unwrap_or_else(|| "general".to_string());
    let searching = if web_off == Some(true) { None } else { pick_online(&app, &task, true, online_fresh.as_deref()).await };
    let (id, reason) = match searching {
        Some(id) => (id, DID_NOT_KNOW_SEARCHED),
        None => (pick_online_everyday(&app, online_everyday.as_deref()).await?.0, DID_NOT_KNOW_ASKED),
    };
    let bare = |id: &str| id.strip_prefix("online:").unwrap_or(id).to_string();
    let name = crate::flowsta::online_catalog()
        .await
        .ok()
        .and_then(|(all, _)| all.iter().find(|m| bare(&m.id) == bare(&id)).map(|m| m.display_name.clone()))
        .unwrap_or_else(|| bare(&id));
    log::info!("[router] the device did not know -> {id}");
    remember_decision(&app, "online-offline", &current_share(&app), &task, "", &id, reason, None, false);
    Some(OnlineFallback { model: id, name, failed_name: String::new(), reason: reason.to_string() })
}

pub(crate) const DID_NOT_KNOW_SEARCHED: &str = "online: your device did not know, so the web was searched";
pub(crate) const DID_NOT_KNOW_ASKED: &str = "online: your device did not know";

/// The model that takes over a project step when its model did not answer
/// (pure; see agent_stand_in): the slot's tool-driver among the models not
/// yet tried in this step - from another provider than the one that just
/// failed when there is one (a busy provider is busy for all its models),
/// and never a model that cannot drive tools.
pub(crate) fn next_agent_model(models: &[crate::flowsta::OnlineModel], tried: &[String], slot: &str) -> Option<String> {
    let bare = |id: &str| id.strip_prefix("online:").unwrap_or(id).to_string();
    let was_tried = |m: &crate::flowsta::OnlineModel| tried.iter().any(|t| bare(t) == bare(&m.id));
    let failed_provider = tried
        .last()
        .and_then(|t| models.iter().find(|m| bare(&m.id) == bare(t)))
        .and_then(|m| m.provider.clone());
    let capable: Vec<crate::flowsta::OnlineModel> = models
        .iter()
        .filter(|m| !was_tried(m) && !is_search_model(m) && crate::model_caps::online_agent_caps_of(m) >= 6)
        .cloned()
        .collect();
    let elsewhere: Vec<crate::flowsta::OnlineModel> = capable
        .iter()
        .filter(|m| failed_provider.is_none() || m.provider != failed_provider)
        .cloned()
        .collect();
    select_online_agent_slot(if elsewhere.is_empty() { &capable } else { &elsewhere }, None, slot)
}

/// Why a model did not answer, in the words of a routing note.
pub(crate) fn did_not_answer(code: &str) -> &'static str {
    match code {
        "provider_busy" => "was busy",
        "provider_timeout" => "didn't answer in time",
        "provider_error" => "had an error",
        "provider_rejected" => "refused the request",
        "declined" => "declined the task",
        _ => "wasn't available",
    }
}

pub(crate) struct AgentStandIn {
    pub model: String,
    /// For the turn's routing note and the decision log.
    pub reason: String,
}

/// A project step's online model did not answer, on an AI that routes
/// automatically: the model that takes the step instead, from the models
/// automatic routing may use. For the session's own turns it holds for the
/// rest of the session (the step after this one would meet the same
/// failure). None = nothing else can do the work, and the error stands.
pub(crate) async fn agent_stand_in(app: &AppHandle, tried: &[String], code: &str, plan: bool) -> Option<AgentStandIn> {
    // A session sends calls side by side: when another of them has just
    // moved the session, this one follows it to the same model.
    if !plan {
        if let (Some(now), Some(why)) = (agent_online_override(), stand_in_why()) {
            if !tried.contains(&now) {
                return Some(AgentStandIn { model: now, reason: why });
            }
        }
    }
    let models = routing_models_now(app, &[]).await?;
    let id = next_agent_model(&models, tried, if plan { "plan" } else { "agent" })?;
    let (all, _) = crate::flowsta::online_catalog().await.ok()?;
    let bare = |id: &str| id.strip_prefix("online:").unwrap_or(id).to_string();
    let name_of = |id: &str| {
        all.iter()
            .find(|m| bare(&m.id) == bare(id))
            .map(|m| m.display_name.clone())
            .unwrap_or_else(|| bare(id))
    };
    let failed = tried.last().cloned().unwrap_or_default();
    let reason = format!("{} {}, so {} took over", name_of(&failed), did_not_answer(code), name_of(&id));
    log::info!("[router] project stand-in: {failed} ({code}) -> {id}");
    if !plan {
        set_agent_online_override(Some(id.clone()));
        set_stand_in_why(Some(reason.clone()));
    }
    remember_decision(app, "online-offline", &current_share(app), if plan { "reasoning" } else { "code" }, "", &id, &reason, None, false);
    Some(AgentStandIn { model: id, reason })
}

/// A project turn's online model declined the task itself, on an AI that
/// routes automatically: the next capable model takes the session, and the
/// same question is asked again. The words for the turn ("<A> declined the
/// task, so <B> took over"), or None when nothing else can do the work.
#[tauri::command]
pub async fn agent_stand_in_after_decline(app: AppHandle) -> Option<String> {
    let pref = agent_online_override().or_else(|| store_pref(&app, "routingOnlineAgent"));
    let models = routing_models_now(&app, &[pref.as_deref()]).await?;
    let declined = select_online_agent(&models, pref.as_deref())?;
    agent_stand_in(&app, &[declined], "declined", false).await.map(|s| s.reason)
}

#[derive(serde::Serialize)]
pub struct AgentAlternate {
    /// What agent routing picks right now (the model that just failed).
    pub failed: String,
    pub failed_name: String,
    /// The best agent-capable model that isn't the failing one.
    pub alt: String,
    pub alt_name: String,
}

/// The overload offer's substance: what agent routing WOULD pick right now,
/// and the next agent-capable online model to offer instead. None when the
/// catalog has no capable alternative - then there is nothing to offer.
#[tauri::command]
pub async fn alternate_online_agent(app: AppHandle) -> Option<AgentAlternate> {
    let pref = agent_online_override().or_else(|| store_pref(&app, "routingOnlineAgent"));
    let models = routing_models_now(&app, &[pref.as_deref()]).await?;
    let failed = select_online_agent(&models, pref.as_deref())?;
    let rest: Vec<crate::flowsta::OnlineModel> =
        models.iter().filter(|m| m.id != failed).cloned().collect();
    let alt = select_online_agent(&rest, None)?;
    let name = |id: &str| {
        models
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.display_name.clone())
            .unwrap_or_else(|| id.trim_start_matches("online:").to_string())
    };
    Some(AgentAlternate {
        failed_name: name(&failed),
        alt_name: name(&alt),
        failed,
        alt,
    })
}

pub async fn route(
    app: &AppHandle,
    mode: &str,
    query: &str,
    share: &str,
    task: &str,
    difficulty: &str,
    lean: &str,
    picks: &OnlinePicks,
    query_vec: Option<&[f32]>,
    agent: bool,
    plan: bool,
) -> Result<RouteResult, String> {
    route_with(app, mode, query, share, task, difficulty, lean, picks, query_vec, agent, plan, None, &PrevTurn::default()).await
}

/// `route_with` for the dev preview / matrix / battery: identical decision,
/// nothing recorded (a sweep must not fill the decision log).
pub async fn route_dry(
    app: &AppHandle,
    mode: &str,
    query: &str,
    share: &str,
    task: &str,
    difficulty: &str,
    lean: &str,
    picks: &OnlinePicks,
    agent: bool,
    plan: bool,
    turn_tokens: Option<u32>,
    prev: &PrevTurn,
) -> Result<RouteResult, String> {
    route_inner(app, mode, query, share, task, difficulty, lean, picks, None, agent, plan, turn_tokens, prev).await
}

/// `route` with the turn's size (prompt + history + attachments, tokens),
/// so the offline pick can set aside models whose runtime context is too
/// short for it.
pub async fn route_with(
    app: &AppHandle,
    mode: &str,
    query: &str,
    share: &str,
    task: &str,
    difficulty: &str,
    lean: &str,
    picks: &OnlinePicks,
    query_vec: Option<&[f32]>,
    agent: bool,
    plan: bool,
    turn_tokens: Option<u32>,
    prev: &PrevTurn,
) -> Result<RouteResult, String> {
    let result = route_inner(app, mode, query, share, task, difficulty, lean, picks, query_vec, agent, plan, turn_tokens, prev).await;
    if let Ok(r) = &result {
        // Agent work routes again on every step of a session (same model,
        // same reason): one entry per session, until the decision changes.
        // Every step used to be its own entry - the log (200 entries)
        // flooded, and Settings' "N in 10 went online" counted steps.
        if !(agent && repeats_last_agent_decision(plan, &r.model, &r.reason)) {
            remember_decision(app, mode, effective_share(app, share).as_str(), task, difficulty, &r.model, &r.reason, r.think, missed_search(mode, query, prev));
        }
    }
    result
}

/// The last agent-work decision recorded (planning and acting kept apart),
/// and when. A repeat within half an hour is the same session's next step.
static LAST_AGENT_DECISION: std::sync::Mutex<[Option<(String, String, std::time::Instant)>; 2]> = std::sync::Mutex::new([None, None]);

fn repeats_last_agent_decision(plan: bool, model: &str, reason: &str) -> bool {
    let mut last = LAST_AGENT_DECISION.lock().unwrap_or_else(|e| e.into_inner());
    let slot = &mut last[plan as usize];
    let repeat = slot.as_ref().is_some_and(|(m, r, at)| m == model && r == reason && at.elapsed() < std::time::Duration::from_secs(30 * 60));
    *slot = Some((model.to_string(), reason.to_string(), std::time::Instant::now()));
    repeat
}

/// The dial as Settings has it (for reports).
pub fn current_share(app: &AppHandle) -> String {
    effective_share(app, "")
}

/// The mirrored entitlement says this user cannot use online models.
pub fn known_not_entitled(app: &AppHandle) -> bool {
    store_pref(app, "onlineEntitled").as_deref() == Some("no")
}

/// The dial position this call runs under: an explicit value (legacy
/// eagerness names accepted) → the Settings choice from the store →
/// frontier, the default.
fn effective_share(app: &AppHandle, share: &str) -> String {
    match normalize_share(share) {
        "" => store_pref(app, "routingOnlineShare")
            .map(|s| normalize_share(&s).to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "frontier".to_string()),
        s => s.to_string(),
    }
}

async fn route_inner(
    app: &AppHandle,
    mode: &str,
    query: &str,
    share: &str,
    task: &str,
    difficulty: &str,
    lean: &str,
    picks: &OnlinePicks,
    query_vec: Option<&[f32]>,
    agent: bool,
    plan: bool,
    turn_tokens: Option<u32>,
    prev: &PrevTurn,
) -> Result<RouteResult, String> {
    let mut r = route_core(app, mode, query, share, task, difficulty, lean, picks, query_vec, agent, plan, turn_tokens, prev).await?;
    // Reasoning budget rides with the pick: online models take an effort
    // dial (the proxy forwards it where supported); a local model only
    // when its template has a switch.
    let capable = if r.model.starts_with("online:") {
        true
    } else if r.model.starts_with("external:") {
        false
    } else {
        crate::llm::model_thinks_on_request(&r.model)
    };
    r.think = think_for(difficulty, capable, agent || plan);
    Ok(r)
}

async fn route_core(
    app: &AppHandle,
    mode: &str,
    query: &str,
    share: &str,
    task: &str,
    difficulty: &str,
    lean: &str,
    picks: &OnlinePicks,
    query_vec: Option<&[f32]>,
    agent: bool,
    plan: bool,
    turn_tokens: Option<u32>,
    prev: &PrevTurn,
) -> Result<RouteResult, String> {
    let share_owned = effective_share(app, share);
    let share = share_owned.as_str();
    // The old "My Hardware" mode (this computer plus the person's server,
    // never online) is gone: a connected server is offline hardware in BOTH
    // Auto modes (09-24). AIs still set to it behave as Offline Only.
    let mode: &str = if mode == "my-hardware" { "offline" } else { mode };
    // One embedding per decision. The chat path hands its vector in; API
    // callers and the preview/battery did not, and the three gates (health,
    // cue, semantic freshness) each embedded the query again - three round
    // trips per decision, 0.86 s each on Windows loopback (beta.17 matrix
    // hit the leg's time cap at 1,043 decisions).
    let embedded_here: Option<Vec<f32>> = match query_vec {
        Some(v) if !v.is_empty() => None,
        _ if mode == "online-offline" || !agent => {
            let qtext = format!("{QUERY_INSTRUCTION}{query}");
            embed_guarded(app, vec![qtext]).await.ok().and_then(|mut v| v.pop())
        }
        _ => None,
    };
    let query_vec: Option<&[f32]> = match (query_vec, embedded_here.as_deref()) {
        (Some(v), _) if !v.is_empty() => Some(v),
        (_, Some(v)) => Some(v),
        _ => None,
    };
    // The offline lean: an explicit value wins; absent (API and agent
    // callers, which never see the webview's storage) → the user's
    // Settings choice from the store → balanced.
    let lean_from_store;
    let lean = if lean.is_empty() {
        lean_from_store = store_pref(app, "routingOfflineLean").unwrap_or_else(|| "balanced".to_string());
        lean_from_store.as_str()
    } else {
        lean
    };
    // Slot preferences: explicit params (the in-app chat path reads
    // localStorage) fall back to the Rust-readable settings store, so API
    // and agent callers see the user's choices too - Settings mirrors every
    // slot pick into settings.json.
    let picks = OnlinePicks {
        fresh: picks.fresh.clone().or_else(|| store_pref(app, "routingOnlineFresh")),
        everyday: picks.everyday.clone().or_else(|| store_pref(app, "routingOnlineEveryday")),
        hard: picks.hard.clone().or_else(|| store_pref(app, "routingOnlineHard")),
        hard_code: picks
            .hard_code
            .clone()
            .or_else(|| store_pref(app, "routingOnlineHardCode")),
        hard_general: picks
            .hard_general
            .clone()
            .or_else(|| store_pref(app, "routingOnlineHardGeneral")),
        agent: picks.agent.clone().or_else(|| store_pref(app, "routingOnlineAgent")),
        plan: picks.plan.clone().or_else(|| store_pref(app, "routingOnlinePlanning")),
    };
    let picks = &picks;
    // Agent (folder) turns: deterministic and session-stable. The per-query
    // gates (freshness, difficulty, medical) don't apply to tool calls, so
    // the same installed models + settings give the same pick every call -
    // no mid-session switches, KV caches stay warm. Tool capability is a
    // HARD FILTER. Online-offline mode routes agent work ONLINE by default
    // (the mode is the consent; agent work is where a stronger model earns
    // its keep); privacy eagerness prefers a capable local model.
    if agent {
        // The user's preference order for the online side: the Agent slot,
        // else their hard-code TYPE preference IF it can drive tools (when
        // Sol gains passthrough, a Sol hard-code preference starts applying
        // here automatically - nothing is built for one vendor), else the
        // default tool-driver, else the registry's best capable model.
        let type_pref = picks
            .hard_code
            .clone()
            .filter(|id| crate::model_caps::online_agent_caps(id) >= 6);
        let agent_pref = if plan {
            // Planning subagents: the Planning slot, else the Agent slot's
            // chain - a planner is still a tool-driver, just reasoning-lean.
            // "Writing a plan first" with no pick of its own is the lead's.
            picks.plan.clone().or_else(|| picks.agent.clone())
        } else {
            // An accepted overload offer holds for the whole workspace
            // session - the user's explicit pick outranks the slots.
            agent_online_override().or_else(|| picks.agent.clone().or(type_pref))
        };
        let offline_task = if plan { "reasoning" } else { "code" };
        let t0 = std::time::Instant::now();
        let offline = pick_offline_for(app, offline_task, lean, true, turn_tokens).await.ok();
        let t_offline = t0.elapsed().as_millis();
        // Agent sessions hammer their model for many steps - "might load"
        // is not good enough. Green = fully comfortable on this hardware;
        // anything less turns a whole session into load-timeouts and
        // crawl (a 4B distill got picked by capability and then timed out
        // on a small-GPU machine).
        let tg = std::time::Instant::now();
        let offline_green = match &offline {
            Some(name) => crate::fit::assess(app)
                .await
                .iter()
                .any(|f| f.name == *name && agent_ready(f)),
            None => false,
        };
        let t_green = tg.elapsed().as_millis();
        if mode != "online-offline" {
            return offline
                .map(|m| RouteResult {
                    think: None,
                    model: m,
                    reason: "agent work on your device".to_string(),
                })
                .ok_or_else(|| {
                    "No installed model can drive agent work - download an agentic model (Ornith, Qwen 3.6, GLM, Nemotron 3.5, a coder) or use an online-capable AI".to_string()
                });
        }
        if share == "local" {
            // Privacy never silently goes online - but a model that cannot
            // truly run here would only produce timeouts, so refuse plainly.
            if let Some(m) = offline.clone().filter(|_| offline_green) {
                return Ok(RouteResult {
                    think: None,
                    model: m,
                    reason: "agent work kept on your device (privacy-first)".to_string(),
                });
            }
            return Err(
                "No local model runs comfortably enough for private agent work on this hardware (a fast fit at 8+ tokens/s) - download a smaller agentic model, or allow online for projects".to_string(),
            );
        }
        // The cost-saver setting: whole project sessions stay on the device
        // whenever a capable model runs COMFORTABLY (green fit - the same
        // bar as device workers). A setting, not a default; documented in
        // the routing explainer. When the bar isn't met, fall through to
        // online rather than fail the session.
        // "Leading the work" set to the person's server: the server's
        // best model leads whenever the server answers.
        let lead_place = job_place(app, Job::Lead);
        if lead_place == JobPlace::Server {
            if let Some(id) = server_lead_pick(app, offline_task).await {
                return Ok(RouteResult { think: None, model: format!("external:{id}"), reason: "project work on your server (your choice)".to_string() });
            }
            log::info!("[router] the lead is set to your server and it is not answering - this computer, else online");
        }
        if lead_at_home(app) {
            if let Some(m) = offline.clone().filter(|_| offline_green) {
                return Ok(RouteResult {
                    think: None,
                    model: m,
                    reason: if lead_place == JobPlace::Recommended { "project work on your device (your cost-saver setting)" } else { "project work on this computer (your choice)" }.to_string(),
                });
            }
            log::info!("[router] cost-saver set but no green-fit agent model - routing online");
        }
        let t1 = std::time::Instant::now();
        let models_res = routing_models(app, &[agent_pref.as_deref()]).await.ok_or(());
        log::info!(
            "[router] agent pick timings: offline {}ms, green-check {}ms, online-list {}ms",
            t_offline,
            t_green,
            t1.elapsed().as_millis()
        );
        if let Ok(models) = models_res {
            if let Some(id) = select_online_agent_slot(&models, agent_pref.as_deref(), if plan { "plan" } else { "agent" }) {
                // The ledger and on-chain provenance must say WHY this model:
                // an accepted overload offer is the user's call, not routing's.
                let reason = if !plan && agent_online_override().as_deref() == Some(id.as_str()) {
                    stand_in_why().unwrap_or_else(|| "agent work on your session pick (accepted after an overloaded model)".to_string())
                } else if let Some(local) = offline
                    .as_deref()
                    .filter(|_| offline_green)
                    .filter(|m| crate::model_caps::agent_caps(m) >= crate::model_caps::online_agent_caps(&id))
                {
                    // Online by default, but an equally capable model runs well
                    // here: say so, so the user can choose local (free, private)
                    // in Settings > Routing. A nudge by information, never a
                    // silent switch.
                    let local = local.trim_end_matches(".gguf");
                    format!("agent work online by default ({local} on your device is as capable - Settings > Routing)")
                } else {
                    "agent work on a stronger online model".to_string()
                };
                return Ok(RouteResult { think: None, model: id, reason });
            }
        }
        return offline
            .map(|m| RouteResult {
                think: None,
                model: m,
                reason: "agent work on your device (no online tool-driver available)".to_string(),
            })
            .ok_or_else(|| {
                "No model available for agent work - download an agentic model or sign in for online models".to_string()
            });
    }
    // Health questions stay home. A turn about the user's own health never
    // auto-routes online (no freshness route, no hard-question escalation),
    // and the task becomes "medical" so an installed medical specialist
    // (MedGemma) takes it. Pinned models are untouched - pinning is explicit
    // consent - and "Try this answer online" on the receipt remains an
    // explicit user action. Auto - My hardware may still use the user's OWN
    // server: it's their hardware.
    let (medical, health_check_ran) = medical_check(app, query, query_vec, MEDICAL_MARGIN).await;
    // "Please search the web" straight after a health question is about
    // that question: it stays home with it.
    let medical = medical || (prev.health && crate::memory_prompt::only_asks_for_the_web(query));
    let task: &str = if medical { "medical" } else { task };

    // The person's own choice of place for this kind of question.
    let own_place = chat_place_of(difficulty, job_place(app, Job::Everyday), job_place(app, Job::Hard));
    if mode == "online-offline" && !medical {
        let local_first = share == "local";
        // A user the app knows cannot use online models is never routed
        // there: the banner explains instead.
        let known_not_entitled = store_pref(app, "onlineEntitled").as_deref() == Some("no");
        let hard_pref = || {
            picks.hard.as_deref().or(if matches!(task, "code" | "math" | "reasoning") {
                picks.hard_code.as_deref()
            } else {
                picks.hard_general.as_deref()
            })
        };
        // Size first: a turn no model on this device can hold - even after
        // growing its context - goes to an online model that can. The mode
        // permits it; an attachment only reaches this mode with consent
        // (the frontend routes offline otherwise), so nothing leaves
        // unasked.
        if let Some(need) = turn_tokens {
            let need = (need as u64).saturating_add(REPLY_ROOM_TOKENS as u64);
            if !known_not_entitled && !local_can_hold(app, need).await {
                if let Some(model) = pick_online_holding(app, need, task, difficulty, hard_pref(), picks.everyday.as_deref()).await {
                    log::info!("[router] ~{need} tokens is more than any model here holds - online");
                    return Ok(RouteResult {
                        think: None,
                        model,
                        reason: "online: too long for any model on this device".to_string(),
                    });
                }
            }
        }
        // Follow-up: a short anaphoric turn on the same topic inherits the
        // previous turn's side and task (the mode is the consent; the
        // previous decision was made under the same dial). A turn with a
        // live-web cue of its own is not a follow-up.
        if let Some(r) = inherit_followup(app, query, query_vec, task, lean, turn_tokens, prev, &picks, !known_not_entitled).await {
            return Ok(r);
        }
        // Fresh: Stage 0 keyword cues, Stage 1 bge-small similarity to
        // "needs-current-info" phrases. Local-first makes the dial mean
        // what it says: a keyword cue alone doesn't clear the bar - it must
        // also read as fresh at the balanced threshold (an evergreen question
        // with the word "latest" in it stays home); a cue-less question
        // needs the strict one.
        // A keyword cue is confirmed against the anchors: the turn must sit at
        // least as close to the fresh references as to an ordinary question
        // (a greeting with "today" in it fails this), and under Local-first
        // it must also read as fresh at the balanced threshold. With no
        // embeddings the cue alone counts on every dial: the cue IS the
        // explicit live-web ask, and a Local-first user without the memory
        // model would otherwise never reach the live web at all (the Air
        // matrix, 2026-09-03).
        let cue_confirmed = !prev.web_off && cue_confirmed(app, query, query_vec, local_first).await.0;
        // The person's own ask for a search ("please search the web")
        // needs no confirming: it goes to the model that searches, with
        // the conversation, whatever the question before it was kept on.
        let fresh_why = if !prev.web_off && crate::memory_prompt::asks_for_the_web(query) {
            Some("you asked for a web search")
        } else if cue_confirmed {
            Some("looks like it needs current info")
        } else if !prev.web_off
            && semantic_fresh_score(app, query, query_vec)
                .await
                .is_some_and(|s| s >= threshold_for(share))
        {
            Some("seems to need up-to-date info")
        } else {
            None
        };
        // No plan: nothing goes online (the offer above the composer says
        // the answer may be out of date instead).
        if let Some(why) = fresh_why.filter(|_| !known_not_entitled) {
            if let Some(model) = pick_online(app, task, true, picks.fresh.as_deref()).await {
                return Ok(RouteResult { think: None, model, reason: format!("online: {why}") });
            }
            // No online model available → fall through.
        }
        // The promise before the default: a question the health gate could
        // not fully check (no embedding model, embed server down) is not
        // sent out on capability grounds - the device answers and the
        // receipt says why. Live-web keyword cues still go out (as before).
        if !local_first && !known_not_entitled && !health_check_ran {
            let model = pick_offline_for(app, task, lean, false, turn_tokens).await?;
            log::warn!("[router] health check could not run - keeping the turn on the device");
            return Ok(RouteResult {
                think: None,
                model,
                reason: "kept on your device: the health check could not run (memory component)".to_string(),
            });
        }
        // Hard: a known-hard question goes to the Hard slot. Never in
        // local-first (a weaker local answer beats sending it out), and
        // never on an unknown verdict.
        if difficulty == "hard" && !local_first && !known_not_entitled && own_place.is_none() {
            if let Some(model) = pick_online(app, task, false, hard_pref()).await {
                return Ok(RouteResult {
                    think: None,
                    model,
                    reason: "online: a hard question, using a stronger model".to_string(),
                });
            }
        }
        // Frontier by default: an ordinary question goes to the Everyday
        // online model, unless the device is as good for it - the model
        // that will answer here runs at full speed, scores within the
        // dial's margin of the Everyday model on this task, and the
        // question is known easy. Unknown difficulty (no helper model)
        // goes online: the safe direction for quality.
        if !local_first && !own_hardware_for_everyday(share) && !known_not_entitled && own_place.is_none() {
            match pick_online_everyday(app, picks.everyday.as_deref()).await {
                Some((everyday, ecaps)) => {
                    let local = pick_offline_detail(app, task, lean, false, turn_tokens).await.ok();
                    let adj = learned_adjustments(app);
                    let as_good = local.as_ref().is_some_and(|l| {
                        l.fast && easy_enough(share, difficulty) && local_wins(share, shifted(l.cap, adj.margin), ecaps.by_task(task))
                    });
                    if let Some(l) = &local {
                        log::info!(
                            "[router] as-good check ({share}, {task}, {difficulty}): {} fast={} cap={} vs {} cap={} -> {}",
                            l.name, l.fast, l.cap, everyday, ecaps.by_task(task), if as_good { "device" } else { "online" }
                        );
                    } else {
                        log::info!("[router] as-good check: no local model runs here -> online");
                    }
                    // Their own server is their hardware too: when the
                    // offline answer would come from it, it is held to the
                    // same bar as a model on this computer.
                    if !as_good {
                        let (ext_models, ext_tps) = crate::engine::external_models_cached(app);
                        let pref = server_pref(store_pref(app, "chatServerPref").as_deref());
                        let here = local.as_ref().map(|l| (crate::model_caps::caps_for(&l.name).by_task(task), l.tps));
                        if let Some((id, _)) = server_takes(pref, lean, &ext_models, task, here, ext_tps) {
                            let cap = crate::model_caps::known_caps(&id).map(|c| c.by_task(task));
                            let server_good = server_as_good(share, difficulty, cap, ext_tps, ecaps.by_task(task));
                            log::info!("[router] as-good check, your server ({share}, {task}, {difficulty}): {id} cap={cap:?} tps={ext_tps:?} vs {everyday} cap={} -> {}", ecaps.by_task(task), if server_good { "server" } else { "online" });
                            if server_good {
                                let pick = pick_device_or_server(app, task, lean, turn_tokens, None).await?;
                                if pick.model.starts_with("external:") {
                                    return Ok(RouteResult { think: None, model: pick.model, reason: "kept on your server: as good for this question".to_string() });
                                }
                            }
                        }
                    }
                    if let Some(l) = local.filter(|_| as_good) {
                        return Ok(RouteResult {
                            think: None,
                            model: l.name,
                            reason: "kept on your device: as good for this question".to_string(),
                        });
                    }
                    return Ok(RouteResult { think: None, model: everyday, reason: "online: everyday model".to_string() });
                }
                None => {
                    // Catalog unreachable (offline, proxy down): the device
                    // answers, and the receipt says why.
                    let model = pick_offline_for(app, task, lean, false, turn_tokens).await?;
                    return Ok(RouteResult {
                        think: None,
                        model,
                        reason: "offline: online models unavailable right now".to_string(),
                    });
                }
            }
        }
    }

    // Offline Only: a follow-up stays with the model that answered (a
    // coding thread keeps the coder even when the hint reads "general").
    if mode == "offline" && !medical {
        if let Some(r) = inherit_followup(app, query, query_vec, task, lean, turn_tokens, prev, &picks, false).await {
            return Ok(r);
        }
    }
    // This computer or the person's own server: one offline hardware pool,
    // weighed by the grade rule, whichever Auto mode (a health question may
    // go to the person's own server - it is their hardware).
    let pick = pick_device_or_server(app, task, lean, turn_tokens, own_place.filter(|_| !medical)).await?;
    let model = pick.model;
    // A question memory has something for goes to a model measured clearly
    // better at answering from memory, when the pick is measured poor at it.
    let for_memory = if prev.memory && !medical && !model.starts_with("external:") { for_memory_question(app, &model, turn_tokens).await } else { None };
    if let Some(better) = for_memory {
        return Ok(RouteResult { think: None, model: better, reason: "offline: your best model for answering from memory".to_string() });
    }
    let reason = if model.starts_with("external:") {
        pick.reason
    } else if medical {
        // The visible promise: this is the receipt line users see. Name the
        // specialist when one took the question.
        if model.to_lowercase().contains("medgemma") {
            "a health question: kept on your device, answered by your medical model".to_string()
        } else {
            "a health question: kept on your device".to_string()
        }
    } else if own_place.is_some() && mode == "online-offline" {
        if difficulty == "hard" { "offline: your choice for hard questions" } else { "offline: your choice for everyday questions" }.to_string()
    } else if mode == "online-offline" {
        "offline: no fresh info needed".to_string()
    } else {
        "offline".to_string()
    };
    Ok(RouteResult { think: None, model, reason })
}

/// The model on this computer that takes a question memory has something
/// for, in place of `picked` (memory_answers::better): one that runs here,
/// holds the turn, and is neither paused nor a specialist.
async fn for_memory_question(app: &AppHandle, picked: &str, turn_tokens: Option<u32>) -> Option<String> {
    let place = crate::memory_answers::place_here(app).await;
    let mine = crate::memory_answers::score_of(app, picked, place);
    if !mine.is_some_and(|s| s < crate::memory_answers::POOR_UNDER) {
        return None;
    }
    let all = crate::fit::assess(app).await;
    let paused = paused_models(app);
    let need = turn_tokens.map(|t| t.saturating_add(REPLY_ROOM_TOKENS) as u64);
    let pool: Vec<(&str, Option<i32>)> = all
        .iter()
        .filter(|f| f.name != picked && f.fit.tier() > 0)
        .filter(|f| !crate::llm::is_model_too_big(f.name.clone()) && !crate::llm::is_model_rejected(f.name.clone()))
        .filter(|f| !crate::model_caps::is_specialist(&f.name) && !paused.contains(&f.name))
        .filter(|f| need.is_none_or(|n| f.context_runtime == 0 || f.context_runtime >= n))
        .map(|f| (f.name.as_str(), crate::memory_answers::score_of(app, &f.name, place)))
        .collect();
    let better = crate::memory_answers::better(mine, pool.into_iter()).map(str::to_string);
    if let Some(b) = &better {
        log::info!("[router] a question memory has something for: {b} answers in place of {picked} (measured {mine:?} at answering from memory here, on the {place})");
    }
    better
}

/// The offline hardware pool: this computer, or the person's own server
/// (Settings > Engines) when it holds a clearly stronger recognized model
/// for the task (or, on the speed lean, a faster one), or when nothing
/// local runs. Only when the server answers right now - otherwise the
/// local pick, the same graceful shape as the online fallthrough.
pub(crate) async fn pick_device_or_server(
    app: &AppHandle,
    task: &str,
    lean: &str,
    turn_tokens: Option<u32>,
    place: Option<ServerPref>,
) -> Result<RouteResult, String> {
    let local = pick_offline_detail(app, task, lean, false, turn_tokens).await;
    let (ext_models, ext_tps) = crate::engine::external_models_cached(app);
    // The person's choice for this job (Settings, "Where each job runs"),
    // else the one setting for chat.
    let pref = place.unwrap_or_else(|| server_pref(store_pref(app, "chatServerPref").as_deref()));
    let here = local.as_ref().ok().map(|l| (crate::model_caps::caps_for(&l.name).by_task(task), l.tps));
    if let Some((ext_id, why)) = server_takes(pref, lean, &ext_models, task, here, ext_tps) {
        // A turn the server's window cannot hold stays here (the window
        // is what the server reported at connect; unknown = trusted).
        let fits = match (turn_tokens, crate::engine::external_ctx_cached(app)) {
            (Some(need), Some(ctx)) => (need as u64) * 10 <= ctx * 9,
            _ => true,
        };
        if !fits {
            log::warn!("[Router] your server's window cannot hold this turn — using the local pick");
        } else if crate::engine::external_reachable(app).await {
            return Ok(RouteResult { think: None, model: format!("external:{ext_id}"), reason: why.to_string() });
        } else {
            log::warn!("[Router] your server is unreachable — using the local pick");
        }
    }
    let local = local.map(|l| l.name);
    local.map(|model| RouteResult { think: None, model, reason: "offline".to_string() })
}

/// The local model that would take an agent turn (tool-capable, sized for
/// the session) - the fallback when the server cannot take it.
pub(crate) async fn agent_local_pick(app: &AppHandle, task: &str, lean: &str) -> Option<String> {
    pick_offline_for(app, task, lean, true, None).await.ok()
}

/// Settings > Routing "Project work runs on": the person's word over the
/// grade rule, for agent turns only. "device" = never the server;
/// "server" = the server's best recognized model whenever it answers;
/// anything else = what the grade rule chose.
pub(crate) async fn apply_project_server_pref(app: &AppHandle, model: String, task: &str, lean: &str) -> String {
    match project_pref(app, Job::Lead) {
        ServerPref::Device if model.starts_with("external:") => {
            pick_offline_for(app, task, lean, true, None).await.unwrap_or(model)
        }
        ServerPref::Server if !model.starts_with("external:") && !model.starts_with("online:") => {
            let (ext_models, _) = crate::engine::external_models_cached(app);
            let choice = best_external(&ext_models, task).map(|(id, _)| id).or_else(|| ext_models.first().cloned());
            if let Some(id) = choice {
                if crate::engine::external_reachable(app).await {
                    return format!("external:{id}");
                }
            }
            model
        }
        _ => model,
    }
}

/// Which routing tasks would actually change the offline pick — i.e. some runnable
/// model beats the overall-best model on that task by `SWITCH_MARGIN`. **Empty =
/// no specialist installed → the caller should SKIP task classification** (there's
/// nothing to route to, so don't spend a classifier call). Cheap (no model loads):
/// it's the gate that keeps task routing free for users without specialists.
#[tauri::command]
pub async fn routing_specialist_tasks(app: AppHandle) -> Result<Vec<String>, String> {
    let pool: Vec<crate::fit::ModelFit> = crate::fit::assess(&app)
        .await
        .into_iter()
        .filter(|f| !matches!(f.fit, crate::fit::Fit::Red)) // can't run → can't route to
        .collect();
    if pool.len() < 2 {
        return Ok(vec![]); // 0/1 runnable model → nothing to route between
    }
    let overall_best = pool
        .iter()
        .max_by_key(|f| crate::model_caps::caps_for(&f.name).overall)
        .unwrap();
    let ob = crate::model_caps::caps_for(&overall_best.name);
    let mut out = Vec::new();
    for task in ["code", "math", "reasoning"] {
        let task_best = pool
            .iter()
            .max_by_key(|f| crate::model_caps::caps_for(&f.name).by_task(task))
            .unwrap();
        let tb = crate::model_caps::caps_for(&task_best.name).by_task(task);
        // Any edge on the task counts: the classifier's verdict can change
        // the pick whenever the task-best is not the overall-best.
        if task_best.name != overall_best.name && tb > ob.by_task(task) {
            out.push(task.to_string());
        }
    }
    Ok(out)
}

/// The router's recommended online model per slot - what automatic routing
/// uses when the person has not picked one, the allowed list included.
/// Settings and the Online Models page name them from here, so a label can
/// never say something routing is not doing. The baked defaults are the
/// floor when the catalog is unreachable.
#[tauri::command]
pub async fn routing_defaults(app: AppHandle) -> std::collections::HashMap<String, String> {
    let pool = routing_models(&app, &[]).await.unwrap_or_default();
    let everyday = select_online_everyday(&pool, None).map(|m| m.id);
    [
        ("fresh", select_online(&pool, "general", true, None), DEFAULT_FRESH),
        ("everyday", everyday, DEFAULT_EVERYDAY),
        ("hard_code", select_online(&pool, "code", false, None), DEFAULT_HARD_CODE),
        ("hard_general", select_online(&pool, "general", false, None), DEFAULT_HARD_GENERAL),
        ("agent", select_online_agent_slot(&pool, None, "agent"), DEFAULT_AGENT),
        ("plan", select_online_agent_slot(&pool, None, "plan"), DEFAULT_PLAN),
    ]
    .into_iter()
    .map(|(k, chosen, baked)| (k.to_string(), chosen.unwrap_or_else(|| baked.to_string())))
    .collect()
}

/// Resolve an Auto mode for the in-app chat. The frontend calls this when an
/// AI's model is `auto:offline` / `auto:online-offline`.
/// Is this turn about the user's own health? Exposed so the frontend's vision
/// path can keep a health IMAGE local when no offline vision model is
/// downloaded (rather than offering a cloud model).
#[tauri::command]
pub async fn is_medical_query(
    app: AppHandle,
    query: String,
    query_vec: Option<Vec<f32>>,
) -> Result<bool, String> {
    Ok(is_medical_turn(&app, &query, query_vec.as_deref()).await)
}

#[tauri::command]
pub async fn route_model(
    app: AppHandle,
    mode: String,
    query: String,
    eagerness: Option<String>,
    task: Option<String>,
    difficulty: Option<String>,
    lean: Option<String>,
    online_fresh: Option<String>,
    online_everyday: Option<String>,
    online_hard: Option<String>,
    online_hard_code: Option<String>,
    online_hard_general: Option<String>,
    online_agent: Option<String>,
    online_planning: Option<String>,
    query_vec: Option<Vec<f32>>,
    agent: Option<bool>,
    plan: Option<bool>,
    turn_tokens: Option<u32>,
    // The dial: frontier | balanced | local (legacy eagerness accepted).
    online_share: Option<String>,
    prev_side: Option<String>,
    prev_task: Option<String>,
    prev_model: Option<String>,
    prev_vec: Option<Vec<f32>>,
    web_off: Option<bool>,
    // Memory has something related to this question (memory_related).
    memory: Option<bool>,
    // The turn before was a health question kept on the device.
    prev_health: Option<bool>,
) -> Result<RouteResult, String> {
    let prev = PrevTurn { side: prev_side, task: prev_task, model: prev_model, vec: prev_vec, web_off: web_off.unwrap_or(false), memory: memory.unwrap_or(false), health: prev_health.unwrap_or(false) };
    let picks = OnlinePicks {
        fresh: online_fresh,
        everyday: online_everyday,
        hard: online_hard,
        hard_code: online_hard_code,
        hard_general: online_hard_general,
        agent: online_agent,
        plan: online_planning,
    };
    let share = online_share.or(eagerness).unwrap_or_default();
    route_with(
        &app,
        &mode,
        &query,
        &share,
        task.as_deref().unwrap_or("general"),
        difficulty.as_deref().unwrap_or("unknown"),
        lean.as_deref().unwrap_or(""),
        &picks,
        query_vec.as_deref(),
        agent.unwrap_or(false),
        plan.unwrap_or(false),
        turn_tokens,
        &prev,
    )
    .await
}

#[cfg(test)]
mod tests {
    #[test]
    fn small_talk_with_a_time_word_is_not_a_live_web_ask() {
        assert!(super::looks_small_talk("hi, how are you doing today"));
        assert!(super::looks_small_talk("Good morning! how's it going today?"));
        assert!(!super::looks_small_talk("hi, what's the weather today"));
        assert!(!super::looks_small_talk("what happened in the news today"));
        assert!(!super::looks_small_talk("today I want to plan a trip to Lisbon with three friends who like hiking and food"));
        assert!(super::looks_time_sensitive("hi, how are you doing today"), "the cue still fires; the small-talk check is what excludes it");
    }

    use super::*;

    fn pm(id: &str, name: &str, desc: &str, input: f64, output: f64, search: Option<f64>) -> crate::flowsta::OnlineModel {
        crate::flowsta::OnlineModel {
            provider: None,
            health: None,
            maker: None,
            thinks_natively: false,
            id: id.to_string(),
            display_name: name.to_string(),
            description: desc.to_string(),
            context_window: 128_000,
            vision: false,
            category: "chat".to_string(),
            categories: vec!["chat".to_string()],
            released: None,
            routing: None,
            pricing: Some(crate::flowsta::OnlinePricing {
                cache_write_per_mtok: None,
                input_per_mtok: input,
                output_per_mtok: output,
                request_fee_usd: 0.0,
                search_per_call_usd: search,
                cached_input_per_mtok: None,
            }),
        }
    }

    #[test]
    fn dial_names_map_and_unknown_is_empty() {
        assert_eq!(normalize_share("frontier"), "frontier");
        assert_eq!(normalize_share("freshness"), "frontier");
        assert_eq!(normalize_share("Local"), "local");
        assert_eq!(normalize_share("privacy"), "local");
        assert_eq!(normalize_share("balanced"), "balanced");
        assert_eq!(normalize_share(""), "");
        assert_eq!(normalize_share("whatever"), "");
    }

    #[test]
    fn dial_thresholds_and_margins() {
        assert!(threshold_for("local") > threshold_for("balanced"));
        assert!(threshold_for("balanced") > threshold_for("frontier"));
        // Frontier: the device must be genuinely better; balanced: as good.
        assert!(local_wins("frontier", 9, 8));
        assert!(!local_wins("frontier", 8, 8));
        assert!(local_wins("balanced", 8, 8));
        assert!(!local_wins("balanced", 7, 8));
        assert!(!local_wins("local", 9, 8));
    }

    #[test]
    fn everyday_prefers_pick_then_default_then_cheapest_chat() {
        let luna = pm("online:gpt-5.6-luna", "GPT-5.6 Luna", "fast, low-cost", 0.2, 1.2, None);
        let terra = pm("online:gpt-5.6-terra", "GPT-5.6 Terra", "flagship", 2.0, 12.0, None);
        let flash = pm("online:deepseek-v4-flash", "DeepSeek V4 Flash", "cheap", 0.44, 1.32, None);
        let search = pm("online:sonar", "Perplexity Sonar", "live web", 0.1, 0.1, Some(0.005));
        // The user's pick wins.
        let all = vec![terra.clone(), luna.clone(), flash.clone(), search.clone()];
        assert_eq!(select_online_everyday(&all, Some("gpt-5.6-terra")).map(|m| m.id), Some(terra.id.clone()));
        // Then the recommended default.
        assert_eq!(select_online_everyday(&all, None).map(|m| m.id), Some(luna.id.clone()));
        // Default absent: the cheapest priced chat model, never a search model.
        let no_luna = vec![terra.clone(), flash.clone(), search.clone()];
        assert_eq!(select_online_everyday(&no_luna, None).map(|m| m.id), Some(flash.id.clone()));
        // Only search models: nothing (the device answers).
        assert!(select_online_everyday(&[search], None).is_none());
    }

    #[test]
    fn a_question_about_what_changed_is_told_from_the_persons_own_life() {
        use super::asks_if_it_changed as asks;
        for q in [
            "is it my imagination or have young people stopped using the word drip as much recently",
            "do people still use hashtags", "have eggs gotten more expensive lately", "Is TikTok still banned in India?",
            "has my favorite band put out anything new", "I heard. is that bakery still in business",
        ] {
            assert!(asks(q), "{q}");
        }
        for q in [
            "I recently moved house, help me write a letter to my landlord", "what did I say recently about my garden",
            "is it my imagination or is this sentence grammatically wrong", "give me five synonyms for recently",
            "how do I stop using filler words", "what does still mean in this context", "is this distilled", "summarize what we talked about recently",
        ] {
            assert!(!asks(q), "{q}");
        }
    }

    #[test]
    fn a_question_about_how_a_thing_works_is_known_by_its_opening() {
        use super::asks_how_it_works as works;
        assert!(works("How do interest rates affect inflation?") && works("explain the stock market") && works("What does a central bank do"));
        assert!(!works("how did the stock market do today") && !works("why isn't the site working") && !works("what's new in the city"));
    }

    #[test]
    fn a_changing_word_needs_more_than_a_news_word() {
        use super::cue_holds;
        assert!(cue_holds(true, 0.30, 0.30, false) && !cue_holds(false, 0.30, 0.30, false));
        assert!(cue_holds(false, 0.30, 0.27 - 0.001, false));
        assert!(!cue_holds(false, 0.24, 0.10, false), "near nothing at all");
        assert!(!cue_holds(true, 0.35, 0.10, true) && !cue_holds(false, 0.33, 0.10, true) && cue_holds(false, 0.35, 0.10, true));
    }

    #[test]
    fn fresh_pick_must_be_able_to_search() {
        let luna = pm("online:gpt-5.6-luna", "GPT-5.6 Luna", "fast, low-cost", 0.2, 1.2, None);
        let grok = pm("online:grok-4.6-search", "Grok 4.6 (Web)", "live web search", 2.0, 6.0, Some(0.005));
        let all = vec![luna.clone(), grok.clone()];
        // A chat-only pick is not honored for a fresh turn ...
        assert_eq!(select_online(&all, "general", true, Some("gpt-5.6-luna")), Some(grok.id.clone()));
        // ... but is for a hard turn.
        assert_eq!(select_online(&all, "general", false, Some("gpt-5.6-luna")), Some(luna.id.clone()));
    }

    #[test]
    fn health_keyword_stage_catches_clinical_terms_not_software() {
        assert!(looks_medical("what does elevated ALT on a liver panel mean"));
        assert!(looks_medical("my thyroid came back high, is that bad"));
        assert!(looks_medical("what are the common side effects of metformin"));
        assert!(looks_medical("I was diagnosed with prediabetes, what diet changes help"));
        assert!(!looks_medical("diagnose why my rust build fails"));
        assert!(!looks_medical("the API returns a 500 under load"));
        assert!(!looks_medical("write a poem about a rash decision"));
    }

    #[test]
    fn followup_wording_is_short_and_anaphoric() {
        assert!(is_followup("more on that"));
        assert!(is_followup("why?"));
        assert!(is_followup("and the second one?"));
        assert!(is_followup("shorter please"));
        assert!(is_followup("can you give an example"));
        assert!(!is_followup("what is the capital of France"));
        assert!(!is_followup("write a python function that parses a csv file and returns the rows"));
    }

    #[test]
    fn learning_is_slow_and_bounded() {
        assert_eq!(margin_shift(5, 3), 0, "under 20 verdicts nothing moves");
        assert_eq!(margin_shift(18, 4), 1, "device redos dominate -> local deserves a point");
        assert_eq!(margin_shift(4, 18), -1, "try-online dominates -> local loses a point");
        assert_eq!(margin_shift(11, 10), 0, "a near tie moves nothing");
        assert_eq!(family_shift(9, 20), 0);
        assert_eq!(family_shift(10, 20), -1);
        assert_eq!(family_shift(10, 100), 0, "a tenth of the answers is not a pattern");
        assert_eq!(family_key("Qwen3.5-4B-Opus-Distilled-Q4_K_M.gguf"), "qwen3.5-4b");
        assert_eq!(family_key("online:gpt-5.6-luna"), "gpt-5.6-luna");
        assert_eq!(shifted(8, -1), 7);
        assert_eq!(shifted(0, -1), 0);
    }

    #[test]
    fn think_verdict_follows_difficulty_and_capability() {
        assert_eq!(think_for("hard", true, false), Some(true));
        assert_eq!(think_for("easy", true, false), Some(false));
        assert_eq!(think_for("unknown", true, false), None);
        assert_eq!(think_for("hard", false, false), None);
        assert_eq!(think_for("hard", true, true), None);
    }

    /// A model with these grades and this result on our own questions.
    fn measured_model(id: &str, overall: u8, right: u16, cost_usd: f64, list_in: f64, list_out: f64) -> crate::flowsta::OnlineModel {
        let mut m = pm(id, id, "a chat model", list_in, list_out, None);
        m.routing = Some(crate::flowsta::OnlineRouting {
            caps: Some([overall, overall, overall, overall, 0, 3]),
            measured: Some(crate::flowsta::OnlineMeasured { right, of: 36, cost_usd: Some(cost_usd), seconds: Some(100) }),
            ..Default::default()
        });
        m
    }

    #[test]
    fn with_no_slot_model_in_the_pool_our_own_questions_order_the_rest() {
        // Equal grades: the one that got more right.
        let a = measured_model("online:a", 8, 34, 0.05, 1.0, 4.0);
        let b = measured_model("online:b", 8, 36, 0.09, 1.0, 4.0);
        assert_eq!(select_online(&[a.clone(), b.clone()], "general", false, None), Some(b.id.clone()));
        // Equal grades and score: the cheaper to have answered them.
        let c = measured_model("online:c", 8, 36, 0.04, 3.0, 9.0);
        assert_eq!(select_online(&[b.clone(), c.clone()], "general", false, None), Some(c.id.clone()));
        // A higher grade that clearly missed counts one lower, and then loses to a clean lower one.
        let claims_more = measured_model("online:claims", 9, 30, 0.02, 1.0, 4.0);
        assert_eq!(select_online(&[claims_more.clone(), b.clone()], "general", false, None), Some(b.id.clone()));
        // One or two misses change nothing: the grade decides.
        let nine = measured_model("online:nine", 9, 34, 0.50, 1.0, 4.0);
        assert_eq!(select_online(&[nine.clone(), b.clone()], "general", false, None), Some(nine.id.clone()));
        // A model that was never asked keeps its grade, and comes after an equal one that was.
        let mut unasked = pm("online:unasked", "unasked", "a chat model", 1.0, 4.0, None);
        unasked.routing = Some(crate::flowsta::OnlineRouting { caps: Some([8, 8, 8, 8, 0, 3]), ..Default::default() });
        assert_eq!(select_online(&[unasked.clone(), a.clone()], "general", false, None), Some(a.id.clone()));
        let mut unasked_nine = unasked.clone();
        unasked_nine.id = "online:unasked9".into();
        unasked_nine.routing = Some(crate::flowsta::OnlineRouting { caps: Some([9, 9, 9, 9, 0, 3]), ..Default::default() });
        assert_eq!(select_online(&[unasked_nine.clone(), b.clone()], "general", false, None), Some(unasked_nine.id.clone()));
    }

    #[test]
    fn the_everyday_fallback_takes_the_model_that_cost_least_to_answer_our_questions() {
        // The lower price per token wrote far more to get there.
        let cheap_per_token = measured_model("online:flash", 7, 35, 0.117, 0.25, 1.5);
        let dearer_per_token = measured_model("online:max", 8, 36, 0.044, 1.5, 4.5);
        assert_eq!(select_online_everyday(&[cheap_per_token.clone(), dearer_per_token.clone()], None).map(|m| m.id), Some(dearer_per_token.id.clone()));
        // One of them never measured: the list price decides, as before.
        let mut unmeasured = pm("online:plain", "plain", "a chat model", 0.2, 0.8, None);
        unmeasured.routing = Some(crate::flowsta::OnlineRouting { caps: Some([7, 7, 7, 7, 0, 3]), ..Default::default() });
        assert_eq!(select_online_everyday(&[cheap_per_token.clone(), dearer_per_token.clone(), unmeasured.clone()], None).map(|m| m.id), Some(unmeasured.id.clone()));
    }

    #[test]
    fn catalog_slot_defaults_beat_the_baked_ones() {
        let mut astra = pm("online:gpt-6.3-astra", "GPT-6.3 Astra", "OpenAI's newest flagship", 4.0, 20.0, None);
        astra.routing = Some(crate::flowsta::OnlineRouting {
            slots: vec!["hard_code".into(), "hard_general".into(), "agent".into(), "everyday".into()],
            caps: Some([10, 10, 10, 10, 9, 3]),
            tools: Some(9),
            tier: Some("flagship".into()),
            measured: None,
        });
        let luna = pm("online:gpt-5.6-luna", "GPT-5.6 Luna", "fast, low-cost", 0.2, 1.2, None);
        let sol = pm("online:gpt-5.6-sol", "GPT-5.6 Sol", "flagship", 5.0, 30.0, None);
        let all = vec![luna.clone(), sol.clone(), astra.clone()];
        // Hard, agent and everyday slots follow the catalog; a plan falls back to the catalog's agent.
        assert_eq!(select_online(&all, "code", false, None), Some(astra.id.clone()));
        assert_eq!(select_online(&all, "general", false, None), Some(astra.id.clone()));
        assert_eq!(select_online_agent_slot(&all, None, "agent"), Some(astra.id.clone()));
        assert_eq!(select_online_agent_slot(&all, None, "plan"), Some(astra.id.clone()));
        assert_eq!(select_online_everyday(&all, None).map(|m| m.id), Some(astra.id.clone()));
        // The user's pick still wins.
        assert_eq!(select_online(&all, "code", false, Some("gpt-5.6-sol")), Some(sol.id.clone()));
        // Catalog caps beat the name-based registry.
        assert_eq!(crate::model_caps::online_caps_of(&astra).overall, 10);
        assert_eq!(crate::model_caps::online_caps_of(&luna).overall, 8);
        assert_eq!(crate::model_caps::online_agent_caps_of(&astra), 9);
        // Without a routing block the baked defaults stand.
        let plain = vec![luna.clone(), sol.clone()];
        assert_eq!(select_online(&plain, "code", false, None), Some(sol.id.clone()));
        assert_eq!(select_online_everyday(&plain, None).map(|m| m.id), Some(luna.id.clone()));
    }

    #[test]
    fn everyday_tier_scores_under_the_flagship() {
        let flagship = crate::model_caps::online_caps_for("online:gpt-5.6-terra gpt-5.6 terra flagship");
        let luna = crate::model_caps::online_caps_for("online:gpt-5.6-luna gpt-5.6 luna fast low-cost");
        let kimi = crate::model_caps::online_caps_for("online:kimi-k2.6 kimi k2.6 standout value");
        assert!(luna.overall < flagship.overall);
        assert_eq!(luna.overall, 8);
        assert_eq!(kimi.overall, 8);
        // "gemini" must not read as "-mini".
        assert_eq!(crate::model_caps::online_caps_for("online:gemini-3 gemini").overall, 8);
    }
    #[test]
    fn agent_rank_prefers_tool_tier_then_task() {
        // Ornith (9) beats a coder (8) even when the coder's task score is higher.
        assert!(super::agent_rank_cap(9, 7) > super::agent_rank_cap(8, 9));
        // Same tool tier: the task score decides.
        assert!(super::agent_rank_cap(8, 8) > super::agent_rank_cap(8, 6));
    }

    #[test]
    fn agent_speed_floor() {
        assert!(super::agent_speed_ok(None), "unmeasured: the fit decides");
        assert!(super::agent_speed_ok(Some(30.0)));
        assert!(!super::agent_speed_ok(Some(5.0)), "a measured crawl is not agent-ready");
    }


    fn om(id: &str, name: &str, desc: &str, search_fee: Option<f64>) -> crate::flowsta::OnlineModel {
        crate::flowsta::OnlineModel {
            provider: None,
            health: None,
            maker: None,
            thinks_natively: false,
            id: format!("online:{id}"),
            display_name: name.to_string(),
            description: desc.to_string(),
            context_window: 0,
            vision: false,
            category: "chat".to_string(),
            categories: vec!["chat".to_string()],
            released: None,
            routing: None,
            pricing: Some(crate::flowsta::OnlinePricing {
                cache_write_per_mtok: None,
                input_per_mtok: 1.0,
                output_per_mtok: 1.0,
                request_fee_usd: 0.0,
                search_per_call_usd: search_fee,
                cached_input_per_mtok: None,
            }),
        }
    }

    fn catalog() -> Vec<crate::flowsta::OnlineModel> {
        vec![
            om("grok-4.7", "Grok 4.7", "xAI's frontier model", None),
            om("grok-4.7-search", "Grok 4.7 (Web)", "live web search", Some(0.005)),
            om("gpt-6.3-astra", "GPT-6.3 Astra", "OpenAI's newest flagship", None),
            om("gpt-5.6-sol", "GPT-5.6 Sol", "OpenAI's previous flagship", None),
            om("gpt-5.6-terra", "GPT-5.6 Terra", "balanced flagship", None),
            om("sonar", "Sonar", "Perplexity search", Some(0.005)),
        ]
    }

    /// Spending: these name the model. An everyday turn that lands on the
    /// Hard model fails here.
    #[test]
    fn a_long_message_takes_the_everyday_model_unless_it_is_hard() {
        let mut models = catalog();
        models.push(om("gpt-6-luna", "GPT-6 Luna", "fast everyday model", None));
        for m in models.iter_mut() {
            m.context_window = 400_000;
        }
        let hard = Some("online:gpt-6.3-astra");
        let pick = |difficulty: &str| select_online_holding(&models, 150_000, "general", difficulty, hard, None);
        assert_eq!(pick("easy").as_deref(), Some("online:gpt-6-luna"));
        assert_eq!(pick("medium").as_deref(), Some("online:gpt-6-luna"));
        assert_eq!(pick("").as_deref(), Some("online:gpt-6-luna"), "an unjudged long message is not a hard one");
        assert_eq!(pick("hard").as_deref(), Some("online:gpt-6.3-astra"));
        // The Everyday model's window is too small: the Hard model holds it.
        for m in models.iter_mut().filter(|m| m.id != "online:gpt-6.3-astra") {
            m.context_window = 100_000;
        }
        assert_eq!(select_online_holding(&models, 150_000, "general", "easy", hard, None).as_deref(), Some("online:gpt-6.3-astra"));
        // Nothing holds it.
        assert_eq!(select_online_holding(&models, 900_000, "general", "easy", hard, None), None);
    }

    #[test]
    fn balanced_keeps_an_ordinary_question_home_and_online_first_only_an_easy_one() {
        // An ordinary question is not judged at all: "unknown".
        assert!(easy_enough("balanced", "unknown"));
        assert!(easy_enough("balanced", "easy"));
        assert!(easy_enough("balanced", ""));
        assert!(!easy_enough("balanced", "hard"));
        assert!(easy_enough("frontier", "easy"));
        assert!(!easy_enough("frontier", "unknown"));
        assert!(!easy_enough("frontier", "hard"));
    }

    #[test]
    fn a_search_asked_for_after_an_answer_from_here_is_counted() {
        let from = |side: &str| PrevTurn { side: Some(side.into()), ..Default::default() };
        assert!(missed_search("online-offline", "please search the web", &from("device")));
        // It names its own subject, the answer came from online, the AI may
        // not search, a health question stayed here on purpose.
        assert!(!missed_search("online-offline", "search the web for a flat white recipe", &from("device")));
        assert!(!missed_search("online-offline", "please search the web", &from("online")));
        assert!(!missed_search("online-offline", "please search the web", &PrevTurn::default()));
        assert!(!missed_search("offline", "please search the web", &from("device")));
        assert!(!missed_search("online-offline", "please search the web", &PrevTurn { web_off: true, ..from("device") }));
        assert!(!missed_search("online-offline", "please search the web", &PrevTurn { health: true, ..from("device") }));

        // An entry written by an older version has no such field.
        let old = r#"[{"at_ms":1,"model":"a.gguf","reason":"kept here"},{"at_ms":2,"model":"online:x","reason":"R"},{"at_ms":3,"model":"online:x","reason":"b","missed_search":true}]"#.replace("\"R\"", &format!("\"{DID_NOT_KNOW_ASKED}\""));
        let log: Vec<RoutingDecision> = serde_json::from_str(&old).unwrap();
        let line = missed_searches_line(&log).unwrap();
        assert!(line.contains("Of the last 3") && line.contains("this device 1,") && line.ends_with("online 1"), "{line}");
        assert!(missed_searches_line(&[]).is_none());
    }

    #[test]
    fn a_logged_decision_is_counted_by_the_kind_of_model() {
        let models = catalog();
        let find = |id: &str| models.iter().find(|m| m.id == id);
        assert_eq!(decision_kind(find("online:grok-4.7-search"), "online: looks like it needs current info"), "search");
        assert_eq!(decision_kind(find("online:gpt-6.3-astra"), "online: a hard question, using a stronger model"), "strong");
        // A model the catalog no longer lists: the decision's own words.
        assert_eq!(decision_kind(None, "online: seems to need up-to-date info"), "search");
        assert_eq!(decision_kind(None, "online: you asked for a web search"), "search");
        assert_eq!(decision_kind(None, DID_NOT_KNOW_SEARCHED), "search");
        assert_eq!(decision_kind(None, DID_NOT_KNOW_ASKED), "everyday");
        assert!(live_web_cue("please search the web".into()));
        assert!(!live_web_cue("what the connection to cubecl and burn".into()));
        assert_eq!(decision_kind(None, "online: a hard question, using a stronger model"), "strong");
        assert_eq!(decision_kind(None, "online: continuing the conversation"), "everyday");
    }

    #[test]
    fn each_job_goes_where_the_person_put_it() {
        use JobPlace::*;
        assert_eq!(job_place_of(None), Recommended);
        assert_eq!(job_place_of(Some("")), Recommended);
        assert_eq!(job_place_of(Some("device")), Device);
        assert_eq!(job_place_of(Some("server")), Server);
        assert_eq!(job_place_of(Some("lead")), Lead);
        // Chat: the Hard job's place for a hard question, the Everyday
        // job's for any other; Recommended leaves it to the dial.
        assert_eq!(chat_place_of("hard", Recommended, Server), Some(ServerPref::Server));
        assert_eq!(chat_place_of("easy", Recommended, Server), None);
        assert_eq!(chat_place_of("unknown", Device, Recommended), Some(ServerPref::Device));
        assert_eq!(chat_place_of("hard", Device, Recommended), None);
        // Projects: a job's own choice wins over the one setting for all.
        assert_eq!(project_pref_of(Server, ServerPref::Device), ServerPref::Server);
        assert_eq!(project_pref_of(Device, ServerPref::Auto), ServerPref::Device);
        assert_eq!(project_pref_of(Recommended, ServerPref::Server), ServerPref::Server);
        assert_eq!(project_pref_of(Lead, ServerPref::Auto), ServerPref::Auto);
        // Helpers: "the lead's model" keeps them off own hardware; the
        // switch from before the list still counts on Recommended.
        assert!(!helpers_at_home_of(Lead, None));
        assert!(helpers_at_home_of(Recommended, None));
        assert!(!helpers_at_home_of(Recommended, Some("0")));
        assert!(helpers_at_home_of(Device, Some("0")));
        // The lead: this computer or the server by choice, or the old switch.
        assert!(lead_at_home_of(Device, None));
        assert!(lead_at_home_of(Server, None));
        assert!(lead_at_home_of(Recommended, Some("1")));
        assert!(!lead_at_home_of(Recommended, None));
    }

    #[test]
    fn a_new_question_after_a_hard_answer_does_not_keep_the_hard_model() {
        // After the Hard model (neither search nor Everyday).
        assert!(followup_keeps_model("tell me more", false, false));
        assert!(followup_keeps_model("why?", false, false));
        assert!(followup_keeps_model("can you explain that again", false, false));
        assert!(!followup_keeps_model("and what is the capital of France?", false, false));
        assert!(!followup_keeps_model("what about the second proof?", false, false));
        assert!(!followup_keeps_model("and for 12 people?", false, false));
        // A search model keeps its follow-ups; so does the Everyday model.
        assert!(followup_keeps_model("and in Sydney?", true, false));
        assert!(followup_keeps_model("and what is the capital of France?", false, true));
    }

    #[test]
    fn an_agent_sessions_steps_are_one_entry_until_the_decision_changes() {
        assert!(!repeats_last_agent_decision(false, "online:x", "agent work online"), "the first step is recorded");
        assert!(repeats_last_agent_decision(false, "online:x", "agent work online"), "the same step again is not");
        assert!(!repeats_last_agent_decision(true, "online:x", "agent work online"), "planning is kept apart");
        assert!(!repeats_last_agent_decision(false, "online:y", "agent work online"), "a new model is recorded");
        assert!(!repeats_last_agent_decision(false, "online:y", "fallback"), "a new reason is recorded");
    }

    #[test]
    fn a_follow_up_whose_model_left_the_catalog_takes_its_own_slot() {
        let mut models = catalog();
        let mut luna = om("gpt-6-luna", "GPT-6 Luna", "everyday", None);
        if let Some(p) = luna.pricing.as_mut() {
            p.input_per_mtok = 0.1;
            p.output_per_mtok = 0.5;
        }
        models.push(luna);
        let picks = OnlinePicks::default();
        // An ordinary question: the Everyday chooser (the cheapest model),
        // never the Hard chooser's flagship.
        let m = orphaned_followup_model(&models, Some("online:gone-everyday"), "general", &picks).unwrap();
        assert_eq!(m, "online:gpt-6-luna");
        // The person's Everyday pick wins when it is listed.
        let picked = OnlinePicks { everyday: Some("online:gpt-5.6-terra".into()), ..Default::default() };
        assert_eq!(orphaned_followup_model(&models, Some("online:gone"), "general", &picked).unwrap(), "online:gpt-5.6-terra");
        // A search follow-up stays on a search model.
        let s = orphaned_followup_model(&models, Some("online:grok-4.6-search"), "general", &picks).unwrap();
        assert!(s.contains("search") || s.contains("sonar"), "{s}");
        // A code turn keeps its task's chooser.
        let c = orphaned_followup_model(&models, Some("online:gone"), "code", &picks).unwrap();
        assert!(!c.contains("search") && c != "online:gpt-6-luna", "{c}");
    }

    #[test]
    fn a_check_goes_online_only_by_the_person_s_choice() {
        use super::{check_place, CheckPlace, JobPlace};
        // Nothing chosen: here, and a question when nothing here can.
        assert_eq!(check_place(false, JobPlace::Recommended, false, false), CheckPlace::HereOrAsk);
        // A model chosen for reviewing, or a yes to the question.
        assert_eq!(check_place(false, JobPlace::Recommended, true, false), CheckPlace::Online);
        assert_eq!(check_place(false, JobPlace::Recommended, false, true), CheckPlace::Online);
        // Offline Only and "This computer" hold against both.
        assert_eq!(check_place(true, JobPlace::Recommended, true, true), CheckPlace::Here);
        assert_eq!(check_place(false, JobPlace::Device, true, true), CheckPlace::Here);
    }

    #[test]
    fn size_bounds_a_small_model_s_family_score() {
        // A 4B distill of a family that scores 8: at most 7.
        assert_eq!(size_capped(8, 4.5), 7);
        // A 2B of the same family: at most 6.
        assert_eq!(size_capped(8, 2.3), 6);
        // A 9B keeps the family's 8; a 27B keeps a 9.
        assert_eq!(size_capped(8, 9.6), 8);
        assert_eq!(size_capped(9, 27.0), 9);
        // A modest score is never raised, and an unknown size changes nothing.
        assert_eq!(size_capped(6, 2.0), 6);
        assert_eq!(size_capped(8, 0.0), 8);
        // The sized 3.8 distills already sit at their ceilings.
        assert_eq!(size_capped(crate::model_caps::caps_for("Qwen3.8-4B-Q4_K_M.gguf").overall, 4.4), 7);
        assert_eq!(size_capped(crate::model_caps::caps_for("Qwen3.8-2B-Q4_K_M.gguf").overall, 2.3), 6);
    }

    #[test]
    fn keep_loaded_is_fit_aware_with_a_project_guard() {
        // Green loaded, green best, near-equal caps: classic stickiness holds.
        assert!(keep_loaded(8, 8, 2, 2, false, None));
        // Yellow loaded vs green best, no folder open: switch - the
        // sky-is-blue case (a slow partial-offload must not hold the slot).
        assert!(!keep_loaded(8, 8, 1, 2, false, None));
        // Same, but a project folder is open: the project's model stays warm.
        assert!(keep_loaded(8, 8, 1, 2, true, None));
        // A real specialist (beats the margin: gap of 3+) evicts regardless
        // of fit or folders...
        assert!(!keep_loaded(6, 9, 2, 2, true, None));
        // ...but a 2-point gap is inside the margin - stickiness holds,
        // matching the shipped inclusive-margin semantics.
        assert!(keep_loaded(6, 8, 2, 2, false, None));
        // Yellow loaded vs yellow best: no fit win to be had - stay.
        assert!(keep_loaded(8, 8, 1, 1, false, None));
        // Loaded model BETTER fit than best candidate: stay.
        assert!(keep_loaded(7, 8, 2, 1, false, None));
    }

    /// A slow-loading candidate must win by more: 6 -> 9 (margin 3) switches
    /// when the candidate loads fast, not when it takes a minute.
    #[test]
    fn slow_loads_need_a_bigger_margin() {
        assert!(!keep_loaded(6, 9, 2, 2, true, Some(3.0)), "fast load: +3 is worth a reload");
        assert!(keep_loaded(6, 9, 2, 2, true, Some(45.0)), "a 45 s reload needs more than +3");
        assert!(!keep_loaded(4, 9, 2, 2, true, Some(45.0)), "+5 still wins against a 45 s reload");
        assert_eq!(reload_margin(None), 0);
        assert_eq!(reload_margin(Some(12.0)), 1);
        assert_eq!(reload_margin(Some(60.0)), 2);
    }

    #[test]
    fn medical_keyword_gate_hits_health_not_software() {
        // Health phrasings hit...
        for q in [
            "can you explain my blood test results",
            "what does this X-ray show",
            "is this medication ok with ibuprofen",
            "my doctor mentioned high cholesterol",
        ] {
            assert!(looks_medical(q), "should be medical: {q}");
        }
        // ...developer-speak does not (the semantic stage owns ambiguity).
        for q in [
            "diagnose this bug in my parser",
            "the symptom is a crash on startup",
            "what's the latest news today",
            "write me a poem about the ocean",
        ] {
            assert!(!looks_medical(q), "should NOT be medical: {q}");
        }
    }

    #[test]
    fn medical_task_prefers_medgemma_by_switch_margin() {
        let med = crate::model_caps::caps_for("medgemma-1.5-4b-it-Q4_K_M.gguf");
        let gen = crate::model_caps::caps_for("gemma-4-E4B-it-Q4_K_M.gguf");
        // The specialist must clear the stickiness margin so a loaded general
        // model actually swaps for a medical question...
        assert!(med.by_task("medical") >= gen.by_task("medical") + 2);
        // ...while staying modest enough that general chat never prefers it.
        assert!(gen.by_task("general") > med.by_task("general"));
    }

    /// Today's regression, immortalized: catalog ids are prefixed, prefs
    /// and defaults arrive in either shape - every combination must match.
    #[test]
    fn agent_selection_matches_every_id_shape() {
        let mut models = catalog();
        models.push(om("kimi-k2.6", "Kimi K2.6", "value tool-driver", None));
        models.push(om("kimi-k3", "Kimi K3", "flagship", None));
        // No pref -> the Astra default, never the alphabetical fallback.
        assert_eq!(select_online_agent(&models, None).unwrap(), "online:gpt-6.3-astra");
        // Raw pref matches prefixed ids.
        assert_eq!(
            select_online_agent(&models, Some("kimi-k2.6")).unwrap(),
            "online:kimi-k2.6"
        );
        // Prefixed pref matches too.
        assert_eq!(
            select_online_agent(&models, Some("online:kimi-k2.6")).unwrap(),
            "online:kimi-k2.6"
        );
        // Unknown pref falls back to the default, not to silence.
        assert_eq!(
            select_online_agent(&models, Some("online:claude-nope")).unwrap(),
            "online:gpt-6.3-astra"
        );
        // Default missing from the catalog -> capability fallback, which
        // must never hand agents a tools-blind model (sonar scores 1).
        let no_astra: Vec<_> = models
            .iter()
            .filter(|m| !m.id.contains("astra"))
            .cloned()
            .collect();
        let fb = select_online_agent(&no_astra, None).unwrap();
        assert!(!fb.contains("sonar"), "agents must never get a search-only model, got {fb}");
    }

    /// Balanced lean: a comfortable (green) model beats a smarter one that
    /// barely loads - the ordering that chose a timing-out 4B over a green
    /// small model on 4GB hardware.
    #[test]
    fn balanced_ordering_puts_fit_before_capability() {
        use std::cmp::Ordering;
        let green_modest = OfflineRank { cap: 5, tier: 2, params_b: 2.0, tps: None };
        let yellow_smart = OfflineRank { cap: 8, tier: 1, params_b: 4.0, tps: None };
        assert_eq!(
            offline_ordering("balanced", green_modest, yellow_smart),
            Ordering::Greater,
            "balanced must prefer the green fit"
        );
        // Quality lean remains the explicit capability-chaser.
        assert_eq!(
            offline_ordering("quality", green_modest, yellow_smart),
            Ordering::Less,
            "quality lean still chases capability"
        );
        // Within a tier, capability decides on balanced.
        let green_smart = OfflineRank { cap: 8, tier: 2, params_b: 4.0, tps: None };
        assert_eq!(
            offline_ordering("balanced", green_smart, green_modest),
            Ordering::Greater
        );
    }

    #[test]
    fn select_online_defaults_per_slot() {
        let models = catalog();
        // Fresh → the web-search default.
        assert_eq!(select_online(&models, "general", true, None).unwrap(), "online:grok-4.7-search");
        // Hard code / math / reasoning → the flagship.
        for task in ["code", "math", "reasoning"] {
            assert_eq!(select_online(&models, task, false, None).unwrap(), "online:gpt-6.3-astra");
        }
        // Hard general → the same flagship (Astra holds both Hard slots).
        assert_eq!(select_online(&models, "general", false, None).unwrap(), "online:gpt-6.3-astra");
    }

    #[test]
    fn select_online_user_pref_wins_when_in_catalog() {
        let models = catalog();
        // A user who prefers Sonar for hard questions gets Sonar.
        assert_eq!(
            select_online(&models, "code", false, Some("online:sonar")).unwrap(),
            "online:sonar"
        );
        // A pref no longer in the catalog is ignored → default applies.
        assert_eq!(
            select_online(&models, "code", false, Some("online:retired-model")).unwrap(),
            "online:gpt-6.3-astra"
        );
    }

    #[test]
    fn select_online_falls_back_when_defaults_absent() {
        // A future catalog without today's default ids must still route sanely.
        let models = vec![
            om("sonar", "Sonar", "Perplexity search", Some(0.005)),
            om("newgpt-9", "NewGPT 9", "a gpt model", None),
        ];
        // Fresh → the search-capable model.
        assert_eq!(select_online(&models, "general", true, None).unwrap(), "online:sonar");
        // Hard reasoning → registry ranks the gpt above the search-first model.
        assert_eq!(select_online(&models, "reasoning", false, None).unwrap(), "online:newgpt-9");
        // Empty catalog → None (router falls through to offline).
        assert_eq!(select_online(&[], "code", false, None), None);
    }

    fn op(id: &str, name: &str, provider: &str, tier: Option<&str>, ctx: u64, vision: bool, fee: Option<f64>) -> crate::flowsta::OnlineModel {
        let mut m = om(id, name, "", fee);
        m.provider = Some(provider.to_string());
        m.context_window = ctx;
        m.vision = vision;
        m.routing = tier.map(|t| crate::flowsta::OnlineRouting { tier: Some(t.to_string()), ..Default::default() });
        m
    }

    #[test]
    fn auto_allowed_model_switch_then_provider_switch_then_catalog_default() {
        use std::collections::HashMap;
        let providers = vec![
            crate::flowsta::OnlineProvider { id: "openai".into(), name: "OpenAI".into(), based_in: None, auto_default: true },
            crate::flowsta::OnlineProvider { id: "deepseek".into(), name: "DeepSeek".into(), based_in: None, auto_default: false },
        ];
        let none: HashMap<String, bool> = HashMap::new();
        // The catalog's default per provider; an undescribed provider is allowed.
        assert!(auto_allowed("online:gpt-6-luna", Some("openai"), &none, &none, &providers));
        assert!(!auto_allowed("online:deepseek-v4", Some("deepseek"), &none, &none, &providers));
        assert!(auto_allowed("online:new", Some("newco"), &none, &none, &providers));
        assert!(auto_allowed("online:old", None, &none, &none, &providers));
        // The provider's switch beats the default; the model's beats both.
        let deepseek_on: HashMap<String, bool> = [("deepseek".to_string(), true)].into();
        assert!(auto_allowed("online:deepseek-v4", Some("deepseek"), &none, &deepseek_on, &providers));
        let model_off: HashMap<String, bool> = [("deepseek-v4".to_string(), false)].into();
        assert!(!auto_allowed("online:deepseek-v4", Some("deepseek"), &model_off, &deepseek_on, &providers));
        let luna_on: HashMap<String, bool> = [("gpt-6-luna".to_string(), true)].into();
        let openai_off: HashMap<String, bool> = [("openai".to_string(), false)].into();
        assert!(auto_allowed("gpt-6-luna", Some("openai"), &luna_on, &openai_off, &providers));
        assert!(!auto_allowed("online:gpt-6.3-astra", Some("openai"), &luna_on, &openai_off, &providers));
    }

    /// A default stays a default only until the person changes it. The
    /// settings keep every switch they touched, whatever its value
    /// (`autoRouting.ts`), so a choice that equalled the catalog's default
    /// when it was made holds when that default later flips.
    #[test]
    fn a_choice_equal_to_the_default_survives_a_change_of_the_default() {
        use std::collections::HashMap;
        let catalog = |qwen_default: bool| vec![crate::flowsta::OnlineProvider { id: "qwen".into(), name: "Qwen".into(), based_in: None, auto_default: qwen_default }];
        let none: HashMap<String, bool> = HashMap::new();
        // The person turned the provider off while off was the default, and
        // one of its models on while on was what the provider said.
        let provider_off: HashMap<String, bool> = [("qwen".to_string(), false)].into();
        let model_on: HashMap<String, bool> = [("qwen-max".to_string(), true)].into();
        // The catalog's default flips to on: their provider choice holds...
        assert!(!auto_allowed("online:qwen-plus", Some("qwen"), &none, &provider_off, &catalog(true)));
        // ...where a person who never touched it follows the new default.
        assert!(auto_allowed("online:qwen-plus", Some("qwen"), &none, &none, &catalog(true)));
        // A model's own switch stays as set when its provider's switch changes.
        assert!(auto_allowed("online:qwen-max", Some("qwen"), &model_on, &provider_off, &catalog(false)));
        assert!(auto_allowed("online:qwen-max", Some("qwen"), &model_on, &provider_off, &catalog(true)));
    }

    #[test]
    fn everyday_last_resort_is_a_capable_chat_model_not_the_cheapest_coder() {
        let mut coder = op("grok-build-0.1", "Grok Build 0.1", "xai", None, 256_000, false, None);
        coder.categories = vec!["coding".to_string()];
        coder.pricing.as_mut().unwrap().input_per_mtok = 0.2;
        let mut muse = op("muse-spark-1.3", "Muse Spark 1.3", "meta", Some("flagship"), 256_000, true, None);
        muse.routing.as_mut().unwrap().caps = Some([9, 9, 9, 8, 8, 3]);
        let mut weak = op("tiny-chat", "Tiny Chat", "meta", None, 8_000, false, None);
        weak.routing = Some(crate::flowsta::OnlineRouting { caps: Some([5, 4, 4, 4, 0, 3]), ..Default::default() });
        weak.pricing.as_mut().unwrap().input_per_mtok = 0.1;
        let pool = vec![coder.clone(), muse.clone(), weak.clone()];
        assert_eq!(select_online_everyday(&pool, None).map(|m| m.id).as_deref(), Some("online:muse-spark-1.3"));
        // Nothing capable on the Chat shelf: the cheapest at all, as before.
        assert_eq!(select_online_everyday(&[coder.clone(), weak.clone()], None).map(|m| m.id).as_deref(), Some("online:tiny-chat"));
    }

    #[test]
    fn fallback_goes_to_another_provider_of_the_same_kind() {
        let luna = op("gpt-6-luna", "GPT-6 Luna", "openai", Some("everyday"), 400_000, true, None);
        let astra = op("gpt-6.3-astra", "GPT-6.3 Astra", "openai", Some("flagship"), 400_000, true, None);
        let flash = op("argon-flash", "Argon Flash", "google", Some("everyday"), 1_000_000, true, None);
        let argon = op("gemini-4-argon", "Gemini 4 Argon", "google", Some("flagship"), 1_000_000, true, None);
        let grok_s = op("grok-4.7-search", "Grok 4.7 (Web)", "xai", Some("search"), 256_000, false, Some(0.005));
        let sonar = op("sonar", "Sonar", "perplexity", Some("search"), 128_000, false, Some(0.005));
        // The cheapest capable everyday model, but small and blind.
        let mut small = op("tiny", "Tiny", "meta", Some("everyday"), 8_000, false, None);
        small.pricing.as_mut().unwrap().input_per_mtok = 0.1;
        small.routing.as_mut().unwrap().caps = Some([8, 7, 7, 7, 0, 3]);
        let pool = vec![luna.clone(), astra.clone(), flash.clone(), argon.clone(), grok_s.clone(), sonar.clone(), small.clone()];
        // Everyday fails: another provider's everyday model, never the same provider's flagship.
        assert_eq!(fallback_model(&pool, &luna.id, Some(&luna), "general", 1_000, false).as_deref(), Some("online:tiny"));
        // ...unless the turn is too long for it.
        assert_eq!(fallback_model(&pool, &luna.id, Some(&luna), "general", 50_000, false).as_deref(), Some("online:argon-flash"));
        // ...or it carries an image the cheaper one can't see.
        assert_eq!(fallback_model(&pool, &luna.id, Some(&luna), "general", 1_000, true).as_deref(), Some("online:argon-flash"));
        // A search model fails: another search model.
        assert_eq!(fallback_model(&pool, &grok_s.id, Some(&grok_s), "general", 1_000, false).as_deref(), Some("online:sonar"));
        // The flagship fails: not another OpenAI model, not a search model.
        let hard = fallback_model(&pool, &astra.id, Some(&astra), "code", 1_000, false).unwrap();
        assert!(hard != astra.id && hard != luna.id && hard != grok_s.id && hard != sonar.id, "got {hard}");
        // Nothing of the kind from another provider: nothing.
        assert_eq!(fallback_model(&[grok_s.clone(), luna.clone()], &grok_s.id, Some(&grok_s), "general", 1_000, false), None);
        // A model gone from the catalog: any other model fits.
        assert!(fallback_model(&pool, "online:gone", None, "general", 1_000, false).is_some());
    }

    fn agent_catalog() -> Vec<crate::flowsta::OnlineModel> {
        vec![
            om("kimi-k2.6", "Kimi K2.6", "tool-driving flagship", None),
            om("gpt-6.3-astra", "GPT-6.3 Astra", "OpenAI's newest flagship", None),
            om("sonar", "Sonar", "Perplexity search", Some(0.005)),
        ]
    }

    #[test]
    fn a_project_step_goes_to_the_next_tool_driver_from_another_provider() {
        let mut astra = op("gpt-6.3-astra", "GPT-6.3 Astra", "openai", Some("flagship"), 400_000, true, None);
        astra.routing.as_mut().unwrap().tools = Some(9);
        let mut luna = op("gpt-6-luna", "GPT-6 Luna", "openai", Some("everyday"), 400_000, true, None);
        luna.routing.as_mut().unwrap().tools = Some(7);
        let mut argon = op("gemini-4-argon", "Gemini 4 Argon", "google", Some("flagship"), 1_000_000, true, None);
        argon.routing.as_mut().unwrap().tools = Some(8);
        let mut weak = op("tiny-chat", "Tiny Chat", "meta", None, 8_000, false, None);
        weak.routing = Some(crate::flowsta::OnlineRouting { tools: Some(3), ..Default::default() });
        let search = op("grok-4.7-search", "Grok 4.7 (Web)", "xai", Some("search"), 256_000, false, Some(0.005));
        let pool = vec![astra.clone(), luna.clone(), argon.clone(), weak.clone(), search.clone()];
        let tried = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // The failed model's provider is passed over while another can do the work.
        assert_eq!(next_agent_model(&pool, &tried(&["online:gpt-6.3-astra"]), "agent").as_deref(), Some("online:gemini-4-argon"));
        // Either id shape names the failed model.
        assert_eq!(next_agent_model(&pool, &tried(&["gpt-6.3-astra"]), "agent").as_deref(), Some("online:gemini-4-argon"));
        // Both tried: the one left that drives tools, though its provider failed first.
        assert_eq!(next_agent_model(&pool, &tried(&["online:gpt-6.3-astra", "online:gemini-4-argon"]), "agent").as_deref(), Some("online:gpt-6-luna"));
        // Only the failed provider can do the work: its other model.
        assert_eq!(next_agent_model(&[astra.clone(), luna.clone(), weak.clone()], &tried(&["online:gpt-6.3-astra"]), "agent").as_deref(), Some("online:gpt-6-luna"));
        // Never a search model, never one that cannot drive tools: nothing.
        assert_eq!(next_agent_model(&[astra.clone(), weak, search], &tried(&["online:gpt-6.3-astra"]), "agent"), None);
        // A model that has left the catalog: any tool-driver.
        assert!(next_agent_model(&pool, &tried(&["online:gone"]), "agent").is_some());
    }

    #[test]
    fn select_agent_default_is_the_flagship() {
        // The flagship drives projects by default (decided 2026-08-06;
        // measured fast on simple tool steps - it scales thinking to need;
        // Astra since 2026-09-05).
        assert_eq!(
            select_online_agent(&agent_catalog(), None).unwrap(),
            "online:gpt-6.3-astra"
        );
    }

    #[test]
    fn select_agent_pref_wins() {
        // An explicit pick beats the default, in either id shape.
        assert_eq!(
            select_online_agent(&agent_catalog(), Some("online:kimi-k2.6")).unwrap(),
            "online:kimi-k2.6"
        );
        // A pref no longer in the catalog is ignored → default applies.
        assert_eq!(
            select_online_agent(&agent_catalog(), Some("online:retired")).unwrap(),
            "online:gpt-6.3-astra"
        );
    }

    #[test]
    fn agent_override_set_get_clear() {
        // The overload offer's session pick: set wins, empty = clear, and
        // select_online_agent honors it only while it exists in the catalog.
        set_agent_online_override(Some("online:gpt-6.3-astra".into()));
        assert_eq!(agent_online_override().as_deref(), Some("online:gpt-6.3-astra"));
        assert_eq!(
            select_online_agent(&agent_catalog(), agent_online_override().as_deref()).unwrap(),
            "online:gpt-6.3-astra"
        );
        set_agent_online_override(Some(String::new()));
        assert_eq!(agent_online_override(), None);
        set_agent_online_override(Some("online:gpt-6.3-astra".into()));
        clear_agent_online_override();
        assert_eq!(agent_online_override(), None);
    }

    #[test]
    fn select_agent_registry_fallback_skips_tools_blind_models() {
        // No default in the catalog → best agent-capable model wins...
        let models = vec![
            om("sonar", "Sonar", "Perplexity search", Some(0.005)),
            om("gpt-5.6-sol", "GPT-5.6 Sol", "OpenAI's flagship", None),
        ];
        assert_eq!(
            select_online_agent(&models, None).unwrap(),
            "online:gpt-5.6-sol"
        );
        // ...and a search-only catalog yields None rather than a broken
        // session (sonar is below the tool-capability floor).
        let searchers = vec![om("sonar", "Sonar", "Perplexity search", Some(0.005))];
        assert_eq!(select_online_agent(&searchers, None), None);
    }
    use super::*;
    use std::cmp::Ordering;

    fn c(cap: u8, tier: u8, params_b: f64) -> OfflineRank {
        OfflineRank { cap, tier, params_b, tps: None }
    }

    /// The best of two candidates under a lean (mirrors max_by semantics).
    fn best(lean: &str, a: OfflineRank, b: OfflineRank) -> OfflineRank {
        if offline_ordering(lean, a, b) == Ordering::Less { b } else { a }
    }

    #[test]
    fn speed_prefers_fully_on_gpu_over_stronger_offload() {
        let green_small = c(5, 2, 8.0); // fits fully, decent
        let yellow_big = c(7, 1, 24.0); // stronger, spills to CPU
        assert_eq!(best("speed", green_small, yellow_big).params_b, 8.0);
        // Balanced now sides with the comfortable fit too (partial offload
        // picked by capability produced load timeouts on small hardware);
        // quality remains the explicit capability-chaser.
        assert_eq!(best("balanced", green_small, yellow_big).params_b, 8.0);
        assert_eq!(best("quality", green_small, yellow_big).params_b, 24.0);
    }

    /// Measured speed on this machine outranks the size proxy: a split 35B
    /// MoE at 30 tok/s beats a dense 9B at 22 under the speed lean; without
    /// measurements the old order (tier, cap, smaller) holds.
    #[test]
    fn speed_lean_ranks_by_measured_tps_when_known() {
        let moe = OfflineRank { cap: 8, tier: 2, params_b: 35.0, tps: Some(30.0) };
        let dense = OfflineRank { cap: 7, tier: 2, params_b: 9.0, tps: Some(22.0) };
        assert_eq!(offline_ordering("speed", moe, dense), std::cmp::Ordering::Greater);
        // No measurement on either side and equal capability: the size
        // proxy decides (smaller = faster), as before.
        let unknown_big = OfflineRank { cap: 7, tier: 2, params_b: 35.0, tps: None };
        let unknown_small = OfflineRank { cap: 7, tier: 2, params_b: 9.0, tps: None };
        assert_eq!(offline_ordering("speed", unknown_big, unknown_small), std::cmp::Ordering::Less, "no measurement: smaller wins");
    }

    #[test]
    fn speed_smaller_wins_ties() {
        let small = c(5, 2, 4.0);
        let big = c(5, 2, 8.0);
        assert_eq!(best("speed", small, big).params_b, 4.0);
        // the other leans keep the bigger model on a full tie
        assert_eq!(best("balanced", small, big).params_b, 8.0);
        assert_eq!(best("quality", small, big).params_b, 8.0);
    }

    #[test]
    fn speed_capability_still_matters_within_a_tier() {
        let weak_small = c(3, 2, 4.0);
        let strong_big = c(7, 2, 24.0);
        assert_eq!(best("speed", weak_small, strong_big).cap, 7);
    }

    #[test]
    fn quality_takes_offload_for_the_bigger_equal_cap_model() {
        let green_small = c(8, 2, 8.0);
        let yellow_big = c(8, 1, 24.0); // same capability score, bigger
        assert_eq!(best("quality", green_small, yellow_big).params_b, 24.0);
        // balanced breaks the cap tie on fit tier instead
        assert_eq!(best("balanced", green_small, yellow_big).params_b, 8.0);
    }

    #[test]
    fn capability_dominates_only_for_quality() {
        let strong_red_risk = c(9, 1, 30.0);
        let weak_green = c(4, 2, 3.0);
        // Balanced takes what runs comfortably; quality chases the brain.
        assert_eq!(best("balanced", strong_red_risk, weak_green).cap, 4);
        assert_eq!(best("quality", strong_red_risk, weak_green).cap, 9);
    }

    #[test]
    fn unknown_lean_falls_back_to_balanced_order() {
        let a = c(5, 2, 8.0);
        let b = c(7, 1, 24.0);
        assert_eq!(
            offline_ordering("nonsense", a, b),
            offline_ordering("balanced", a, b)
        );
    }

    #[test]
    fn unknown_external_never_beats_a_running_local() {
        assert!(!external_beats_local("balanced", Some(5), None, Some(50.0), None));
    }

    #[test]
    fn any_external_rescues_when_nothing_local_runs() {
        assert!(external_beats_local("balanced", None, None, None, None));
        assert!(external_beats_local("balanced", None, Some(3), None, None));
    }

    #[test]
    fn recognized_external_needs_the_switch_margin() {
        // local 5, margin 2: external 7 wins, external 6 does not.
        assert!(external_beats_local("balanced", Some(5), Some(7), None, None));
        assert!(!external_beats_local("balanced", Some(5), Some(6), None, None));
    }

    #[test]
    fn speed_lean_defers_to_measured_speed_within_margin() {
        // caps within margin; external only wins with a KNOWN faster speed.
        assert!(external_beats_local("speed", Some(5), Some(5), Some(50.0), Some(20.0)));
        assert!(!external_beats_local("speed", Some(5), Some(5), Some(10.0), Some(20.0)));
        assert!(!external_beats_local("speed", Some(5), Some(5), None, Some(20.0)));
        // other leans never speed-arbitrate
        assert!(!external_beats_local("balanced", Some(5), Some(5), Some(50.0), Some(20.0)));
    }

    /// A person with a strong machine of their own: what takes an offline
    /// chat turn, by what they chose and by what is measured.
    #[test]
    fn the_server_takes_a_chat_turn_by_their_word_or_by_the_grades() {
        let known = best_external(&["Qwen3.8-27B-Q4_K_M.gguf".to_string()], "general").map(|(id, cap)| (vec![id], cap));
        let Some((models, cap)) = known else { panic!("the table knows this family") };
        let unknown = vec!["my-own-finetune".to_string()];
        // Never the server; and nothing connected.
        assert_eq!(server_takes(ServerPref::Device, "balanced", &models, "general", Some((1, None)), Some(40.0)), None);
        assert_eq!(server_takes(ServerPref::Server, "balanced", &[], "general", None, None), None);
        // Their word: the server whenever it answers, a model the table
        // does not know included.
        assert_eq!(server_takes(ServerPref::Server, "balanced", &models, "general", Some((10, Some(90.0))), None).map(|x| x.1), Some("your server: you chose it for chat"));
        assert_eq!(server_takes(ServerPref::Server, "balanced", &unknown, "general", Some((10, None)), None), Some(("my-own-finetune".to_string(), "your server: you chose it for chat")));
        // Auto: clearly stronger wins; an unknown family never wins on grades.
        assert_eq!(server_takes(ServerPref::Auto, "balanced", &models, "general", Some((cap - SWITCH_MARGIN, None)), None).map(|x| x.1), Some("your server: stronger for this task"));
        assert_eq!(server_takes(ServerPref::Auto, "balanced", &models, "general", Some((cap, None)), Some(80.0)), None);
        assert_eq!(server_takes(ServerPref::Auto, "balanced", &unknown, "general", Some((3, None)), Some(80.0)), None);
        // Auto, leaning to speed, grades close: the faster one, when both
        // speeds are measured.
        assert_eq!(server_takes(ServerPref::Auto, "speed", &models, "general", Some((cap, Some(20.0))), Some(80.0)).map(|x| x.1), Some("your server: faster for this task"));
        assert_eq!(server_takes(ServerPref::Auto, "speed", &models, "general", Some((cap, Some(90.0))), Some(80.0)), None);
        assert_eq!(server_takes(ServerPref::Auto, "speed", &models, "general", Some((cap, None)), Some(80.0)), None);
        // Nothing here runs: the server answers, known or not.
        assert_eq!(server_takes(ServerPref::Auto, "balanced", &unknown, "general", None, None).map(|x| x.1), Some("your server: no local model fits"));
        assert_eq!(server_pref(Some("server")), ServerPref::Server);
        assert_eq!(server_pref(Some("device")), ServerPref::Device);
        assert_eq!(server_pref(None), ServerPref::Auto);
        assert_eq!(server_pref(Some("auto")), ServerPref::Auto);
    }

    /// The everyday question and the person's server: held to the bar a
    /// model on this computer is held to, and it must have been fast.
    #[test]
    fn the_server_keeps_an_easy_question_when_it_is_as_good() {
        assert!(server_as_good("balanced", "easy", Some(8), Some(40.0), 8));
        assert!(!server_as_good("frontier", "easy", Some(8), Some(40.0), 8));
        assert!(server_as_good("frontier", "easy", Some(9), Some(40.0), 8));
        // Not a hard question, not an unknown model, not a slow or
        // unmeasured server. An unjudged question is an ordinary one:
        // Balanced keeps it, Online-first does not.
        assert!(!server_as_good("balanced", "hard", Some(9), Some(40.0), 8));
        assert!(server_as_good("balanced", "unknown", Some(9), Some(40.0), 8));
        assert!(!server_as_good("frontier", "unknown", Some(9), Some(40.0), 8));
        assert!(!server_as_good("balanced", "easy", None, Some(40.0), 8));
        assert!(!server_as_good("balanced", "easy", Some(9), Some(4.0), 8));
        assert!(!server_as_good("balanced", "easy", Some(9), None, 8));
    }

    /// "Hard questions only": a dial position of its own.
    #[test]
    fn the_dial_has_a_position_for_hard_questions_only() {
        assert_eq!(normalize_share("hard"), "hard");
        assert!(own_hardware_for_everyday("hard"));
        for other in ["frontier", "balanced", "local", ""] {
            assert!(!own_hardware_for_everyday(other));
        }
        // The live web's bar is Balanced's; it never decides on grades.
        assert_eq!(threshold_for("hard"), threshold_for("balanced"));
        assert!(!local_wins("hard", 10, 1));
    }

    #[test]
    fn hands_on_work_goes_to_the_stronger_of_the_persons_own_machines() {
        let d = |g| Some(("Ornith.gguf".to_string(), g));
        let s = |g| Some(("qwen3.8-27b".to_string(), g));
        let device = Some(HandsPlace::Device("Ornith.gguf".to_string()));
        let server = Some(HandsPlace::Server("qwen3.8-27b".to_string()));
        // Nothing at the bar: the leader keeps the work.
        assert_eq!(hands_place(ServerPref::Auto, d(7), s(7)), None);
        assert_eq!(hands_place(ServerPref::Auto, None, None), None);
        // One qualifies.
        assert_eq!(hands_place(ServerPref::Auto, d(8), s(7)), device);
        assert_eq!(hands_place(ServerPref::Auto, d(6), s(8)), server);
        // Both: the stronger, and this computer on a tie.
        assert_eq!(hands_place(ServerPref::Auto, d(8), s(9)), server);
        assert_eq!(hands_place(ServerPref::Auto, d(8), s(8)), device);
        // The person's word: never the other machine.
        assert_eq!(hands_place(ServerPref::Device, d(7), s(9)), None);
        assert_eq!(hands_place(ServerPref::Device, d(8), s(9)), device);
        assert_eq!(hands_place(ServerPref::Server, d(9), s(8)), server);
        assert_eq!(hands_place(ServerPref::Server, d(9), None), None);
    }

    #[test]
    fn a_server_model_takes_hands_on_work_only_when_recognized_and_at_the_bar() {
        let models = vec![
            "mystery.bin".to_string(),
            "Ministral-3-8B-Instruct-2512-Q4_K_M.gguf".to_string(),
            "Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf".to_string(),
        ];
        let (id, grade) = best_agent_external(&models, HANDS_BAR).unwrap();
        assert_eq!(id, "Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf");
        assert!(grade >= HANDS_BAR);
        // A name we do not recognize is never trusted with file changes,
        // nor is a recognized model below the bar.
        assert!(best_agent_external(&["mystery.bin".to_string()], DEVICE_WORKER_BAR).is_none());
        // A coder by name, too small for file changes; and one that states
        // no size at all.
        assert_eq!(params_b_in_name("Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf"), 30.0);
        assert_eq!(params_b_in_name("Qwen2.5-Coder-1.5B-Instruct-Q4_K_M.gguf"), 1.5);
        assert_eq!(params_b_in_name("gemma-4-E4B-it-Q4_K_M.gguf"), 0.0);
        assert_eq!(params_b_in_name("devstral-latest"), 0.0);
        assert!(best_agent_external(&["Qwen2.5-Coder-1.5B-Instruct-Q4_K_M.gguf".to_string()], HANDS_BAR).is_none());
        assert!(best_agent_external(&["devstral-latest".to_string()], HANDS_BAR).is_none());
        assert!(best_agent_external(&["devstral-latest".to_string()], DEVICE_WORKER_BAR).is_some());
        assert!(best_agent_external(&["Ministral-3-8B-Instruct-2512-Q4_K_M.gguf".to_string()], HANDS_BAR).is_none());
    }

    #[test]
    fn best_external_skips_unknown_families() {
        let models = vec![
            "totally-unknown-model.bin".to_string(),
            "Phi-4-mini-instruct-Q4_K_M.gguf".to_string(),
            "Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf".to_string(),
        ];
        let (id, cap) = best_external(&models, "code").unwrap();
        assert_eq!(id, "Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf");
        assert_eq!(cap, 9);
        assert!(best_external(&["mystery.bin".to_string()], "general").is_none());
    }
}
