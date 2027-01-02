//! Tauri commands for Holochain transcript operations.
//!
//! These commands are called from the frontend to record and retrieve
//! conversation transcripts. All operations are fire-and-forget from
//! the UI perspective — chat works even if Holochain is down.
//!
//! Agent identification: the frontend passes an `agent_key` (hex-encoded
//! agent pub key) for all zome operations. This is the canonical identifier
//! returned by `provision_all_agents` at startup.

use crate::holochain::HolochainManager;
use holochain_types::prelude::{ActionHash, ExternIO};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;

/// Wrapper that holds the HolochainManager once it's ready.
/// Registered in Tauri state at startup (before conductor starts).
pub struct HolochainState {
    pub manager: tokio::sync::OnceCell<HolochainManager>,
}

impl HolochainState {
    pub fn new() -> Self {
        Self {
            manager: tokio::sync::OnceCell::new(),
        }
    }

    pub fn get(&self) -> Result<&HolochainManager, String> {
        self.manager
            .get()
            .ok_or_else(|| "Holochain conductor is still starting...".to_string())
    }
}

/// Conversation record returned to the frontend.
#[derive(Serialize, Deserialize, Clone)]
pub struct ConversationInfo {
    pub hash: String,
    pub ai_personality_id: String,
    pub ai_personality_name: String,
    pub model_used: String,
    pub started_at: i64,
    /// When a turn was last recorded (micros) - what the conversation list
    /// orders by, so continuing an old conversation brings it back to the
    /// top. Kept in the local list cache (the records entry only knows
    /// when it started); None for conversations untouched since this
    /// existed, which fall back to started_at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_active_at: Option<i64>,
    pub title: Option<String>,
    /// External app that drove this conversation over the API (None = in-app).
    pub source: Option<String>,
    /// The project it was held in, by the project's identity: a session in
    /// a project folder here, or another program's session that ran in one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The name that project is known by where the conversation was held
    /// (its folder's last part), for a project not opened on this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// The agent (generation) whose chain holds this conversation —
    /// transcript reads must be routed to this agent, not the AI's
    /// current one (see HolochainManager::agent_lineage).
    pub agent_key: String,
}

/// Token usage statistics.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TokenUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
    pub tokens_per_second: Option<f32>,
}

/// Transcript entry returned to the frontend.
#[derive(Serialize, Clone)]
pub struct TranscriptEntryInfo {
    pub hash: String,
    pub role: String,
    pub content: String,
    pub sequence: u32,
    pub timestamp: i64,
    pub model: String,
    pub model_hash: Option<String>,
    pub provider_fingerprint: Option<String>,
    pub thinking: Option<String>,
    pub tokens: Option<TokenUsage>,
    pub sources: Option<Vec<SourceRef>>,
    pub system_prompt: Option<String>,
    pub mode: Option<String>,
    pub attachments: Option<AttachmentInfo>,
    pub images: Option<Vec<ImageAttachmentInfo>>,
    pub grounded: Option<Vec<GroundedSource>>,
    /// What another model said about the changes this reply made.
    pub review: Option<serde_json::Value>,
    pub library: Option<Vec<LibraryDoc>>,
    pub runtime: Option<RuntimeInfo>,
    pub routing_reason: Option<String>,
    pub routing_task: Option<String>,
    /// The user stopped this reply; content is as far as it got.
    pub stopped: Option<bool>,
    /// The reply ran out of room before it was finished.
    pub ran_out: Option<bool>,
    /// What memory gave the reply (None for replies from before it was
    /// recorded, and for the person's own messages).
    pub given: Option<crate::memory_block::GivenRecord>,
    /// The health gate's verdict on the turn, when it was recorded.
    pub health: Option<bool>,
    /// The line the reply gets under it, from that record.
    pub given_line: Option<crate::memory_quotes::ReplyLine>,
    pub agent_log: Option<serde_json::Value>,
    pub folder_path: Option<String>,
    /// What was kept with it later, each on its own (not for the page).
    #[serde(skip)]
    pub kept: Vec<KeptWithReply>,
}

/// `start_conversation` since coordinator 9: the conversation is listed at
/// `anchor` - the AI's founding key, the same on every device of the person -
/// or at this cell's own key when absent.
#[derive(Serialize, Debug)]
struct StartConversationInput {
    cipher: Vec<u8>,
    nonce: Vec<u8>,
    anchor: Option<holochain_types::prelude::AgentPubKey>,
}

#[derive(Serialize, Debug)]
struct DeleteAtInput {
    conversation_hash: ActionHash,
    anchor: Option<holochain_types::prelude::AgentPubKey>,
}

fn agent_key_from_hex(hex_key: &str) -> Option<holochain_types::prelude::AgentPubKey> {
    hex::decode(hex_key).ok().filter(|b| b.len() == 39).map(holochain_types::prelude::AgentPubKey::from_raw_39)
}

/// The founding key of the AI whose device agent is `agent_key`: the first
/// agent key the AI ever had (`foundingKey` on the AI record), the address
/// every device lists its conversations at. Falls back to the agent itself
/// (an AI founded on this device, or a record from before the field).
pub(crate) fn founding_key_for(app: &tauri::AppHandle, agent_key: &str) -> String {
    use tauri_plugin_store::StoreExt;
    let Ok(store) = app.store(crate::profile::store_path(app, "ai-data.json")) else { return agent_key.to_string() };
    let list = match store.get("custom-ais") {
        Some(serde_json::Value::Array(a)) => a,
        Some(serde_json::Value::String(raw)) => serde_json::from_str::<Vec<serde_json::Value>>(&raw).unwrap_or_default(),
        _ => Vec::new(),
    };
    founding_from_list(&list, agent_key)
}

pub(crate) fn founding_from_list(ais: &[serde_json::Value], agent_key: &str) -> String {
    ais.iter()
        .find(|ai| ai["agentPubKey"] == agent_key || ai["id"] == agent_key)
        .and_then(|ai| ai["foundingKey"].as_str())
        .filter(|f| !f.is_empty())
        .map(String::from)
        .unwrap_or_else(|| agent_key.to_string())
}

/// The twins folded into the AI whose device agent is `agent_key` (two
/// starters that are one AI to the person, `config_sync::fold_twins`): each
/// twin's founding key and, when it has a cell here, its device agent. The
/// AI's lists and memory read these too.
pub(crate) fn folded_twins_for(app: &tauri::AppHandle, agent_key: &str) -> Vec<(String, Option<String>)> {
    use tauri_plugin_store::StoreExt;
    let Ok(store) = app.store(crate::profile::store_path(app, "ai-data.json")) else { return Vec::new() };
    let list = match store.get("custom-ais") {
        Some(serde_json::Value::Array(a)) => a,
        Some(serde_json::Value::String(raw)) => serde_json::from_str::<Vec<serde_json::Value>>(&raw).unwrap_or_default(),
        _ => Vec::new(),
    };
    folded_twins_from_list(&list, agent_key)
}

/// The founding keys of the twins folded into the AI founded as `founding`.
pub(crate) fn folded_foundings(app: &tauri::AppHandle, founding: &str) -> Vec<String> {
    use tauri_plugin_store::StoreExt;
    let Ok(store) = app.store(crate::profile::store_path(app, "ai-data.json")) else { return Vec::new() };
    let list = match store.get("custom-ais") {
        Some(serde_json::Value::Array(a)) => a,
        Some(serde_json::Value::String(raw)) => serde_json::from_str::<Vec<serde_json::Value>>(&raw).unwrap_or_default(),
        _ => Vec::new(),
    };
    crate::config_sync::folded_into(&list, founding)
        .into_iter()
        .filter_map(|twin| twin["foundingKey"].as_str().or_else(|| twin["agentPubKey"].as_str()).filter(|f| !f.is_empty() && *f != founding).map(String::from))
        .collect()
}

pub(crate) fn folded_twins_from_list(ais: &[serde_json::Value], agent_key: &str) -> Vec<(String, Option<String>)> {
    let leader = founding_from_list(ais, agent_key);
    crate::config_sync::folded_into(ais, &leader)
        .into_iter()
        .filter_map(|twin| {
            let agent = twin["agentPubKey"].as_str().filter(|a| !a.is_empty()).map(String::from);
            let founding = twin["foundingKey"].as_str().filter(|f| !f.is_empty()).map(String::from).or_else(|| agent.clone())?;
            Some((founding, agent))
        })
        .collect()
}

/// Encrypted entry as stored in the zome (cipher + nonce).
#[derive(Deserialize, Debug)]
pub(crate) struct EncryptedEntryRaw {
    pub cipher: Vec<u8>,
    pub nonce: Vec<u8>,
}

/// A cited source attached to an assistant message (web-search provenance).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SourceRef {
    pub url: String,
    pub title: String,
}

/// What the model actually received as attached context (the file content
/// folded into the prompt). Hash + byte size are always recorded; the content
/// itself is stored only when small enough to stay under the entry cipher cap.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AttachmentInfo {
    pub bytes: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

/// A recorded image attachment — what a vision model actually received this turn.
/// `sha256` + `bytes` + `mime` are always recorded (the provenance anchor that
/// grounded claims point back to); the `content` data-URL is kept only when small
/// enough to stay under the entry cipher cap, so a reloaded conversation can still
/// show the thumbnail. Large images record hash-only.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ImageAttachmentInfo {
    pub filename: String,
    pub mime: String,
    pub bytes: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

/// A grounded source — a factual claim in an answer anchored to its supporting
/// verbatim quote + character span in an attached document (the verifiable chain
/// claim → quote+offset → doc SHA-256), or a coarse image-hash link. Typed
/// alongside the web `sources`; surfaced together in the "Sources" UI.
/// A document from the AI's own library whose passages were GIVEN to the model
/// for this reply (matched by meaning to the question). Names and counts only:
/// the passages themselves are not recorded - every record rides the Vault
/// backup twice over, and the size backstop trims a reply's own words, never
/// a provenance field. "Given" is not "used": tying a claim to a quote stays
/// the job of `grounded`.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LibraryDoc {
    pub doc_id: String,
    /// The name the person knows it by (its title, else its file name).
    pub name: String,
    /// How many of its passages were given.
    pub passages: u32,
    /// The best match score among them (0..1).
    #[serde(default)]
    pub best: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GroundedSource {
    pub kind: String, // "document" | "image"
    pub doc_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Vec<u32>>, // [start, end] char offsets, or absent
}

/// An encrypted grounding annotation — links a set of grounded sources to an
/// already-recorded message (by its action-hash hex). Written as its own
/// `ConversationToEntries` entry via the existing `record_message` zome fn (so NO
/// integrity-zome change / DNA-hash churn), letting the on-demand "Verify sources"
/// button persist exactly like auto-grounding. Discriminated from a message on
/// read by the `annotation` marker; merged into its target on read.
#[derive(Serialize, Deserialize, Debug)]
struct GroundingAnnotationPlain {
    annotation: String, // always "grounding"
    target_hash: String,
    #[serde(default)]
    grounded: Option<Vec<GroundedSource>>,
    /// The result of "Review changes" on that message (review.rs). Under the
    /// same marker, so an app from before it passes over it, and a restore
    /// and the move between lines carry it as they carry the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    review: Option<serde_json::Value>,
    /// What came into the project from the copy this conversation works in,
    /// or was taken back out (project_changes.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    brought: Option<crate::project_changes::Brought>,
    /// The person pressed Undo on that reply's changes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    undone: bool,
    timestamp: i64,
}

/// What was kept with a reply after it was recorded, for a project's changes.
#[derive(Clone, Debug)]
pub(crate) struct KeptWithReply {
    pub about: String,
    pub at: i64,
    pub review: Option<serde_json::Value>,
    pub brought: Option<crate::project_changes::Brought>,
    pub undone: bool,
}

impl GroundingAnnotationPlain {
    /// What a project's changes read of it, if anything.
    fn kept(&self) -> Option<KeptWithReply> {
        (self.review.is_some() || self.brought.is_some() || self.undone)
            .then(|| KeptWithReply { about: self.target_hash.clone(), at: self.timestamp, review: self.review.clone(), brought: self.brought.clone(), undone: self.undone })
    }
}

/// Runtime provenance — which build/mode produced the generation.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RuntimeInfo {
    pub app_version: String,
    pub online: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
}

/// Optional provenance bundle passed in alongside a recorded message.
#[derive(Deserialize, Default, Debug)]
pub struct Provenance {
    #[serde(default)]
    pub sources: Option<Vec<SourceRef>>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub attachments: Option<AttachmentInfo>,
    #[serde(default)]
    pub images: Option<Vec<ImageAttachmentInfo>>,
    #[serde(default)]
    pub grounded: Option<Vec<GroundedSource>>,
    #[serde(default)]
    pub library: Option<Vec<LibraryDoc>>,
    #[serde(default)]
    pub runtime: Option<RuntimeInfo>,
    /// Why the router picked this turn's model (Auto modes; None = the user
    /// picked the model). Human-readable, shown in receipts.
    #[serde(default)]
    pub routing_reason: Option<String>,
    /// Online turns: the provider's own fingerprint for the backend
    /// configuration that answered (`system_fingerprint`), when it sent one.
    /// The provider's claim - the online sibling of `model_hash`.
    #[serde(default)]
    pub provider_fingerprint: Option<String>,
    /// The classified routing task for this turn ("code" | "math" |
    /// "reasoning" | "general").
    #[serde(default)]
    pub routing_task: Option<String>,
    /// The user stopped this reply; content is as far as it got.
    #[serde(default)]
    pub stopped: Option<bool>,
    /// The reply ran out of room before it was finished.
    #[serde(default)]
    pub ran_out: Option<bool>,
    /// What memory gave the reply: the search's report and pointers to the
    /// exchanges, never their text.
    #[serde(default)]
    pub given: Option<crate::memory_block::GivenRecord>,
}

/// Plaintext message payload (lives INSIDE the ciphertext). Provenance fields
/// are all optional and `skip_serializing_if` empty, so pre-provenance entries
/// deserialize cleanly (missing → None) and new entries stay compact.
#[derive(Serialize, Deserialize, Debug)]
struct MessagePlain {
    pub role: String,
    pub content: String,
    pub sequence: u32,
    pub timestamp: i64,
    pub model: String,
    /// sha256 of the exact model artifact that answered - provenance a
    /// filename alone cannot prove. Absent for online models and files
    /// not yet hashed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_hash: Option<String>,
    /// Online turns: the provider's backend fingerprint, as it reported it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_fingerprint: Option<String>,
    pub thinking: Option<String>,
    pub tokens: Option<TokenUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<SourceRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<AttachmentInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<ImageAttachmentInfo>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grounded: Option<Vec<GroundedSource>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<Vec<LibraryDoc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<RuntimeInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing_task: Option<String>,
    /// The user stopped this reply; content is as far as it got.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<bool>,
    /// The reply ran out of room before it was finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran_out: Option<bool>,
    /// What memory gave the reply. Like the fields above it lives in the
    /// encrypted plaintext only: no DNA change, old entries read back None.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given: Option<crate::memory_block::GivenRecord>,
    /// The health gate's verdict on the turn: the person's message as it
    /// was judged, and a reply as the message it answers. None: recorded
    /// before the verdict was, or the gate could not run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<bool>,
    /// The agent turn's working log (steps/narration/thoughts/permission
    /// receipts + stats), opaque JSON owned by the frontend. The plaintext
    /// schema is client-side and encrypted before the zome sees it, so this
    /// needs NO DNA change and old entries read back as None.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_log: Option<serde_json::Value>,
    /// Workspace folder the turn worked in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_path: Option<String>,
}

/// Ciphertext payload sent to the zome.
#[derive(Serialize, Debug)]
struct EncryptedInput {
    cipher: Vec<u8>,
    nonce: Vec<u8>,
}

fn now_micros() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as i64)
        .unwrap_or(0)
}

/// Provision a Holochain agent for an AI personality.
/// `ai_id` is the stable local ID used as the lair seed tag.
/// Returns the agent pub key as a hex string.
#[tauri::command]
pub async fn provision_ai_agent(
    ai_id: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<String, String> {
    hc_state.get()?.provision_agent(&ai_id).await
}

/// Provision agents for multiple AIs at once (used at startup).
/// `ai_ids` are the stable local IDs used as lair seed tags.
/// Returns a map of AI ID → agent pub key hex.
///
/// Error contract for the caller's retry logic: "still starting" (from
/// `get()`) means try again shortly; any other error means every install
/// failed the same way (e.g. the happ file is unreadable) and retrying
/// won't change the answer - surface it instead.
#[tauri::command]
pub async fn provision_all_agents(
    ai_ids: Vec<String>,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<std::collections::HashMap<String, String>, String> {
    let manager = hc_state.get()?;
    let mut results = std::collections::HashMap::new();
    let total = ai_ids.len();
    let mut last_err: Option<String> = None;

    for ai_id in ai_ids {
        match manager.provision_agent(&ai_id).await {
            Ok(key) => {
                results.insert(ai_id, key);
            }
            Err(e) => {
                log::warn!("Failed to provision agent for AI {}: {}", ai_id, e);
                last_err = Some(e);
            }
        }
    }

    if results.is_empty() {
        if let Some(e) = last_err {
            return Err(format!("Provisioning failed for all {} AIs: {}", total, e));
        }
    }

    Ok(results)
}

/// The conversation started last, and when it was done: (the AI, title,
/// source and project it was asked with; when; its id).
static LAST_START: std::sync::LazyLock<tokio::sync::Mutex<Option<(String, std::time::Instant, String)>>> = std::sync::LazyLock::new(|| tokio::sync::Mutex::new(None));

/// The same start asked again within this long of the first being done is
/// the first, sent twice: the page's call is sent again by the webview
/// when the page is left while the call is in flight (seen 2026-12-08: one
/// message, two conversations a second apart). Nobody starts two
/// conversations with the same AI and the same first words this fast.
const REPEATED_START: std::time::Duration = std::time::Duration::from_millis(1500);

/// The id to answer with when this start repeats the last one.
fn repeated_start<'a>(last: Option<&'a (String, std::time::Instant, String)>, asked: &str, now: std::time::Instant) -> Option<&'a str> {
    last.filter(|(same, done, _)| same == asked && now.saturating_duration_since(*done) < REPEATED_START).map(|(_, _, id)| id.as_str())
}

/// Start a new conversation for an AI agent.
/// `agent_key` is the hex-encoded agent pub key.
#[tauri::command]
pub async fn start_conversation(
    app: tauri::AppHandle,
    agent_key: String,
    ai_name: String,
    model: String,
    title: Option<String>,
    source: Option<String>,
    // The project the conversation is held in, by its identity.
    project: Option<String>,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<String, String> {
    // The move's pass gives way to this call (move_07::give_way).
    let _person = crate::move_07::person_call();
    let manager = hc_state.get()?;
    let project = project.filter(|p| !p.trim().is_empty());
    // One start at a time, so a start sent twice meets the first one done.
    let asked = format!("{agent_key}\n{}\n{}\n{}", title.as_deref().unwrap_or(""), source.as_deref().unwrap_or(""), project.as_deref().unwrap_or(""));
    let mut last_start = LAST_START.lock().await;
    if let Some(id) = repeated_start(last_start.as_ref(), &asked, std::time::Instant::now()) {
        log::info!("[records] a conversation start came twice: answered with {}…, nothing written", &id[..id.len().min(16)]);
        return Ok(id.to_string());
    }

    // Phase A: conversation metadata is encrypted with the user data key
    // before it ever reaches the zome. `source` names the external app for
    // API-driven conversations (None = the in-app chat).
    let started_at = now_micros();
    let mut plain = serde_json::json!({
        "ai_personality_id": agent_key,
        "ai_personality_name": ai_name,
        "model_used": model,
        "started_at": started_at,
        "title": title,
        "source": source,
    });
    if let Some(p) = &project {
        plain["project"] = serde_json::json!(p);
    }
    let plain_bytes = serde_json::to_vec(&plain)
        .map_err(|e| format!("Failed to serialize: {}", e))?;
    let key = manager.data_key()?;
    let (nonce, cipher) = crate::transcript_crypto::encrypt(&key, &plain_bytes)?;

    let founding = founding_key_for(&app, &agent_key);
    let hex_hash = if manager.is_provisioned(&agent_key).await {
        // The 0.6 line first: its hash is the id (a device still on 0.6
        // adds to the conversation under it), then the 0.7 line.
        let anchor = if founding != agent_key { agent_key_from_hex(&founding) } else { None };
        let payload = ExternIO::encode(StartConversationInput { cipher, nonce: nonce.to_vec(), anchor })
            .map_err(|e| format!("Failed to encode input: {}", e))?;
        let result = manager
            .call_zome(&agent_key, "transcript", "start_conversation", payload)
            .await?;
        let hash: ActionHash = ExternIO::decode(&result)
            .map_err(|e| format!("Failed to decode conversation hash: {}", e))?;
        let hex_hash = hex::encode(hash.get_raw_39());
        crate::hc07::also_start_conversation(&agent_key, &founding, key, hex_hash.clone(), plain.clone());
        hex_hash
    } else {
        // No 0.6 cell for this AI here: the 0.7 line alone, under a fresh id.
        crate::hc07::write_07_alone(&agent_key).await?;
        let id = crate::transcript_ids::fresh_id();
        crate::hc07::write_start_conversation(&agent_key, &founding, key, &id, plain.clone()).await?;
        id
    };
    log::info!("[records] conversation {}… started for {}… (source {})", &hex_hash[..hex_hash.len().min(16)], &agent_key[..agent_key.len().min(12)], source.as_deref().unwrap_or("the app"));
    crate::vault_escrow::schedule_full_backup_for(&app, &agent_key);
    // Write-through: the new conversation is visible in cached lists
    // immediately, even if full reads are struggling on a loaded box.
    let info = ConversationInfo {
        hash: hex_hash.clone(),
        ai_personality_id: agent_key.clone(),
        ai_personality_name: ai_name.clone(),
        model_used: model.clone(),
        started_at,
        last_active_at: Some(started_at),
        title: title.clone(),
        source: source.clone(),
        project: project.clone(),
        project_name: None,
        agent_key: agent_key.clone(),
    };
    // Known to the words kept for search from its first message, so each
    // turn can be found as soon as it is recorded: the person may open
    // another conversation and ask about this one straight away.
    if source.as_deref() != Some(WORKSPACE_MEMORY_SOURCE) {
        crate::transcript_search::note_started(&app, &info);
    }
    crate::conversation_cache::append_to_cache(&app, &agent_key, info);
    if source.as_deref() == Some(WORKSPACE_MEMORY_SOURCE) {
        if let Some(folder) = title.as_deref() {
            project_memory_index_add(&app, folder, &agent_key, &hex_hash);
        }
    }
    *last_start = Some((asked, std::time::Instant::now(), hex_hash.clone()));
    Ok(hex_hash)
}

#[cfg(test)]
mod repeated_start_tests {
    use super::*;

    #[test]
    fn a_start_sent_twice_is_answered_with_the_first() {
        let done = std::time::Instant::now();
        let last = ("ai\nTrip to Porto\n\n".to_string(), done, "conv-1".to_string());
        let soon = done + std::time::Duration::from_millis(40);
        assert_eq!(repeated_start(Some(&last), "ai\nTrip to Porto\n\n", soon), Some("conv-1"));
        // Other first words, another AI, or later: a conversation of its own.
        assert_eq!(repeated_start(Some(&last), "ai\nFlour order\n\n", soon), None);
        assert_eq!(repeated_start(Some(&last), "other\nTrip to Porto\n\n", soon), None);
        assert_eq!(repeated_start(Some(&last), "ai\nTrip to Porto\n\n", done + REPEATED_START), None);
        assert_eq!(repeated_start(None, "ai\nTrip to Porto\n\n", soon), None);
    }
}

/// Serialized-plaintext budget: the zome caps CIPHERTEXT at 1 MiB
/// (`MAX_CIPHER_BYTES` in the integrity zome) and encryption adds only a
/// small constant, so staying under 1,000,000 plaintext bytes is safe.
const PLAIN_BUDGET: usize = 1_000_000;

/// Shrink an oversized entry until it fits the zome's size cap - losing
/// detail beats losing the turn. Rungs mirror the frontend ladder: drop
/// thoughts, cap step details, keep the log's ends with a gap marker, drop
/// the log, and as a last resort truncate the content itself.
fn shrink_to_budget(plain: &mut MessagePlain) {
    fn size(p: &MessagePlain) -> usize {
        serde_json::to_vec(p).map(|v| v.len()).unwrap_or(usize::MAX)
    }
    fn items(p: &mut MessagePlain) -> Option<&mut Vec<serde_json::Value>> {
        p.agent_log.as_mut()?.get_mut("items")?.as_array_mut()
    }
    if size(plain) <= PLAIN_BUDGET {
        return;
    }
    // Rung 1: thoughts are the bulkiest optional detail.
    if let Some(list) = items(plain) {
        list.retain(|i| i["type"] != "thought");
    }
    if size(plain) <= PLAIN_BUDGET {
        return;
    }
    // Rung 2: cap per-step detail text.
    if let Some(list) = items(plain) {
        for i in list.iter_mut() {
            if let Some(d) = i["action"]["detail"].as_str() {
                if d.len() > 200 {
                    let capped = format!("{}..", d.chars().take(200).collect::<String>());
                    i["action"]["detail"] = serde_json::Value::String(capped);
                }
            }
        }
    }
    if size(plain) <= PLAIN_BUDGET {
        return;
    }
    // Rung 3: keep the story's ends with an honest gap marker.
    if let Some(list) = items(plain) {
        if list.len() > 80 {
            let trimmed = list.len() - 80;
            let mut kept: Vec<serde_json::Value> = list[..40].to_vec();
            kept.push(serde_json::json!({
                "id": "log-trimmed",
                "type": "narration",
                "text": format!(".. {} steps trimmed to fit the transcript ..", trimmed),
            }));
            kept.extend_from_slice(&list[list.len() - 40..]);
            *list = kept;
        }
    }
    if size(plain) <= PLAIN_BUDGET {
        return;
    }
    // Rung 4: the log goes entirely before the words do. What the turn
    // changed in the project is small and stays.
    plain.agent_log = plain.agent_log.as_ref().filter(|log| !log["changes"].is_null()).map(|log| serde_json::json!({ "items": [], "surface": log["surface"], "changes": log["changes"] }));
    if size(plain) <= PLAIN_BUDGET {
        return;
    }
    // Rung 5: truncate the content itself (safe on a char boundary).
    let over = size(plain).saturating_sub(PLAIN_BUDGET) + 64;
    let keep = plain.content.len().saturating_sub(over);
    let mut cut = keep;
    while cut > 0 && !plain.content.is_char_boundary(cut) {
        cut -= 1;
    }
    plain.content.truncate(cut);
    plain.content.push_str(" ..[trimmed to fit the transcript]");
}

/// Record a message in a conversation.
/// `agent_key` is the hex-encoded agent pub key.
#[tauri::command]
pub async fn record_transcript_entry(
    app: tauri::AppHandle,
    agent_key: String,
    conversation_hash: String,
    role: String,
    content: String,
    sequence: u32,
    model: String,
    thinking: Option<String>,
    tokens: Option<TokenUsage>,
    provenance: Option<Provenance>,
    agent_log: Option<serde_json::Value>,
    folder_path: Option<String>,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<String, String> {
    // The move's pass gives way to this call (move_07::give_way).
    let _person = crate::move_07::person_call();
    // The conversation's v1 hash, when it has one (a fresh id has none).
    let v1_conv = crate::transcript_ids::v1_hash(&conversation_hash);
    let (seq_for_search, role_for_search, content_for_search) = (sequence, role.clone(), content.clone());

    let manager = hc_state.get()?;

    // A project-memory revision (from the app's Remember/curate paths or the
    // MCP tool): the folder's cache takes the new content the moment the
    // write lands (below) - a read never walks the records for it again.
    let is_memory_write = model == "workspace-memory";
    let memory_folder: Option<String> = if is_memory_write {
        folder_path.clone().or_else(|| project_memory_folder_for(&app, &conversation_hash))
    } else {
        None
    };
    // `content` is moved into the record below; keep the copy the cache needs.
    let memory_content: Option<String> = memory_folder.as_ref().map(|_| content.clone());

    // Phase A: message content is encrypted with the user data key.
    // The project a session's turn is in (a tools session has a working
    // folder and no project).
    let in_tools_session = {
        use tauri::Manager as _;
        app.state::<crate::agent_bridge::AgentBridgeState>().is_tools_session().await
    };
    let folder_for_keeping: Option<String> = folder_path.clone().filter(|f| !f.is_empty() && !is_memory_write && !in_tools_session);
    let prov = provenance.unwrap_or_default();
    let (given_for_search, stopped_for_search) = (prov.given.as_ref().is_some_and(crate::memory_block::GivenRecord::gave_exchanges), prov.stopped == Some(true));
    let from_memory_for_search = prov.given.as_ref().is_some_and(crate::memory_block::GivenRecord::gave_anything);
    let model_hash = crate::model_hash::get(&app, &model);
    // Every turn is recorded with the health gate's verdict, wherever it
    // was answered: a marked turn is never given to an online AI later.
    let health = crate::memory_health::at_record(&app, &conversation_hash, &role, &content).await;
    let plain = MessagePlain {
        role,
        content,
        sequence,
        timestamp: now_micros(),
        model,
        model_hash,
        provider_fingerprint: prov.provider_fingerprint,
        thinking,
        tokens,
        sources: prov.sources,
        system_prompt: prov.system_prompt,
        mode: prov.mode,
        attachments: prov.attachments,
        images: prov.images,
        grounded: prov.grounded,
        library: prov.library.filter(|l| !l.is_empty()),
        runtime: prov.runtime,
        routing_reason: prov.routing_reason,
        routing_task: prov.routing_task,
        stopped: prov.stopped,
        ran_out: prov.ran_out,
        given: prov.given,
        health,
        agent_log,
        folder_path,
    };
    // Final size guard: the integrity zome rejects entries over 1 MiB of
    // ciphertext, and a rejected write means a LOST turn. The frontend
    // slims agent logs first; this backstop makes overflow impossible for
    // every caller.
    let mut plain = plain;
    shrink_to_budget(&mut plain);
    let plain_bytes = serde_json::to_vec(&plain)
        .map_err(|e| format!("Failed to serialize: {}", e))?;
    let key = manager.data_key()?;
    let (nonce, cipher) = crate::transcript_crypto::encrypt(&key, &plain_bytes)?;

    #[derive(serde::Serialize, Debug)]
    struct RecordMessageInput {
        conversation_hash: ActionHash,
        cipher: Vec<u8>,
        nonce: Vec<u8>,
    }

    let id = match v1_conv {
        Some(conv_hash) if manager.is_provisioned(&agent_key).await => {
            let payload = ExternIO::encode(RecordMessageInput {
                conversation_hash: conv_hash,
                cipher,
                nonce: nonce.to_vec(),
            })
            .map_err(|e| format!("Failed to encode input: {}", e))?;
            let result = manager
                .call_zome(&agent_key, "transcript", "record_message", payload)
                .await?;
            let hash: ActionHash = ExternIO::decode(&result)
                .map_err(|e| format!("Failed to decode entry hash: {}", e))?;
            let id = hex::encode(hash.get_raw_39());
            // The 0.7 line too, under the same ids.
            if let Ok(value) = serde_json::to_value(&plain) {
                crate::hc07::also_record_message(&agent_key, key, conversation_hash.clone(), id.clone(), value);
            }
            id
        }
        _ => record_on_07(&agent_key, key, &conversation_hash, &plain).await?,
    };

    if let (Some(folder), Some(text)) = (memory_folder.as_deref(), memory_content.as_deref()) {
        project_memory_cache_set(&app, folder, Some(text)).await;
    } else if is_memory_write {
        // Folder unknown: nothing to write through; drop every copy so no
        // stale one survives.
        PROJECT_MEMORY_CACHE.lock().await.clear();
    }

    crate::vault_escrow::schedule_full_backup_for(&app, &agent_key);
    // The conversation was just continued: it moves to the top of the list.
    let at = now_micros();
    crate::conversation_cache::touch(&app, &conversation_hash, at);
    // Search sees the turn now, without a rebuild.
    crate::transcript_search::note_recorded(&app, &conversation_hash, seq_for_search, &role_for_search, &content_for_search, at, given_for_search, from_memory_for_search, stopped_for_search, health == Some(true));
    // A project's changes list it now too.
    if let Some(folder) = folder_for_keeping.as_deref() {
        crate::project_changes::note_recorded(&app, &agent_key, &conversation_hash, folder, &entry_info(id.clone(), plain));
    }
    // Memory's index reads it on its next pass, which this starts.
    if !is_memory_write {
        crate::memory_reading::note_recorded_here(&app, &conversation_hash);
    }
    // A finished reply: its exchange waits to be looked at in idle time,
    // for whether it settled something worth keeping.
    crate::memory_keeping::recorded(
        &app,
        &crate::memory_keeping::RecordedTurn { role: &role_for_search, stopped: stopped_for_search, own_write: is_memory_write, content: &content_for_search },
        crate::memory_keeping::Waiting {
            conversation: conversation_hash.clone(),
            seq: seq_for_search,
            ai: founding_key_for(&app, &agent_key),
            agent: agent_key.clone(),
            project: folder_for_keeping.as_deref().map(|f| crate::project_identity::project_identity(std::path::Path::new(f))),
        },
    );
    Ok(id)
}

/// A message or annotation where the 0.6 line cannot take it (the AI has no
/// 0.6 cell here, or the conversation exists on the 0.7 line alone): written
/// to the 0.7 line, awaited, under a fresh id.
async fn record_on_07<T: serde::Serialize>(agent_key: &str, key: [u8; 32], conversation_id: &str, plain: &T) -> Result<String, String> {
    // A conversation on the 0.7 line alone takes its messages there; one
    // with a v1 hash goes there only when the 0.6 line cannot take it.
    if crate::transcript_ids::v1_hash(conversation_id).is_some() {
        crate::hc07::write_07_alone(agent_key).await?;
    } else if crate::conductor::ports(flowsta_hc_lines::Line::V07).is_none() {
        return Err("Holochain conductor is still starting...".to_string());
    }
    let id = crate::transcript_ids::fresh_id();
    let value = serde_json::to_value(plain).map_err(|e| e.to_string())?;
    crate::hc07::write_record_message(agent_key, key, conversation_id, &id, value).await?;
    Ok(id)
}

/// Persist an on-demand grounding result, linked to the message it annotates.
/// Encrypted and written as its own conversation entry via the existing
/// `record_message` zome fn (no zome change), so reopening the conversation shows
/// the grounding — just like auto-grounding, which rides with the message itself.
/// `target_hash` is the annotated message's action-hash hex.
#[tauri::command]
pub async fn record_grounding_annotation(
    app: tauri::AppHandle,
    agent_key: String,
    conversation_hash: String,
    target_hash: String,
    grounded: Vec<GroundedSource>,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<String, String> {
    let plain = GroundingAnnotationPlain { annotation: "grounding".to_string(), target_hash, grounded: Some(grounded), review: None, brought: None, undone: false, timestamp: now_micros() };
    record_annotation(app, agent_key, conversation_hash, plain, hc_state).await
}

/// Keep the result of "Review changes" with the reply it is about.
#[tauri::command]
pub async fn record_review(
    app: tauri::AppHandle,
    agent_key: String,
    conversation_hash: String,
    target_hash: String,
    review: serde_json::Value,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<String, String> {
    let plain = GroundingAnnotationPlain { annotation: "grounding".to_string(), target_hash, grounded: None, review: Some(review), brought: None, undone: false, timestamp: now_micros() };
    record_annotation(app, agent_key, conversation_hash, plain, hc_state).await
}

/// Keep with the newest reply what was brought into the project from the
/// conversation's copy of it, or that it was undone: a project's changes
/// name what was done in a copy once it is in the project.
#[tauri::command]
pub async fn record_brought(
    app: tauri::AppHandle,
    agent_key: String,
    conversation_hash: String,
    target_hash: String,
    brought: crate::project_changes::Brought,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<String, String> {
    let plain = GroundingAnnotationPlain { annotation: "grounding".to_string(), target_hash, grounded: None, review: None, brought: Some(brought), undone: false, timestamp: now_micros() };
    record_annotation(app, agent_key, conversation_hash, plain, hc_state).await
}

/// Keep with a reply that its changes were undone.
#[tauri::command]
pub async fn record_undone(app: tauri::AppHandle, agent_key: String, conversation_hash: String, target_hash: String, hc_state: State<'_, Arc<HolochainState>>) -> Result<String, String> {
    let plain = GroundingAnnotationPlain { annotation: "grounding".to_string(), target_hash, grounded: None, review: None, brought: None, undone: true, timestamp: now_micros() };
    record_annotation(app, agent_key, conversation_hash, plain, hc_state).await
}

async fn record_annotation(
    app: tauri::AppHandle,
    agent_key: String,
    conversation_hash: String,
    plain: GroundingAnnotationPlain,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<String, String> {
    let v1_conv = crate::transcript_ids::v1_hash(&conversation_hash);

    let manager = hc_state.get()?;
    let plain_bytes = serde_json::to_vec(&plain)
        .map_err(|e| format!("Failed to serialize: {}", e))?;
    let key = manager.data_key()?;
    let (nonce, cipher) = crate::transcript_crypto::encrypt(&key, &plain_bytes)?;

    #[derive(serde::Serialize, Debug)]
    struct RecordMessageInput {
        conversation_hash: ActionHash,
        cipher: Vec<u8>,
        nonce: Vec<u8>,
    }

    let id = match v1_conv {
        Some(conv_hash) if manager.is_provisioned(&agent_key).await => {
            let payload = ExternIO::encode(RecordMessageInput {
                conversation_hash: conv_hash,
                cipher,
                nonce: nonce.to_vec(),
            })
            .map_err(|e| format!("Failed to encode input: {}", e))?;
            let result = manager
                .call_zome(&agent_key, "transcript", "record_message", payload)
                .await?;
            let hash: ActionHash = ExternIO::decode(&result)
                .map_err(|e| format!("Failed to decode entry hash: {}", e))?;
            let id = hex::encode(hash.get_raw_39());
            // The 0.7 line too, under the same ids.
            if let Ok(value) = serde_json::to_value(&plain) {
                crate::hc07::also_record_message(&agent_key, key, conversation_hash.clone(), id.clone(), value);
            }
            id
        }
        _ => record_on_07(&agent_key, key, &conversation_hash, &plain).await?,
    };

    crate::vault_escrow::schedule_full_backup_for(&app, &agent_key);
    if let Some(kept) = plain.kept() {
        crate::project_changes::note_kept(&app, &conversation_hash, kept);
    }
    Ok(id)
}

/// Project memory, Rust side - the agent's deliberate-memory MCP tools
/// write through the SAME chain paths as the UI. Mirrors the frontend's
/// merge-on-read rule: the newest revision across every provisioned
/// agent's chain wins; notes append to the writer's own conversation.
pub const WORKSPACE_MEMORY_SOURCE: &str = "workspace-memory";
pub const WORKSPACE_MEMORY_MAX_LINES: usize = 60;

// ── Project-memory read path: cache + index ─────────────────────────────────
// Reading a folder's memory used to walk EVERY AI's conversations and then
// every entry of every memory conversation - minutes on a busy machine, and
// the agent's read tool blocked on it. Two fixes, both invalidated by the only
// writers there are (the Rust append below and the frontend's recordMessage /
// startConversation, which both pass through this file):
//  - an in-process cache of the latest content per folder;
//  - a persisted index folder -> [(agent_key, conversation_hash)] so a cold
//    read touches only the memory conversations, never the whole catalogue.
static PROJECT_MEMORY_CACHE: std::sync::LazyLock<tokio::sync::Mutex<std::collections::HashMap<String, String>>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(std::collections::HashMap::new()));

fn project_memory_index_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    use tauri::Manager;
    crate::profile::root(&app).ok().map(|d| d.join("project-memory-index.json"))
}

fn project_memory_index_load(app: &tauri::AppHandle) -> std::collections::HashMap<String, Vec<(String, String)>> {
    project_memory_index_path(app)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn project_memory_index_save(app: &tauri::AppHandle, idx: &std::collections::HashMap<String, Vec<(String, String)>>) {
    if let Some(p) = project_memory_index_path(app) {
        if let Ok(b) = serde_json::to_vec(idx) {
            let _ = std::fs::write(p, b);
        }
    }
}

/// A memory conversation now exists for `folder` on `agent_key` - remember
/// where, so later reads go straight to it.
pub(crate) fn project_memory_index_add(app: &tauri::AppHandle, folder: &str, agent_key: &str, hash: &str) {
    let mut idx = project_memory_index_load(app);
    let list = idx.entry(folder.to_string()).or_default();
    if !list.iter().any(|(a, h)| a == agent_key && h == hash) {
        list.push((agent_key.to_string(), hash.to_string()));
        project_memory_index_save(app, &idx);
    }
}

/// Folders whose disk copy was served this process - refreshed from the
/// records once in the background, so a change made elsewhere shows up.
static PROJECT_MEMORY_REFRESHED: std::sync::LazyLock<tokio::sync::Mutex<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(std::collections::HashSet::new()));

fn project_memory_disk_path(app: &tauri::AppHandle, folder: &str) -> Option<std::path::PathBuf> {
    use sha2::Digest as _;
    use tauri::Manager;
    let tag = hex::encode(&sha2::Sha256::digest(folder.as_bytes())[..12]);
    crate::profile::root(&app).ok().map(|d| d.join(format!("project-memory-{tag}.enc")))
}

fn project_memory_data_key(app: &tauri::AppHandle) -> Result<[u8; 32], String> {
    use tauri::Manager;
    let dir = crate::profile::root(&app).map_err(|e| format!("No app data dir: {e}"))?;
    crate::transcript_crypto::load_recovery_material(&dir)?
        .ok_or_else(|| "No recovery material yet".to_string())?
        .data_key()
}

#[derive(serde::Serialize, serde::Deserialize)]
struct EncryptedTextFile {
    version: u8,
    nonce: String,
    cipher: String,
}

/// Encrypted copy of a folder's memory, so a cold start answers at once.
fn project_memory_disk_write(app: &tauri::AppHandle, folder: &str, content: &str) {
    let Some(path) = project_memory_disk_path(app, folder) else { return };
    let Ok(key) = project_memory_data_key(app) else { return };
    let Ok((nonce, cipher)) = crate::transcript_crypto::encrypt(&key, content.as_bytes()) else { return };
    let file = EncryptedTextFile { version: 1, nonce: hex::encode(nonce), cipher: hex::encode(cipher) };
    if let Ok(text) = serde_json::to_string(&file) {
        let _ = std::fs::write(&path, text);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

fn project_memory_disk_read(app: &tauri::AppHandle, folder: &str) -> Option<String> {
    let path = project_memory_disk_path(app, folder)?;
    let raw = std::fs::read_to_string(path).ok()?;
    let file: EncryptedTextFile = serde_json::from_str(&raw).ok()?;
    let key = project_memory_data_key(app).ok()?;
    let nonce = hex::decode(&file.nonce).ok()?;
    let cipher = hex::decode(&file.cipher).ok()?;
    let plain = crate::transcript_crypto::decrypt(&key, &nonce, &cipher).ok()?;
    String::from_utf8(plain).ok()
}

/// A write to a folder's memory: the cache and the disk copy take the new
/// content at once (write-through). None drops the folder's copies.
pub(crate) async fn project_memory_cache_set(app: &tauri::AppHandle, folder: &str, content: Option<&str>) {
    match content {
        Some(c) => {
            PROJECT_MEMORY_CACHE.lock().await.insert(folder.to_string(), c.to_string());
            project_memory_disk_write(app, folder, c);
        }
        None => {
            PROJECT_MEMORY_CACHE.lock().await.remove(folder);
            if let Some(p) = project_memory_disk_path(app, folder) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// The folder a memory conversation belongs to, from the index (reverse
/// lookup by conversation hash).
fn project_memory_folder_for(app: &tauri::AppHandle, hash: &str) -> Option<String> {
    project_memory_index_load(app)
        .into_iter()
        .find(|(_, list)| list.iter().any(|(_, h)| h == hash))
        .map(|(folder, _)| folder)
}

/// The current memory for a folder: newest revision across all agents -
/// the cache, else the encrypted disk copy (records checked once in the
/// background), else the records themselves.
pub async fn project_memory_read(
    app: &tauri::AppHandle,
    folder: &str,
) -> Result<String, String> {
    if let Some(hit) = PROJECT_MEMORY_CACHE.lock().await.get(folder) {
        return Ok(hit.clone());
    }
    if let Some(disk) = project_memory_disk_read(app, folder) {
        PROJECT_MEMORY_CACHE.lock().await.insert(folder.to_string(), disk.clone());
        if PROJECT_MEMORY_REFRESHED.lock().await.insert(folder.to_string()) {
            let (app2, folder2) = (app.clone(), folder.to_string());
            tauri::async_runtime::spawn(async move {
                match project_memory_read_records(&app2, &folder2).await {
                    Ok(_) => log::info!("[project-memory] background refresh for {} done", crate::report_scrub::nth("project", &folder2)),
                    Err(e) => log::warn!("[project-memory] background refresh for {} failed: {e}", crate::report_scrub::nth("project", &folder2)),
                }
            });
        }
        log::info!("[project-memory] read {} from the disk copy", crate::report_scrub::nth("project", folder));
        return Ok(disk);
    }
    project_memory_read_records(app, folder).await
}

/// The records themselves (index first, full walk as fallback); the result
/// is written through to the cache and the disk copy.
async fn project_memory_read_records(app: &tauri::AppHandle, folder: &str) -> Result<String, String> {
    let info = project_memory_read_records_info(app, folder).await?;
    project_memory_cache_set(app, folder, Some(&info.content)).await;
    Ok(info.content)
}

/// Newest revision across the conversations, and how many there are.
fn newest_revision(info: &mut ProjectMemoryInfo, entries: Vec<TranscriptEntryInfo>) {
    info.revisions += entries.len() as u32;
    for e in entries {
        if e.timestamp > info.updated_at {
            info.updated_at = e.timestamp;
            info.content = e.content;
        }
    }
}

/// Every folder this device knows a project memory for.
pub(crate) fn project_memory_folders(app: &tauri::AppHandle) -> Vec<String> {
    let mut folders: Vec<String> = project_memory_index_load(app).into_iter().filter(|(folder, convs)| folder != INDEX_WALKED && !convs.is_empty()).map(|(folder, _)| folder).collect();
    folders.sort();
    folders
}

pub(crate) async fn project_memory_read_records_info(
    app: &tauri::AppHandle,
    folder: &str,
) -> Result<ProjectMemoryInfo, String> {
    use tauri::Manager;
    let started = std::time::Instant::now();
    let hc_state = app.state::<Arc<HolochainState>>();
    let manager = hc_state.get()?;
    let mut info = ProjectMemoryInfo { folder_path: folder.to_string(), ..Default::default() };
    // Fast path: the index names the memory conversations - read just
    // those, all at once (one at a time took 412 s for 21 under load, 10-16).
    // A folder the index knows with NO conversation is a folder that was
    // walked and found empty (or one the Memory page's scan saw nothing
    // for): answer empty at once. The walk below ran on every first open
    // of a new folder before (186 s for nothing, 10-19). A memory written
    // here is added to the index as it is created; one written on another
    // device reaches the index through the Memory page's scan.
    let mut idx = project_memory_index_load(app);
    let walked = idx.contains_key(INDEX_WALKED);
    let indexed = idx.remove(folder).or_else(|| if walked { Some(vec![]) } else { None });
    if let Some(indexed) = indexed {
        let reads = futures::future::join_all(
            indexed.iter().map(|(agent, hash)| get_conversation_transcript(agent.clone(), hash.clone(), app.state())),
        )
        .await;
        if reads.iter().all(|r| r.is_ok()) {
            for entries in reads.into_iter().flatten() {
                newest_revision(&mut info, entries);
            }
            log::info!(
                "[project-memory] read {} via index ({} conv, {} ms)",
                crate::report_scrub::nth("project", folder), indexed.len(), started.elapsed().as_millis()
            );
            return Ok(info);
        }
        // An indexed conversation could not be read (rare: cell not up yet) -
        // fall through to the full walk, which rebuilds the index.
    }
    let agent_keys: Vec<String> = manager.ai_agents().await;
    let mut found: Vec<(String, String)> = Vec::new();
    // Every other folder's memory conversations the walk passes go into the
    // index too: one walk, every folder known.
    let mut seen: Vec<(String, String, String)> = Vec::new();
    for key in agent_keys {
        let Ok(conversations) = get_conversations(app.clone(), key.clone(), app.state(), Some(600), Some("project-memory walk".into())).await else {
            continue;
        };
        for c in conversations {
            if c.source.as_deref() != Some(WORKSPACE_MEMORY_SOURCE) {
                continue;
            }
            if c.title.as_deref() != Some(folder) {
                if let Some(t) = c.title.clone() {
                    seen.push((t, c.agent_key.clone(), c.hash.clone()));
                }
                continue;
            }
            found.push((c.agent_key.clone(), c.hash.clone()));
            if let Ok(entries) = get_conversation_transcript(c.agent_key.clone(), c.hash.clone(), app.state()).await {
                newest_revision(&mut info, entries);
            }
        }
    }
    log::info!(
        "[project-memory] read {} via full walk ({} conv found, {} ms)",
        crate::report_scrub::nth("project", folder), found.len(), started.elapsed().as_millis()
    );
    let mut idx = project_memory_index_load(app);
    idx.insert(folder.to_string(), found);
    index_merge_into(&mut idx, seen);
    idx.entry(INDEX_WALKED.to_string()).or_default();
    project_memory_index_save(app, &idx);
    Ok(info)
}

/// Marker in the index: the whole catalogue has been read once (a walk, or
/// the Memory page's scan), so a folder the index does not name has no
/// memory conversation anywhere we know of. Folders are absolute paths and
/// never start with '#'.
const INDEX_WALKED: &str = "#walked";

fn index_merge_into(
    idx: &mut std::collections::HashMap<String, Vec<(String, String)>>,
    entries: Vec<(String, String, String)>,
) {
    for (folder, agent, hash) in entries {
        let list = idx.entry(folder).or_default();
        if !list.iter().any(|(a, h)| *a == agent && *h == hash) {
            list.push((agent, hash));
        }
    }
}

#[derive(serde::Deserialize)]
pub struct ProjectMemoryIndexEntry {
    pub folder: String,
    #[serde(rename = "agentKey")]
    pub agent_key: String,
    pub hash: String,
}

/// The Memory page's scan saw these memory conversations (every AI, every
/// folder, other devices' included): the index takes them, and folders in
/// the scan with none are marked empty, so a project open never walks.
#[tauri::command]
pub async fn project_memory_index_merge(app: tauri::AppHandle, entries: Vec<ProjectMemoryIndexEntry>) -> Result<(), String> {
    let mut idx = project_memory_index_load(&app);
    let before: usize = idx.values().map(Vec::len).sum();
    index_merge_into(&mut idx, entries.into_iter().map(|e| (e.folder, e.agent_key, e.hash)).collect());
    idx.entry(INDEX_WALKED.to_string()).or_default();
    let after: usize = idx.values().map(Vec::len).sum();
    if after != before {
        log::info!("[project-memory] index took {} conversation(s) from the Memory page's scan", after - before);
    }
    project_memory_index_save(&app, &idx);
    Ok(())
}

#[cfg(test)]
mod index_tests {
    use super::index_merge_into;
    #[test]
    fn merging_keeps_each_conversation_once_and_an_empty_folder_stays_known() {
        let mut idx = std::collections::HashMap::new();
        idx.insert("/empty".to_string(), vec![]);
        idx.insert("/a".to_string(), vec![("k1".to_string(), "h1".to_string())]);
        index_merge_into(&mut idx, vec![
            ("/a".into(), "k1".into(), "h1".into()),
            ("/a".into(), "k2".into(), "h2".into()),
            ("/b".into(), "k1".into(), "h3".into()),
        ]);
        assert_eq!(idx["/a"].len(), 2);
        assert_eq!(idx["/b"], vec![("k1".to_string(), "h3".to_string())]);
        assert!(idx.contains_key("/empty") && idx["/empty"].is_empty());
    }
    #[test]
    fn after_one_walk_an_unknown_folder_is_empty_not_a_walk() {
        let mut idx: std::collections::HashMap<String, Vec<(String, String)>> = std::collections::HashMap::new();
        assert!(idx.remove("/new").or_else(|| if idx.contains_key(super::INDEX_WALKED) { Some(vec![]) } else { None }).is_none());
        idx.entry(super::INDEX_WALKED.to_string()).or_default();
        let walked = idx.contains_key(super::INDEX_WALKED);
        assert_eq!(idx.remove("/new").or_else(|| if walked { Some(vec![]) } else { None }), Some(vec![]));
    }
}

/// Append a note row to the folder's memory as a new revision on the
/// writer's chain (trimmed oldest-first under the cap - the next automatic
/// distillation curates it into shape).
pub async fn project_memory_append_note(
    app: &tauri::AppHandle,
    writer_key: &str,
    writer_label: &str,
    saved_by: &str,
    folder: &str,
    note: &str,
) -> Result<(), String> {
    let capped: String = note
        .lines()
        .take(12)
        .collect::<Vec<_>>()
        .join(" / ")
        .chars()
        .take(1000)
        .collect();
    let capped = capped.trim();
    if capped.is_empty() {
        return Err("empty note".to_string());
    }
    let current = project_memory_read(app, folder).await?;
    let row = format!("- [saved by {}] {}", saved_by, capped);
    let lines: Vec<String> = current
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect();
    let mut lines = with_note(lines, row, capped);
    if lines.len() > WORKSPACE_MEMORY_MAX_LINES {
        let cut = lines.len() - WORKSPACE_MEMORY_MAX_LINES;
        lines.drain(0..cut);
    }
    project_memory_write(app, writer_key, writer_label, folder, &lines.join("\n")).await
}

/// The note goes in; a line it revises (the same thing said again, or
/// corrected - "the build command is `make build` (corrected from `make
/// all`)") goes out, so the memory never holds both. 10-19: a correction
/// stood beside the note it corrected and the agent read both.
fn with_note(mut lines: Vec<String>, row: String, note: &str) -> Vec<String> {
    let body = |l: &str| -> String {
        let l = l.trim_start_matches(['-', ' ']);
        match l.strip_prefix("[saved by ").and_then(|r| r.split_once("] ")) {
            Some((_, rest)) => rest.to_string(),
            None => l.to_string(),
        }
    };
    if let Some(i) = lines.iter().position(|l| crate::memory_rows::says_the_same(&body(l), note)) {
        lines.remove(i);
    }
    lines.push(row);
    lines
}

#[cfg(test)]
mod note_tests {
    use super::with_note;
    #[test]
    fn a_correction_takes_the_place_of_the_note_it_corrects() {
        let lines = vec![
            "- [saved by Teresa] To list every file, run `find . -type f`.".to_string(),
            "- [saved by Teresa] The project's build command is `make all`.".to_string(),
        ];
        let note = "The project's build command is `make build` (corrected from `make all`).";
        let out = with_note(lines, format!("- [saved by Teresa] {note}"), note);
        assert_eq!(out.len(), 2);
        assert!(out[0].contains("find ."));
        assert!(out[1].contains("make build"));
        assert!(!out.iter().any(|l| l.ends_with("`make all`.")));
    }
    #[test]
    fn an_unrelated_note_is_added_beside_the_others() {
        let lines = vec!["- [saved by Teresa] The project's build command is `make build`.".to_string()];
        let note = "Tests live in the tests folder and run with `make test`.";
        assert_eq!(with_note(lines, format!("- [saved by Rook] {note}"), note).len(), 2);
    }
}

/// One project-memory write at a time: two writers reading the same last
/// revision would otherwise each append beside the other.
static PROJECT_MEMORY_WRITE: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

/// Write `content` as the folder's newest memory revision, on the writer's
/// memory conversation for the folder. The project-memory index names that
/// conversation, so no conversation list is read (on an AI with a thousand
/// conversations that read took minutes under load, and a failed or slow
/// one used to start a NEW memory conversation - one folder had 18 on one
/// AI, 10-16). The list is read only for a folder the index does not know
/// yet, and a read that fails is an error, never "none here".
pub async fn project_memory_write(
    app: &tauri::AppHandle,
    writer_key: &str,
    writer_label: &str,
    folder: &str,
    content: &str,
) -> Result<(), String> {
    use tauri::Manager;
    let _one = PROJECT_MEMORY_WRITE.lock().await;
    let hc_state = app.state::<Arc<HolochainState>>();
    let manager = hc_state.get()?;
    let lineage = manager.agent_lineage(writer_key).await;
    let indexed = project_memory_index_load(app).remove(folder).unwrap_or_default();
    // The newest conversation this AI has for the folder (the index appends).
    let mine = indexed
        .iter()
        .rev()
        .find(|(agent, _)| agent == writer_key || lineage.iter().any(|l| l == agent))
        .cloned();
    let (conv_key, hash, seq) = match mine {
        Some((agent, hash)) => {
            let entries = get_conversation_transcript(agent.clone(), hash.clone(), app.state()).await?;
            let seq = entries.iter().map(|e| e.sequence).max().map(|s| s + 1).unwrap_or(0);
            (agent, hash, seq)
        }
        None => {
            let conversations = get_conversations(
                app.clone(),
                writer_key.to_string(),
                app.state(),
                Some(600),
                Some("project-memory save".into()),
            )
            .await?;
            let existing = conversations.into_iter().find(|c| {
                c.source.as_deref() == Some(WORKSPACE_MEMORY_SOURCE) && c.title.as_deref() == Some(folder)
            });
            match existing {
                Some(c) => {
                    let entries = get_conversation_transcript(c.agent_key.clone(), c.hash.clone(), app.state()).await?;
                    let seq = entries.iter().map(|e| e.sequence).max().map(|s| s + 1).unwrap_or(0);
                    project_memory_index_add(app, folder, &c.agent_key, &c.hash);
                    (c.agent_key, c.hash, seq)
                }
                None => {
                    // start_conversation files it in the index.
                    let hash = start_conversation(
                        app.clone(),
                        writer_key.to_string(),
                        writer_label.to_string(),
                        "workspace-memory".to_string(),
                        Some(folder.to_string()),
                        Some(WORKSPACE_MEMORY_SOURCE.to_string()),
                        None,
                        app.state(),
                    )
                    .await?;
                    (writer_key.to_string(), hash, 0)
                }
            }
        }
    };
    record_transcript_entry(
        app.clone(),
        conv_key,
        hash,
        "assistant".to_string(),
        content.to_string(),
        seq,
        "workspace-memory".to_string(),
        None,
        None,
        None,
        None,
        None,
        app.state(),
    )
    .await?;
    // record_transcript_entry wrote through (folder from the index); belt
    // and braces with the folder we know for certain.
    project_memory_cache_set(app, folder, Some(content)).await;
    Ok(())
}

/// A folder's memory with what the Projects dialog shows beside it.
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMemoryInfo {
    pub folder_path: String,
    pub content: String,
    /// Microseconds of the newest revision; 0 when served from the copy.
    pub updated_at: i64,
    /// Revisions in the records; 0 when served from the copy.
    pub revisions: u32,
}

/// The folder's current memory. `fresh` reads the records (the dialog's
/// count and date); otherwise the in-memory or disk copy answers at once,
/// as it does for the agent's own read tool.
#[tauri::command]
pub async fn project_memory_get(app: tauri::AppHandle, folder: String, fresh: Option<bool>) -> Result<ProjectMemoryInfo, String> {
    if fresh.unwrap_or(false) {
        let info = project_memory_read_records_info(&app, &folder).await?;
        project_memory_cache_set(&app, &folder, Some(&info.content)).await;
        return Ok(info);
    }
    let content = project_memory_read(&app, &folder).await?;
    Ok(ProjectMemoryInfo { folder_path: folder, content, ..Default::default() })
}

/// Save the whole memory for a folder (the session-end revision, an edit
/// in the dialog).
#[tauri::command]
pub async fn project_memory_save(
    app: tauri::AppHandle,
    writer_key: String,
    writer_label: String,
    folder: String,
    content: String,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    let r = project_memory_write(&app, &writer_key, &writer_label, &folder, &content).await;
    log::info!("[project-memory] saved {} in {} ms{}", crate::report_scrub::nth("project", &folder), started.elapsed().as_millis(), r.as_ref().err().map(|e| format!(" - failed: {e}")).unwrap_or_default());
    r
}

/// The person's own note (the Remember button on a reply).
#[tauri::command]
pub async fn project_memory_note(
    app: tauri::AppHandle,
    writer_key: String,
    writer_label: String,
    folder: String,
    note: String,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    let r = project_memory_append_note(&app, &writer_key, &writer_label, "you", &folder, &note).await;
    log::info!("[project-memory] note saved for {} in {} ms{}", crate::report_scrub::nth("project", &folder), started.elapsed().as_millis(), r.as_ref().err().map(|e| format!(" - failed: {e}")).unwrap_or_default());
    r
}

/// Tidy v2 (cell-lineage recovery Phase B, reworked): disable exactly the
/// cells a fresh census verifies as empty. Manual, reversible, beta-gated
/// in the UI; writes cell-tidy-log.json beside the census report.
#[tauri::command]
pub async fn cell_tidy(
    app: tauri::AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<serde_json::Value, String> {
    use tauri::Manager;
    let manager = hc_state.get()?;
    let live = live_ais(&app);
    let result = manager.tidy_cells(&live).await?;
    if let Ok(dir) = crate::profile::root(&app) {
        let _ = std::fs::write(
            dir.join("cell-tidy-log.json"),
            serde_json::to_string_pretty(&result).unwrap_or_default(),
        );
    }
    Ok(result)
}

/// Live AIs = the store's custom AIs that carry an agent key.
fn live_ais(app: &tauri::AppHandle) -> Vec<(String, String)> {
    use tauri_plugin_store::StoreExt;
    let mut live: Vec<(String, String)> = Vec::new();
    if let Ok(store) = app.store(crate::profile::store_path(&app, "ai-data.json")) {
        if let Some(serde_json::Value::Array(arr)) = store.get("custom-ais") {
            for ai in arr {
                let key = ai.get("agentPubKey").and_then(|v| v.as_str()).unwrap_or("");
                let name = ai.get("name").and_then(|v| v.as_str()).unwrap_or("?");
                if !key.is_empty() {
                    live.push((key.to_string(), name.to_string()));
                }
            }
        }
    }
    live
}

/// Phase A of cell-lineage recovery: build the read-only cell census
/// (CELL_LINEAGE_RECOVERY.md) and save it next to the app data so it can
/// be reviewed. Changes no cell state.
#[tauri::command]
pub async fn cell_lineage_report(
    app: tauri::AppHandle,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<serde_json::Value, String> {
    use tauri::Manager;
    let manager = hc_state.get()?;
    let live = live_ais(&app);
    let report = manager.cell_lineage_report(&live).await?;

    let dir = crate::profile::root(&app)
        .map_err(|e| format!("No app data dir: {}", e))?;
    let path = dir.join("cell-lineage-report.json");
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("Failed to write report: {}", e))?;
    log::info!(
        "[cells] lineage report written to {} - {}",
        path.display(),
        report["summary"].to_string()
    );

    Ok(serde_json::json!({
        "summary": report["summary"],
        "path": path.to_string_lossy(),
    }))
}

/// Is the conductor up? The transcript surface reads empty during startup,
/// which is indistinguishable from "no conversations" - callers that would
/// show an empty state poll this first and keep their spinner up instead.
#[tauri::command]
pub fn holochain_ready(hc_state: State<'_, Arc<HolochainState>>) -> bool {
    hc_state.manager.get().is_some()
}

/// Get all conversations for an AI agent.
/// `agent_key` is the hex-encoded agent pub key.
#[tauri::command]
pub async fn get_conversations(
    app: tauri::AppHandle,
    agent_key: String,
    hc_state: State<'_, Arc<HolochainState>>,
    // A caller that already showed the cached list asks for a live read
    // only when the cache is older than this: the cache is write-through,
    // so a fresh one IS the list, and a thousand-conversation cell no
    // longer pays a sixty-second read per page open (a delete
    // session, 09-04: three zome timeouts).
    max_age_secs: Option<u64>,
    // Who asked, for the log line a live read writes (10-16: something
    // asked for two AIs' lists every few seconds and no line said what).
    caller: Option<String>,
) -> Result<Vec<ConversationInfo>, String> {
    // The move's pass gives way to this call (move_07::give_way).
    let _person = crate::move_07::person_call();
    let manager = hc_state.get()?;
    if let Some(secs) = max_age_secs {
        if crate::conversation_cache::fresh_within(&app, &agent_key, secs) {
            let cached = crate::conversation_cache::read_cache(&app, &agent_key).unwrap_or_default();
            if !cached.is_empty() {
                log::debug!("get_conversations: cache fresh within {secs} s - served without a live read");
                return Ok(cached);
            }
        }
    }
    let caller = caller.unwrap_or_else(|| "unnamed".to_string());
    // One live read per AI at a time; a read that just finished answers
    // the callers behind it (conversation_cache::LIVE_REUSE).
    let gate = crate::conversation_cache::live_gate(&agent_key);
    let _turn = gate.lock().await;
    if let Some(list) = crate::conversation_cache::recent_live(&agent_key) {
        log::debug!("[records] conversation list {} reused for {}", &agent_key[..agent_key.len().min(12)], caller);
        return Ok(list);
    }
    let started = std::time::Instant::now();

    // Merge conversations across the AI's whole agent lineage — earlier
    // generations hold conversations recorded before the AI was re-keyed
    // (see HolochainManager::agent_lineage). Without this, old transcripts
    // are invisible even though they're intact on disk.
    let lineage = manager.agent_lineage(&agent_key).await;
    if lineage.is_empty() {
        return Ok(vec![]);
    }

    // Every anchor an AI's conversations may hang at: its founding key (the
    // address every device of the person writes to since coordinator 9),
    // then each generation of this device's agent - all read through this
    // device's live agent, so a generation that is gone (tidied) or a
    // device that is off still lists. Reading links at a key needs no
    // private half of it.
    let founding = founding_key_for(&app, &agent_key);
    let mut anchors: Vec<String> = Vec::new();
    if founding != agent_key && !lineage.contains(&founding) {
        anchors.push(founding);
    }
    anchors.extend(lineage.iter().cloned());
    // A twin folded into this AI: its conversations are this AI's too. They
    // hang at the twin's founding key and at its own agents on this device.
    let twins = folded_twins_for(&app, &agent_key);
    for (twin_founding, twin_agent) in &twins {
        if !anchors.contains(twin_founding) {
            anchors.push(twin_founding.clone());
        }
        if let Some(agent) = twin_agent {
            for generation in manager.agent_lineage(agent).await {
                if !anchors.contains(&generation) {
                    anchors.push(generation);
                }
            }
        }
    }
    let reader = if manager.is_provisioned(&agent_key).await { agent_key.clone() } else { lineage[0].clone() };
    let data_key = manager.data_key()?;
    // Deleted on either line, or here: hidden from both lines' lists.
    let deleted = crate::move_07::deleted_here(&app, &manager, &reader, &founding_key_for(&app, &agent_key)).await;
    let mut conversations = Vec::new();
    let mut seen_hashes: std::collections::HashSet<String> = std::collections::HashSet::new();
    // Anchors whose read did not answer (a 60 s zome timeout right after
    // launch, a websocket drop): their conversations are still on disk and
    // still in the cache. They must not vanish from a list that is about
    // to be written back as the last-known-good one.
    let mut unanswered: Vec<String> = Vec::new();
    // Listed conversations with no record on this device, by line (None: the
    // line was not read): another device's, still to arrive.
    let mut not_here_06: Option<u32> = None;
    let mut not_here_07: Option<u32> = None;
    for key in &anchors {
        let read = match crate::transcript_pages::all_conversations_at(
            &manager,
            &reader,
            Some(key.as_str()),
            std::time::Duration::from_secs(60),
        )
        .await
        {
            Ok(r) => r,
            Err(e) => {
                // A line that is not running this session cannot know the
                // agent: that is its absence, said once elsewhere, not a
                // failed read per AI.
                if e.contains("Agent not found") && !crate::conductor::supervisor().has(flowsta_hc_lines::Line::V06) {
                    log::debug!("conversation list: lineage agent {} is on a line that is not running", &key[..key.len().min(12)]);
                } else {
                    log::warn!("conversation list read failed for lineage agent {}: {}", &key[..key.len().min(12)], e);
                }
                if !e.contains("Agent not found") || crate::conductor::old_line_coming() {
                    unanswered.push(key.clone());
                }
                continue;
            }
        };
        if !read.complete {
            // Some pages answered: keep them, and let the cache stand in
            // for the rest of this agent's list.
            log::warn!(
                "conversation list for lineage agent {} stopped after {} of {}: {}",
                &key[..key.len().min(12)],
                read.records.len(),
                read.total,
                read.stopped_by.as_deref().unwrap_or("unknown")
            );
            unanswered.push(key.clone());
        }
        not_here_06 = Some(not_here_06.unwrap_or(0) + read.missing);
        let records = read.records;

        for record in &records {
            if let Some(entry) = record.entry().as_option() {
                if let Some(app_bytes) = entry.as_app_entry() {
                    let Ok(ee) = rmp_serde::from_slice::<EncryptedEntryRaw>(app_bytes.as_ref().bytes()) else { continue };
                    let Ok(plain_bytes) = crate::transcript_crypto::decrypt(&data_key, &ee.nonce, &ee.cipher) else {
                        log::warn!("Failed to decrypt a conversation entry (wrong key?)");
                        continue;
                    };
                    let Ok(conv) = serde_json::from_slice::<serde_json::Value>(&plain_bytes) else { continue };
                    let hash_encoded = hex::encode(record.action_address().get_raw_39());
                    if deleted.hides(&data_key, &hash_encoded) || !seen_hashes.insert(hash_encoded.clone()) {
                        continue;
                    }
                    conversations.push(ConversationInfo {
                        hash: hash_encoded,
                        ai_personality_id: conv["ai_personality_id"].as_str().unwrap_or("").to_string(),
                        ai_personality_name: conv["ai_personality_name"].as_str().unwrap_or("").to_string(),
                        model_used: conv["model_used"].as_str().unwrap_or("").to_string(),
                        started_at: conv["started_at"].as_i64().unwrap_or(0),
                        last_active_at: None,
                        title: conv["title"].as_str().map(|s| s.to_string()),
                        source: conv["source"].as_str().map(|s| s.to_string()),
                        project: conv["project"].as_str().map(|s| s.to_string()),
                        project_name: conv["project_name"].as_str().map(|s| s.to_string()),
                        // The live agent that reads and appends to it on this device.
                        agent_key: reader.clone(),
                    });
                }
            }
        }
    }

    // The AI's conversations on the 0.7 line, by id: a moved copy is the v1
    // conversation it was carried from (its id is that hash), so only what
    // exists on 0.7 alone is added. The 0.7 line hides its tombstoned ones.
    if crate::conductor::ports(flowsta_hc_lines::Line::V07).is_some() {
        let mut founding_hexes = vec![founding_key_for(&app, &agent_key)];
        for (twin_founding, _) in &twins {
            if !founding_hexes.contains(twin_founding) {
                founding_hexes.push(twin_founding.clone());
            }
        }
        for founding_hex in founding_hexes {
            let Some(founding_key) = hex::decode(&founding_hex).ok().filter(|b| b.len() == 39).map(holochain_types::prelude::AgentPubKey::from_raw_39) else { continue };
            // A cold or stuck 0.7 conductor must not hold the list: its
            // websocket waits up to ten minutes for the long backup reads.
            let read = tokio::time::timeout(std::time::Duration::from_secs(60), crate::hc07::app_cells().conversations_all_counted(&reader, &founding_key))
                .await
                .unwrap_or_else(|_| Err("no answer within 60 s".to_string()));
            match read {
                Ok((items, missing)) => {
                    not_here_07 = Some(not_here_07.unwrap_or(0) + missing);
                    for (view, _anchor) in items {
                        let Ok(ee) = view.entry_as::<EncryptedEntryRaw>() else { continue };
                        let Ok(plain_bytes) = crate::transcript_crypto::decrypt(&data_key, &ee.nonce, &ee.cipher) else { continue };
                        let Ok(conv) = serde_json::from_slice::<serde_json::Value>(&plain_bytes) else { continue };
                        let Some(id) = conv["id"].as_str().map(String::from) else { continue };
                        if deleted.hides(&data_key, &id) || !seen_hashes.insert(id.clone()) {
                            continue;
                        }
                        conversations.push(ConversationInfo {
                            hash: id,
                            ai_personality_id: conv["ai_personality_id"].as_str().unwrap_or("").to_string(),
                            ai_personality_name: conv["ai_personality_name"].as_str().unwrap_or("").to_string(),
                            model_used: conv["model_used"].as_str().unwrap_or("").to_string(),
                            started_at: conv["started_at"].as_i64().unwrap_or(0),
                            last_active_at: None,
                            title: conv["title"].as_str().map(|s| s.to_string()),
                            source: conv["source"].as_str().map(|s| s.to_string()),
                        project: conv["project"].as_str().map(|s| s.to_string()),
                        project_name: conv["project_name"].as_str().map(|s| s.to_string()),
                            agent_key: reader.clone(),
                        });
                    }
                }
                Err(e) => log::info!("[records] conversations of {}..: the 0.7 line did not answer ({e}); listing the 0.6 line alone", &agent_key[..8.min(agent_key.len())]),
            }
        }
    }

    // Last activity lives only in the local cache (the records entry knows
    // when a conversation started, not when it was last continued) - carry
    // it over so a live refresh never resets the order.
    // Conversations another of the person's devices backed up for this AI
    // whose records have not reached this device yet: listed from the
    // sibling's manifest index, opened read-only from the Vault's copy
    // (`source: copy:<device>`), dropped the moment the live list has them.
    for c in crate::config_sync::sibling_conversations(&app) {
        // The authoring device's cell agent names the AI (its founding key
        // here); a manifest from before the field cannot be placed.
        let Some(agent) = c.agent.as_deref() else { continue };
        if !anchors.iter().any(|a| a == agent) {
            continue;
        }
        let Some(prefix) = c.label.strip_prefix("conv-") else { continue };
        if seen_hashes.iter().any(|h| h.starts_with(prefix)) {
            continue;
        }
        if conversations.iter().any(|x| x.hash == c.label) {
            continue;
        }
        conversations.push(ConversationInfo {
            hash: c.label.clone(),
            ai_personality_id: agent_key.clone(),
            ai_personality_name: String::new(),
            model_used: String::new(),
            started_at: c.started_at,
            last_active_at: None,
            title: c.title.clone(),
            source: Some(format!("copy:{}", c.device)),
            project: None,
            project_name: None,
            agent_key: reader.clone(),
        });
    }

    let cached = crate::conversation_cache::without_deleted(&app, crate::conversation_cache::read_cache(&app, &agent_key).unwrap_or_default());
    if !unanswered.is_empty() {
        // Keep what the cache knows for the agents that did not answer -
        // a partial live read must never overwrite a fuller saved list.
        let have: std::collections::HashSet<String> = conversations.iter().map(|c| c.hash.clone()).collect();
        let mut kept = 0usize;
        for c in cached.iter() {
            if !have.contains(&c.hash) {
                conversations.push(c.clone());
                kept += 1;
            }
        }
        log::info!(
            "[conv-cache] {} agent(s) did not answer; kept {} cached conversation(s) for them",
            unanswered.len(),
            kept
        );
    }
    let known: std::collections::HashMap<String, i64> = cached
        .iter()
        .filter_map(|c| c.last_active_at.map(|t| (c.hash.clone(), t)))
        .collect();
    for c in conversations.iter_mut() {
        c.last_active_at = known.get(&c.hash).copied();
    }
    // Most recently active first, across all generations.
    conversations.sort_by_key(|c| std::cmp::Reverse(c.last_active_at.unwrap_or(c.started_at)));

    // Last-known-good cache: served instantly by get_conversations_cached
    // while live reads are slow or the conductor is still starting.
    if let Err(e) = crate::conversation_cache::write_cache(&app, &agent_key, &conversations) {
        log::warn!("[conv-cache] write failed: {}", e);
    } else if unanswered.is_empty() {
        crate::conversation_cache::clear_stale(&app, &agent_key);
    }
    crate::conversation_cache::remember_live(&agent_key, &conversations);
    // A conversation carried to the 0.7 line has the same id on both, so one
    // missing on a line and held on the other is here: the smaller count is
    // the most that can still be on its way.
    let not_here = match (not_here_06, not_here_07) {
        (Some(a), Some(b)) => a.min(b),
        (a, b) => a.or(b).unwrap_or(0),
    };
    if let Ok(mut held) = NOT_HERE.lock() {
        held.insert(agent_key.clone(), not_here);
    }
    log::info!(
        "[records] conversation list {} live for {}: {} conversation(s), {} still to arrive, in {} ms",
        &agent_key[..agent_key.len().min(12)],
        caller,
        conversations.len(),
        not_here,
        started.elapsed().as_millis()
    );

    Ok(conversations)
}

/// The cached (last-known-good) conversation list for an AI - instant,
/// works even while the conductor starts. Empty when nothing cached yet.
#[tauri::command]
pub fn get_conversations_cached(
    app: tauri::AppHandle,
    agent_key: String,
) -> Vec<ConversationInfo> {
    crate::conversation_cache::without_deleted(&app, crate::conversation_cache::read_cache(&app, &agent_key).unwrap_or_default())
}

/// Get all messages in a conversation.
/// `agent_key` is the hex-encoded agent pub key.
/// Delete a conversation from an AI's chain: tombstones the list link,
/// every message entry, and the conversation-metadata entry (author-only,
/// enforced by the integrity zome). The deletion itself is a signed chain
/// action - the record OF deleting remains; the content leaves all queries.
/// Returns the number of records tombstoned.
#[tauri::command]
pub async fn delete_conversation(
    app: tauri::AppHandle,
    agent_key: String,
    conversation_hash: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<u32, String> {
    // The move's pass gives way to this call (move_07::give_way).
    let _person = crate::move_07::person_call();
    let v1_conv = crate::transcript_ids::v1_hash(&conversation_hash);

    let manager = hc_state.get()?;
    let founding = founding_key_for(&app, &agent_key);
    let on_06 = match &v1_conv {
        Some(_) => manager.is_provisioned(&agent_key).await,
        None => false,
    };
    if !on_06 {
        // No 0.6 cell here, or a conversation on the 0.7 line alone: this
        // device's parts removed there and the tombstone written, awaited.
        if v1_conv.is_some() {
            crate::hc07::write_07_alone(&agent_key).await?;
        } else if crate::conductor::ports(flowsta_hc_lines::Line::V07).is_none() {
            return Err("Holochain conductor is still starting...".to_string());
        }
        let key = manager.data_key()?;
        crate::hc07::write_delete_conversation(&agent_key, &founding, key, &conversation_hash).await.map_err(|e| {
            log::warn!("[transcripts] delete conversation {}… on the 0.7 line failed: {}", &conversation_hash[..12.min(conversation_hash.len())], e);
            e
        })?;
        log::info!("[transcripts] deleted conversation {}… (0.7 line)", &conversation_hash[..12.min(conversation_hash.len())]);
        crate::conversation_cache::record_deleted(&app, &agent_key, &conversation_hash);
        crate::conversation_cache::remove_from_cache(&app, &agent_key, &conversation_hash);
        crate::memory_reading::forget_conversation(&app, &conversation_hash);
        crate::transcript_search::forget_conversation(&app, &conversation_hash);
        crate::vault_escrow::schedule_full_backup(&app);
        return Ok(0);
    }
    let conv_hash = v1_conv.ok_or("no v1 hash")?;
    // Coordinator 9: a tombstone at the founding anchor, honoured by every
    // device; a cell still on an older coordinator takes the old call.
    // Frontend-only errors were invisible in every diagnostic; a failed
    // delete must leave a line here.
    let at = ExternIO::encode(DeleteAtInput {
        conversation_hash: conv_hash.clone(),
        anchor: if founding != agent_key { agent_key_from_hex(&founding) } else { None },
    })
    .map_err(|e| format!("Failed to encode: {}", e))?;
    let result = match manager.call_zome(&agent_key, "transcript", "delete_conversation_at", at).await {
        Ok(r) => r,
        Err(e) if crate::transcript_pages::is_missing_function(&e) => {
            let payload = ExternIO::encode(conv_hash).map_err(|e| format!("Failed to encode: {}", e))?;
            manager.call_zome(&agent_key, "transcript", "delete_conversation", payload).await.map_err(|e| {
                log::warn!("[transcripts] delete conversation {}… failed: {}", &conversation_hash[..12.min(conversation_hash.len())], e);
                e
            })?
        }
        Err(e) => {
            log::warn!("[transcripts] delete conversation {}… failed: {}", &conversation_hash[..12.min(conversation_hash.len())], e);
            return Err(e);
        }
    };
    let deleted: u32 =
        ExternIO::decode(&result).map_err(|e| format!("Failed to decode: {}", e))?;

    log::info!(
        "[transcripts] deleted conversation {}… ({} records tombstoned)",
        &conversation_hash[..12.min(conversation_hash.len())],
        deleted
    );
    crate::conversation_cache::record_deleted(&app, &agent_key, &conversation_hash);
    crate::conversation_cache::remove_from_cache(&app, &agent_key, &conversation_hash);
    crate::memory_reading::forget_conversation(&app, &conversation_hash);
    crate::transcript_search::forget_conversation(&app, &conversation_hash);
    // The 0.7 line too: this device's parts removed, the tombstone written.
    if let Ok(key) = manager.data_key() {
        crate::hc07::also_delete_conversation(&agent_key, &founding, key, conversation_hash.clone());
    }
    // The chain changed shape - refresh the escrow backup like other writes.
    crate::vault_escrow::schedule_full_backup(&app);
    Ok(deleted)
}

/// A decrypted message as the front end sees it.
/// Each note goes to the message it is about; of two of a kind the later
/// one stands.
fn fold_annotations(entries: &mut [TranscriptEntryInfo], annotations: Vec<GroundingAnnotationPlain>) {
    for a in annotations {
        let Some(e) = entries.iter_mut().find(|e| e.hash == a.target_hash) else { continue };
        e.kept.extend(a.kept());
        if a.grounded.is_some() {
            e.grounded = a.grounded;
        }
        if a.review.is_some() {
            e.review = a.review;
        }
    }
}

fn entry_info(hash: String, e: MessagePlain) -> TranscriptEntryInfo {
    let given_line = crate::memory_quotes::line_from_record(e.given.as_ref(), &e.content);
    TranscriptEntryInfo {
        hash,
        role: e.role,
        content: e.content,
        sequence: e.sequence,
        timestamp: e.timestamp,
        model_hash: e.model_hash,
        provider_fingerprint: e.provider_fingerprint,
        model: e.model,
        thinking: e.thinking,
        tokens: e.tokens,
        sources: e.sources,
        system_prompt: e.system_prompt,
        mode: e.mode,
        attachments: e.attachments,
        images: e.images,
        grounded: e.grounded,
        review: None,
        library: e.library,
        runtime: e.runtime,
        routing_reason: e.routing_reason,
        routing_task: e.routing_task,
        stopped: e.stopped,
        ran_out: e.ran_out,
        given_line,
        given: e.given,
        health: e.health,
        agent_log: e.agent_log,
        folder_path: e.folder_path,
        kept: Vec::new(),
    }
}

/// Transcript order across devices: two devices that appended while apart
/// can both have taken the same sequence number - time, then the hash,
/// settles the tie the same way on every device. An answer and a question
/// with one number are from before 0.9.9, when a question could be sent
/// before the answer above it was recorded: the answer goes first
/// (src/utils/messageOrder.ts is the same rule).
fn sort_entries(entries: &mut [TranscriptEntryInfo]) {
    let place = |e: &TranscriptEntryInfo| (e.sequence, e.role == "user", e.timestamp);
    entries.sort_by(|a, b| place(a).cmp(&place(b)).then_with(|| a.hash.cmp(&b.hash)));
}

/// A conversation another device backed up, read from the Vault's copy of
/// that device's object, for a read-only view until its records arrive
/// here (the design notes §3.3). `device` is the authoring
/// device's id, as the drawer item's `copy:<device>` source carries it.
#[tauri::command]
pub async fn get_copy_transcript(
    app: tauri::AppHandle,
    label: String,
    device: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<Vec<TranscriptEntryInfo>, String> {
    // The move's pass gives way to this call (move_07::give_way).
    let _person = crate::move_07::person_call();
    let data_key = hc_state.get()?.data_key()?;
    let port = crate::vault_escrow::escrow_port(&app, true).await.map_err(|s| s.error.unwrap_or(s.state))?;
    let labels: Vec<String> = crate::config_sync::sibling_conversations(&app)
        .into_iter()
        .find(|c| c.label == label && c.device == device)
        .map(|c| c.labels)
        .unwrap_or_else(|| vec![label.clone()]);
    let mut entries = Vec::new();
    for part in &labels {
        let obj = crate::vault_restore::retrieve_label_across(port, part, Some(&device)).await?;
        let records = crate::vault_restore::decode_conv_object(part, &obj)?;
        for r in &records {
            let Some(b64) = r["raw_record"]["entry_b64"].as_str() else { continue };
            use base64::Engine;
            let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b64) else { continue };
            let Ok(ee) = rmp_serde::from_slice::<EncryptedEntryRaw>(&raw) else { continue };
            let Ok(plain) = crate::transcript_crypto::decrypt(&data_key, &ee.nonce, &ee.cipher) else { continue };
            let Ok(e) = serde_json::from_slice::<MessagePlain>(&plain) else { continue };
            let hash = r["actionHash"].as_str().unwrap_or("").to_string();
            entries.push(entry_info(hash, e));
        }
    }
    sort_entries(&mut entries);
    Ok(entries)
}

/// Per AI, how many listed conversations had no record on this device at its
/// last live list read.
static NOT_HERE: std::sync::Mutex<std::collections::BTreeMap<String, u32>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// The person's other device by name, when there is exactly one.
fn the_other_device(app: &tauri::AppHandle) -> Option<String> {
    let root = crate::profile::root(app).ok()?;
    let facts = crate::line_facts::LineFacts::load(&root)?;
    match facts.siblings.as_slice() {
        [one] => one.name.clone().filter(|n| !n.trim().is_empty()),
        _ => None,
    }
}

/// History written on the person's other devices that has not reached this
/// one: the conversations drawer says so while there is any.
#[derive(Serialize, Debug)]
pub struct HistoryArrival {
    /// Listed conversations whose record is not on this device yet.
    pub not_here: u32,
    pub device: Option<String>,
}

#[tauri::command]
pub async fn history_arrival(app: tauri::AppHandle) -> Result<HistoryArrival, String> {
    // A debug build's UI test (e2e/specs/models/memory-catching-up.e2e.ts):
    // the count is given, so the lines that show while history arrives are
    // seen without a second device.
    if cfg!(debug_assertions) {
        if let Some(n) = std::env::var("YOAI_TEST_HISTORY_ARRIVING").ok().and_then(|v| v.parse::<u32>().ok()) {
            return Ok(HistoryArrival { not_here: n, device: Some("Test computer".into()) });
        }
    }
    let not_here = NOT_HERE.lock().map(|h| h.values().sum()).unwrap_or(0);
    Ok(HistoryArrival { not_here, device: the_other_device(&app) })
}

/// Whether the Vault this profile uses is locked right now: its copies of
/// the other devices' conversations cannot be read until it is unlocked.
#[tauri::command]
pub async fn vault_is_locked(app: tauri::AppHandle) -> bool {
    matches!(crate::vault_escrow::escrow_port(&app, true).await, Err(s) if s.state == "vault_locked")
}

/// How much of a conversation is on this device: the messages it lists (on
/// either line), and how many of those have no record here yet. Those are on
/// another of the person's devices and arrive by themselves.
#[derive(Serialize, Debug)]
pub struct ConversationArrival {
    pub listed: u32,
    pub not_here: u32,
    pub device: Option<String>,
    /// Another of the person's devices wrote this conversation. A message's
    /// listing does not arrive ahead of its record, so a conversation whose
    /// messages have not arrived lists none: who wrote it is what tells
    /// "still arriving" from "nothing to read".
    pub elsewhere: bool,
    /// The Vault holds that device's copy of it: its label and the device,
    /// for a read-only view until the records arrive.
    pub copy_label: Option<String>,
    pub copy_device: Option<String>,
}

/// The Vault copy of a conversation another device backed up, by the
/// conversation's id: (label, device).
fn sibling_copy_of(app: &tauri::AppHandle, conversation_hash: &str) -> Option<(String, String)> {
    crate::config_sync::sibling_conversations(app).into_iter().find_map(|c| {
        let prefix = c.label.strip_prefix("conv-")?;
        (!prefix.is_empty() && conversation_hash.starts_with(prefix)).then(|| (c.label.clone(), c.device.clone()))
    })
}

/// Whether the conversation's record on the 0.7 line was written by an agent
/// that is not one of this device's: read from what this conductor holds.
/// None when the line or the record is not here.
async fn written_elsewhere_07(app: &tauri::AppHandle, manager: &crate::holochain::HolochainManager, agent_key: &str, conversation_hash: &str) -> Option<bool> {
    crate::conductor::ports(flowsta_hc_lines::Line::V07)?;
    let data_key = manager.data_key().ok()?;
    let anchor = crate::transcript_ids::conversation_anchor(&data_key, conversation_hash);
    let founding = agent_key_from_hex(&founding_key_for(app, agent_key))?;
    let keys = tokio::time::timeout(std::time::Duration::from_secs(10), crate::hc07::app_cells().call::<_, crate::hc07::ConversationKeys>(agent_key, "get_conversation_keys_local", &founding)).await.ok()?.ok()?;
    let item = keys.conversations.iter().find(|k| k.key.as_slice() == anchor.as_slice() || (k.key.len() == 39 && k.key[3..35] == anchor[..]))?;
    Some(!manager.is_provisioned(&hex::encode(item.author.get_raw_39())).await)
}

/// A conversation's counts from its last read ([`get_conversation_transcript`]),
/// by its id: (listed, not here, when).
static ARRIVED: std::sync::Mutex<std::collections::BTreeMap<String, (u32, u32, std::time::Instant)>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
const ARRIVED_KEPT: std::time::Duration = std::time::Duration::from_secs(120);

/// See `conversation_arrival` (debug builds only).
const TEST_ARRIVING_HASH: &str = "uhCkkArrivalWaitTest";

#[tauri::command]
pub async fn conversation_arrival(
    app: tauri::AppHandle,
    agent_key: String,
    conversation_hash: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<ConversationArrival, String> {
    // A debug build's UI test (e2e/specs/models/arrival-wait.e2e.ts): one
    // made-up conversation reads as written on another device with three
    // messages still to arrive, so the wait is seen without a second device.
    if cfg!(debug_assertions) && conversation_hash == TEST_ARRIVING_HASH {
        return Ok(ConversationArrival { listed: 3, not_here: 3, device: Some("Test computer".into()), elsewhere: true, copy_label: None, copy_device: None });
    }
    // The read that just opened it counted both.
    let counted = ARRIVED.lock().ok().and_then(|h| h.get(&conversation_hash).filter(|(_, _, at)| at.elapsed() < ARRIVED_KEPT).map(|(l, n, _)| (*l, *n)));
    let manager = hc_state.get()?;
    let copy = sibling_copy_of(&app, &conversation_hash);
    let elsewhere = copy.is_some() || written_elsewhere_07(&app, &manager, &agent_key, &conversation_hash).await.unwrap_or(false);
    let (copy_label, copy_device) = copy.map_or((None, None), |(l, d)| (Some(l), Some(d)));
    if let Some((listed, not_here)) = counted {
        return Ok(ConversationArrival { listed, not_here, device: the_other_device(&app), elsewhere, copy_label, copy_device });
    }
    let quick = std::time::Duration::from_secs(30);
    let mut listed = 0u32;
    if manager.is_provisioned(&agent_key).await {
        if let Some(conv_hash) = crate::transcript_ids::v1_hash(&conversation_hash) {
            if let Ok(n) = crate::transcript_pages::entries_listed(&manager, &agent_key, conv_hash, quick).await {
                listed = listed.max(n);
            }
        }
    }
    if crate::conductor::ports(flowsta_hc_lines::Line::V07).is_some() {
        if let Ok(data_key) = manager.data_key() {
            let anchor = holochain_types::prelude::ExternalHash::from_raw_32(crate::transcript_ids::conversation_anchor(&data_key, &conversation_hash).to_vec());
            let page = crate::hc07::EntriesPage { conversation_anchor: anchor, after: None, limit: 1 };
            if let Ok(Ok(p)) = tokio::time::timeout(quick, crate::hc07::app_cells().entries_page(&agent_key, &page)).await {
                listed = listed.max(p.total);
            }
        }
    }
    Ok(ConversationArrival { listed, not_here: listed, device: the_other_device(&app), elsewhere, copy_label, copy_device })
}

/// A conversation with more messages than this is not read whole in one
/// go: a read takes them 500 at a time, and each page costs the conductor
/// a look at every message the conversation lists.
pub(crate) const LONG_CONVERSATION: u32 = 3000;
/// What a whole read answers for a conversation over that size, followed by
/// the number of messages it lists.
pub(crate) const TOO_LONG: &str = "too long to read whole: ";

/// How many messages `error` says a conversation lists, when it is the
/// answer above.
pub(crate) fn too_long(error: &str) -> Option<u32> {
    error.strip_prefix(TOO_LONG).and_then(|n| n.trim().parse().ok())
}

/// Every message of a conversation on the 0.7 line, a page at a time, each
/// page with its own 60 s. (records, listed, listed with no record here).
async fn entries_07_by_page(
    agent_key: &str,
    anchor: &holochain_types::prelude::ExternalHash,
) -> Result<(Vec<(flowsta_hc_lines::RecordView, Vec<u8>)>, u32, u32), String> {
    let mut out = Vec::new();
    let (mut total, mut missing) = (0u32, 0u32);
    let mut after = None;
    loop {
        let input = crate::hc07::EntriesPage { conversation_anchor: anchor.clone(), after, limit: 500 };
        let page = tokio::time::timeout(std::time::Duration::from_secs(60), crate::hc07::app_cells().entries_page(agent_key, &input))
            .await
            .unwrap_or_else(|_| Err("no answer within 60 s".to_string()))?;
        total = page.total;
        if total > LONG_CONVERSATION {
            return Err(format!("{TOO_LONG}{total}"));
        }
        missing += page.missing;
        out.extend(page.items);
        match page.next {
            Some(n) => after = Some(n),
            None => return Ok((out, total, missing)),
        }
    }
}

/// One page of a conversation's messages from the 0.7 line, read and
/// opened: the messages, where the next page starts (None at the end), and
/// how many the conversation lists. The page has 60 s.
pub(crate) struct TranscriptPage {
    pub entries: Vec<TranscriptEntryInfo>,
    /// When the last record of the page was written, in microseconds.
    pub last_written: Option<i64>,
    pub next: Option<i64>,
    pub listed: u32,
    /// Kept with replies later; the reply may be on another page.
    pub kept: Vec<KeptWithReply>,
}

pub(crate) async fn transcript_page_07(
    data_key: &[u8; 32],
    agent_key: &str,
    conversation_hash: &str,
    after: Option<i64>,
    limit: u32,
) -> Result<TranscriptPage, String> {
    let _person = crate::move_07::person_call();
    let anchor = holochain_types::prelude::ExternalHash::from_raw_32(crate::transcript_ids::conversation_anchor(data_key, conversation_hash).to_vec());
    let input = crate::hc07::EntriesPage { conversation_anchor: anchor, after: after.map(holochain_types::prelude::Timestamp::from_micros), limit };
    let page = tokio::time::timeout(std::time::Duration::from_secs(60), crate::hc07::app_cells().entries_page(agent_key, &input))
        .await
        .unwrap_or_else(|_| Err("no answer within 60 s".to_string()))?;
    let mut entries = Vec::with_capacity(page.items.len());
    let mut last_written = None;
    let mut kept = Vec::new();
    for (view, _key) in page.items.iter() {
        last_written = last_written.max(Some(view.timestamp_us));
        let Ok(ee) = view.entry_as::<EncryptedEntryRaw>() else { continue };
        let Ok(plain) = crate::transcript_crypto::decrypt(data_key, &ee.nonce, &ee.cipher) else { continue };
        if let Some(a) = serde_json::from_slice::<GroundingAnnotationPlain>(&plain).ok().filter(|a| a.annotation == "grounding") {
            kept.extend(a.kept());
            continue;
        }
        let Ok(e) = serde_json::from_slice::<MessagePlain>(&plain) else { continue };
        let id = serde_json::from_slice::<serde_json::Value>(&plain)
            .ok()
            .and_then(|v| v["id"].as_str().map(String::from))
            .unwrap_or_else(|| hex::encode(&view.action_hash));
        entries.push(entry_info(id, e));
    }
    Ok(TranscriptPage { entries, last_written, next: page.next.map(|t| t.as_micros()), listed: page.total, kept })
}

#[tauri::command]
pub async fn get_conversation_transcript(
    agent_key: String,
    conversation_hash: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<Vec<TranscriptEntryInfo>, String> {
    // The move's pass gives way to this call (move_07::give_way).
    let _person = crate::move_07::person_call();
    // Every way this read comes back empty is logged: an empty answer opens
    // as a blank conversation with a banner, and the log has to say which
    // of the three causes it was (field 09-10: the drawer click that only
    // switched the AI).
    let t0 = std::time::Instant::now();
    let who = format!(
        "{}../{}..",
        &agent_key[..8.min(agent_key.len())],
        &conversation_hash[..12.min(conversation_hash.len())]
    );
    let manager = hc_state.get()?;
    // Read from each line this AI has a cell on: the 0.6 line's connected
    // agents, and the 0.7 line whenever it runs (an AI without a v2 app
    // there answers nothing, and that is logged below).
    let on_06 = manager.is_provisioned(&agent_key).await;
    let on_07 = crate::conductor::ports(flowsta_hc_lines::Line::V07).is_some();
    if !on_06 && !on_07 {
        log::warn!("[records] transcript {who}: agent key not provisioned on this conductor - empty answer");
        return Ok(vec![]);
    }
    let data_key = manager.data_key()?;
    // Every entry of the conversation, from each line it is on, by id: a
    // record's id is its v1 hash, so the 0.7 copy of a v1 message is the
    // same entry, and only what exists on 0.7 alone is added from there.
    let mut sealed_entries: Vec<(String, EncryptedEntryRaw)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut skipped = 0usize;
    // Per line read: (entries listed, listed with no record on this device).
    let mut counts_06: Option<(u32, u32)> = None;
    let mut counts_07: Option<(u32, u32)> = None;
    // A fresh id (not a v1 hash) has nothing on the 0.6 line.
    if let Some(conv_hash) = crate::transcript_ids::v1_hash(&conversation_hash).filter(|_| on_06) {
        let read = crate::transcript_pages::all_entries(&manager, &agent_key, conv_hash, std::time::Duration::from_secs(60)).await.map_err(|e| {
            log::warn!("[records] transcript {who}: read failed after {} ms: {e}", t0.elapsed().as_millis());
            e
        })?;
        if !read.complete {
            // A conversation opened with its tail missing would read as whole.
            let why = read.stopped_by.unwrap_or_else(|| "unknown".to_string());
            log::warn!("[records] transcript {who}: stopped after {} of {} messages in {} ms: {why}", read.records.len(), read.total, t0.elapsed().as_millis());
            return Err(why);
        }
        counts_06 = Some((read.total, read.missing));
        for record in read.records.iter() {
            let Some(app_bytes) = record.entry().as_option().and_then(|e| e.as_app_entry()) else { continue };
            let Ok(ee) = rmp_serde::from_slice::<EncryptedEntryRaw>(app_bytes.as_ref().bytes()) else { skipped += 1; continue };
            let id = crate::transcript_ids::id_of_v1(record.action_address().get_raw_39());
            seen.insert(id.clone());
            sealed_entries.push((id, ee));
        }
    }
    if on_07 {
        let anchor = holochain_types::prelude::ExternalHash::from_raw_32(crate::transcript_ids::conversation_anchor(&data_key, &conversation_hash).to_vec());
        // Bounded: the 0.7 websocket waits up to ten minutes for backup reads.
        // With a 0.6 cell to fall back on, the whole read has 60 s. Without
        // one, each page has, and a conversation too long to read whole in
        // one go says so after its first page (it opens from the words kept
        // on this computer, see `transcript_search`).
        let read = if on_06 {
            tokio::time::timeout(std::time::Duration::from_secs(60), crate::hc07::app_cells().entries_all_counted(&agent_key, &anchor))
                .await
                .unwrap_or_else(|_| Err("no answer within 60 s".to_string()))
        } else {
            entries_07_by_page(&agent_key, &anchor).await
        };
        match read {
            Ok((items, total, missing)) => {
                counts_07 = Some((total, missing));
                for (view, _key) in items {
                    let Ok(ee) = view.entry_as::<EncryptedEntryRaw>() else { skipped += 1; continue };
                    let id = crate::transcript_crypto::decrypt(&data_key, &ee.nonce, &ee.cipher)
                        .ok()
                        .and_then(|p| serde_json::from_slice::<serde_json::Value>(&p).ok())
                        .and_then(|v| v["id"].as_str().map(String::from))
                        .unwrap_or_else(|| hex::encode(&view.action_hash));
                    if seen.insert(id.clone()) {
                        sealed_entries.push((id, ee));
                    }
                }
            }
            // With no 0.6 cell to read, a silent 0.7 line is a failed read,
            // never an empty conversation.
            Err(e) if !on_06 => {
                log::warn!("[records] transcript {who}: the 0.7 line did not answer ({e}) and this AI has no 0.6 cell here");
                return Err(e);
            }
            Err(e) => log::info!("[records] transcript {who}: the 0.7 line did not answer ({e}); reading the 0.6 line alone"),
        }
    }

    let mut entries = Vec::new();
    // Grounding annotations recorded after their message (on-demand "Verify
    // sources"), merged into the target message below. Records arrive
    // timestamp-sorted, so applying in order leaves the latest annotation.
    let mut annotations: Vec<GroundingAnnotationPlain> = Vec::new();
    for (id, ee) in sealed_entries.iter() {
        let Ok(plain_bytes) = crate::transcript_crypto::decrypt(&data_key, &ee.nonce, &ee.cipher) else {
            log::warn!("Failed to decrypt a transcript entry (wrong key?)");
            skipped += 1;
            continue;
        };
        // A grounding annotation (not a message) carries the marker.
        if let Ok(ann) = serde_json::from_slice::<GroundingAnnotationPlain>(&plain_bytes) {
            if ann.annotation == "grounding" {
                annotations.push(ann);
                continue;
            }
        }
        let e = match serde_json::from_slice::<MessagePlain>(&plain_bytes) {
            Ok(e) => e,
            Err(err) => {
                // NEVER drop entries silently - a parse failure here
                // reads as "the answer vanished" in the app.
                log::warn!(
                    "Transcript entry failed to parse (dropped): {:?} at column {} of {} bytes",
                    err.classify(),
                    err.column(),
                    plain_bytes.len()
                );
                skipped += 1;
                continue;
            }
        };
        entries.push(entry_info(id.clone(), e));
    }

    // Fold grounding annotations into the messages they target (latest wins).
    fold_annotations(&mut entries, annotations);

    // Content-level ordering (sequence lives inside the ciphertext).
    sort_entries(&mut entries);

    let ms = t0.elapsed().as_millis();
    // A message carried to the 0.7 line has one id on both, so one missing
    // on a line and held on the other is here: the smaller count is the most
    // that can still be on its way from another device.
    let listed = counts_06.map_or(0, |c| c.0).max(counts_07.map_or(0, |c| c.0));
    let not_here = match (counts_06, counts_07) {
        (Some(a), Some(b)) => a.1.min(b.1),
        (a, b) => a.or(b).map_or(0, |c| c.1),
    };
    if let Ok(mut held) = ARRIVED.lock() {
        held.retain(|_, (_, _, at)| at.elapsed() < ARRIVED_KEPT);
        held.insert(conversation_hash.clone(), (listed, not_here, std::time::Instant::now()));
    }
    if entries.is_empty() {
        log::warn!("[records] transcript {who}: {} records, {skipped} skipped, 0 entries in {ms} ms - empty answer ({listed} listed, {not_here} not on this device)", sealed_entries.len());
    } else {
        log::info!("[records] transcript {who}: {} entries from {} records ({skipped} skipped, {not_here} still to arrive) in {ms} ms", entries.len(), sealed_entries.len());
    }
    Ok(entries)
}

/// One message of the person's, with the conversation it belongs to - the
/// memory index rebuild's input, read from the agent's own chain in a few
/// pages instead of one call per conversation.
#[derive(Serialize, Debug)]
pub struct TranscriptTurnInfo {
    pub conversation_hash: String,
    pub hash: String,
    pub role: String,
    pub content: String,
    pub timestamp: i64,
}

#[tauri::command]
pub async fn get_my_transcript_turns(
    app: tauri::AppHandle,
    agent_key: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<Vec<TranscriptTurnInfo>, String> {
    // The move's pass gives way to this call (move_07::give_way).
    let _person = crate::move_07::person_call();
    let t0 = std::time::Instant::now();
    if !hc_state.get()?.is_provisioned(&agent_key).await {
        // No 0.6 cell for this AI here: its own turns from the 0.7 line.
        // While a 0.6 cell exists it holds every turn (writes go there
        // first), so this is the read only without one.
        if crate::conductor::ports(flowsta_hc_lines::Line::V07).is_some() {
            return my_turns_07(&app, &hc_state, &agent_key, t0).await;
        }
        return Err("agent key not provisioned on this conductor".into());
    }
    let manager = hc_state.get()?;
    let (records, total) =
        crate::transcript_pages::all_my_entries(&manager, &agent_key, std::time::Duration::from_secs(120)).await?;
    let data_key = hc_state.get()?.data_key()?;
    let mut turns = Vec::with_capacity(records.len());
    let mut skipped = 0usize;
    for (record, conversation) in records.iter() {
        let Some(entry) = record.entry().as_option() else { continue };
        let Some(app_bytes) = entry.as_app_entry() else { continue };
        let Ok(ee) = rmp_serde::from_slice::<EncryptedEntryRaw>(app_bytes.as_ref().bytes()) else { skipped += 1; continue };
        let Ok(plain_bytes) = crate::transcript_crypto::decrypt(&data_key, &ee.nonce, &ee.cipher) else { skipped += 1; continue };
        if let Ok(ann) = serde_json::from_slice::<GroundingAnnotationPlain>(&plain_bytes) {
            if ann.annotation == "grounding" {
                continue;
            }
        }
        let Ok(e) = serde_json::from_slice::<MessagePlain>(&plain_bytes) else { skipped += 1; continue };
        let info = entry_info(hex::encode(record.action_address().get_raw_39()), e);
        turns.push(TranscriptTurnInfo {
            conversation_hash: hex::encode(conversation.get_raw_39()),
            hash: info.hash,
            role: info.role,
            content: info.content,
            timestamp: info.timestamp,
        });
    }
    log::info!(
        "[records] my turns {}..: {} turns from {} records ({} on the chain, {skipped} skipped) in {} ms",
        &agent_key[..8.min(agent_key.len())],
        turns.len(),
        records.len(),
        total,
        t0.elapsed().as_millis()
    );
    Ok(turns)
}

/// This device's own turns with an AI from its v2 cell, a page at a time:
/// each message carries its own id and its conversation's in its sealed
/// plaintext.
async fn my_turns_07(app: &tauri::AppHandle, hc_state: &State<'_, Arc<HolochainState>>, agent_key: &str, t0: std::time::Instant) -> Result<Vec<TranscriptTurnInfo>, String> {
    let data_key = hc_state.get()?.data_key()?;
    let founding = founding_key_for(app, agent_key);
    let anchor = hex::decode(&founding)
        .ok()
        .filter(|b| b.len() == 39)
        .map(holochain_types::prelude::AgentPubKey::from_raw_39)
        .ok_or("bad founding key")?;
    let cells = crate::hc07::app_cells();
    let (mut turns, mut skipped, mut after_seq) = (Vec::new(), 0usize, None);
    loop {
        let page = cells.my_entries_page(agent_key, &crate::hc07::MyEntriesPage { anchor: anchor.clone(), after_seq, limit: 500 }).await?;
        for (view, _conversation_anchor, _key) in &page.items {
            let Ok(ee) = view.entry_as::<EncryptedEntryRaw>() else { skipped += 1; continue };
            let Ok(plain) = crate::transcript_crypto::decrypt(&data_key, &ee.nonce, &ee.cipher) else { skipped += 1; continue };
            if serde_json::from_slice::<GroundingAnnotationPlain>(&plain).map(|a| a.annotation == "grounding").unwrap_or(false) {
                continue;
            }
            let ids = serde_json::from_slice::<serde_json::Value>(&plain).ok();
            let (Some(id), Some(conversation)) = (
                ids.as_ref().and_then(|v| v["id"].as_str().map(String::from)),
                ids.as_ref().and_then(|v| v["conversation_id"].as_str().map(String::from)),
            ) else {
                skipped += 1;
                continue;
            };
            let Ok(e) = serde_json::from_slice::<MessagePlain>(&plain) else { skipped += 1; continue };
            let info = entry_info(id, e);
            turns.push(TranscriptTurnInfo { conversation_hash: conversation, hash: info.hash, role: info.role, content: info.content, timestamp: info.timestamp });
        }
        match page.next_seq {
            Some(next) if !page.items.is_empty() => after_seq = Some(next),
            _ => break,
        }
    }
    log::info!("[records] my turns {}.. (0.7): {} turns ({skipped} skipped) in {} ms", &agent_key[..8.min(agent_key.len())], turns.len(), t0.elapsed().as_millis());
    Ok(turns)
}

/// A line from the webview into the app log, so what a person saw (a
/// conversation that would not open, a dead click) sits next to what the
/// records answered. Diagnostics reports carry the log; the browser
/// console never leaves the machine.
#[tauri::command]
pub fn ui_log(level: String, line: String) {
    // One line stays one line: a report reads the log line by line.
    let line: String = line.chars().take(600).map(|c| if c.is_control() { ' ' } else { c }).collect();
    match level.as_str() {
        "warn" => log::warn!("[ui] {line}"),
        "error" => log::error!("[ui] {line}"),
        _ => log::info!("[ui] {line}"),
    }
}


/// Check if an agent is provisioned on the Holochain conductor.
/// `ai_id` is checked by provisioning (which uses it as lair seed tag).
#[tauri::command]
pub async fn get_ai_holochain_status(
    ai_id: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<bool, String> {
    // This checks by AI id via provision_agent's scan
    let manager = hc_state.get()?;
    let agents = manager.agents.lock().await;
    Ok(agents.values().any(|a| a.installed_app_id.ends_with(&ai_id)))
}

/// Permanently uninstall an AI's transcript hApp(s) — the conductor half of
/// "purge". The frontend still removes the local config + memory facts; this
/// drops the signed transcripts from the conductor. Best-effort: callers
/// should proceed with local cleanup even if this errors (conductor may be
/// down). `ai_id` is the AI's current id (its agent pub key hex).
#[tauri::command]
pub async fn purge_ai_app(
    app: tauri::AppHandle,
    ai_id: String,
    hc_state: State<'_, Arc<HolochainState>>,
) -> Result<u32, String> {
    let removed = hc_state.get()?.purge_agent(&ai_id).await?;
    log::info!("Purged AI {}: removed {} hApp(s)", ai_id, removed);
    crate::vault_escrow::schedule_full_backup(&app);
    Ok(removed)
}

/// Write a caller-supplied text file (e.g. an exported conversation
/// transcript) to the user's Downloads folder and return the path.
/// The filename is sanitised to a single, safe path component.
#[tauri::command]
pub fn save_text_download(
    app: tauri::AppHandle,
    filename: String,
    content: String,
) -> Result<String, String> {
    use tauri::Manager;
    let mut safe: String = filename
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') { c } else { '_' })
        .collect();
    safe = safe.trim().to_string();
    if safe.is_empty() {
        safe = "export.txt".to_string();
    }
    // A system with no Downloads folder set up (some minimal desktops)
    // gets one in the home folder, not a failed export.
    let dir = match app.path().download_dir() {
        Ok(d) => d,
        Err(e) => app
            .path()
            .home_dir()
            .map(|h| h.join("Downloads"))
            .map_err(|_| format!("No downloads directory: {}", e))?,
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to write: {}", e))?;
    let path = dir.join(safe);
    std::fs::write(&path, content).map_err(|e| format!("Failed to write: {}", e))?;
    Ok(path.display().to_string())
}

#[cfg(test)]
mod size_guard_tests {
    use super::*;

    fn plain_with(content: &str, log: Option<serde_json::Value>) -> MessagePlain {
        MessagePlain {
            role: "assistant".into(),
            model_hash: None,
            provider_fingerprint: None,
            content: content.into(),
            sequence: 1,
            timestamp: 0,
            model: "gpt-5.6-sol".into(),
            thinking: None,
            tokens: None,
            sources: None,
            system_prompt: None,
            mode: None,
            attachments: None,
            images: None,
            grounded: None,
            library: None,
            runtime: None,
            routing_reason: None,
            routing_task: None,
            stopped: None,
            ran_out: None,
            given: None,
            health: None,
            agent_log: log,
            folder_path: None,
        }
    }

    fn size(p: &MessagePlain) -> usize {
        serde_json::to_vec(p).unwrap().len()
    }

    #[test]
    fn old_entries_read_back_without_given() {
        // A reply stored before the record existed.
        let old = serde_json::json!({ "role": "assistant", "content": "Hartwell Mills.", "sequence": 3, "timestamp": 5, "model": "m.gguf", "thinking": null, "tokens": null });
        let plain: MessagePlain = serde_json::from_value(old).unwrap();
        assert!(plain.given.is_none());
        // And a reply stored without one stays as compact as before.
        assert!(!serde_json::to_string(&plain_with("x", None)).unwrap().contains("given"));
    }

    #[test]
    fn given_survives_shrink_to_budget() {
        use crate::memory_block::{GivenExchange, GivenRecord, Ptr, SearchReport};
        let ptr = |s: u32| Ptr { c: 1_768_896_000_000_000, s, t: 1_768_896_090_000_000, a: 0, b: 600 };
        let given = GivenRecord {
            v: 1,
            search: SearchReport { ran: true, found: 12, given: 12, read_share: 1.0, ..Default::default() },
            exchanges: (0..12).map(|i| GivenExchange { before: Some(ptr(i)), hit: ptr(i + 1), after: Some(ptr(i + 2)), score: 0.5, quoted: false }).collect(),
            fingerprint: "f".repeat(64),
            ..Default::default()
        };
        // Twelve exchanges of three pointers are a few kilobytes.
        assert!(serde_json::to_vec(&given).unwrap().len() < 4096);
        let big_log = serde_json::json!({ "items": (0..4000).map(|i| serde_json::json!({ "type": "thought", "text": format!("{i} {}", "x".repeat(400)) })).collect::<Vec<_>>() });
        let mut plain = plain_with("the reply", Some(big_log));
        plain.given = Some(given.clone());
        assert!(size(&plain) > PLAIN_BUDGET);
        shrink_to_budget(&mut plain);
        assert!(size(&plain) <= PLAIN_BUDGET);
        assert_eq!(plain.given, Some(given), "the working log gives way, never the record of what was given");
    }

    #[test]
    fn small_entries_pass_untouched() {
        let mut p = plain_with(
            "a normal answer",
            Some(serde_json::json!({"items": [{"type": "thought", "text": "hi"}]})),
        );
        let before = serde_json::to_vec(&p).unwrap();
        shrink_to_budget(&mut p);
        assert_eq!(serde_json::to_vec(&p).unwrap(), before);
    }

    #[test]
    fn huge_log_fits_and_keeps_the_words() {
        // 99-tool-session shape: many bulky items. Must end under budget
        // with content intact.
        let big_text = "x".repeat(8_000);
        let items: Vec<serde_json::Value> = (0..300)
            .map(|i| {
                serde_json::json!({
                    "id": format!("a{i}"),
                    "type": if i % 3 == 0 { "thought" } else { "action" },
                    "text": big_text,
                    "action": {"label": "Running a command", "detail": big_text, "status": "completed"},
                })
            })
            .collect();
        let mut p = plain_with("the real answer", Some(serde_json::json!({"items": items})));
        assert!(size(&p) > PLAIN_BUDGET);
        shrink_to_budget(&mut p);
        assert!(size(&p) <= PLAIN_BUDGET);
        assert_eq!(p.content, "the real answer");
        // Thoughts went first.
        let items = p.agent_log.as_ref().unwrap()["items"].as_array().unwrap();
        assert!(items.iter().all(|i| i["type"] != "thought"));
    }

    #[test]
    fn giant_content_truncates_with_marker() {
        let mut p = plain_with(&"y".repeat(2_000_000), None);
        shrink_to_budget(&mut p);
        assert!(size(&p) <= PLAIN_BUDGET);
        assert!(p.content.ends_with("..[trimmed to fit the transcript]"));
    }

    #[test]
    fn budget_stays_under_the_zome_cap() {
        // The zome rejects cipher over 1 MiB; encryption overhead is a small
        // constant, so the plaintext budget must sit safely below it.
        assert!(PLAIN_BUDGET + 1024 < 1_048_576);
    }
}

/// A message with nothing in it, for tests.
#[cfg(test)]
pub(crate) fn test_entry(hash: &str, sequence: u32, timestamp: i64) -> TranscriptEntryInfo {
    TranscriptEntryInfo {
        hash: hash.into(), role: "user".into(), content: String::new(), sequence, timestamp,
        model: String::new(), model_hash: None, provider_fingerprint: None, thinking: None, tokens: None,
        sources: None, system_prompt: None, mode: None, attachments: None, images: None, grounded: None, review: None,
        library: None, runtime: None, routing_reason: None, routing_task: None, stopped: None, ran_out: None, given: None, given_line: None, health: None,
        agent_log: None, folder_path: None, kept: Vec::new(),
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;
    use super::test_entry as e;

    #[test]
    fn an_answer_goes_before_a_question_that_took_its_number() {
        let mut entries = vec![test_entry("u1", 0, 10), test_entry("u2", 1, 20), test_entry("a1", 1, 21), test_entry("a2", 2, 30)];
        for e in entries.iter_mut().filter(|e| e.hash.starts_with('a')) {
            e.role = "assistant".into();
        }
        sort_entries(&mut entries);
        let order: Vec<&str> = entries.iter().map(|e| e.hash.as_str()).collect();
        assert_eq!(order, ["u1", "a1", "u2", "a2"]);
    }

    #[test]
    fn two_devices_that_took_the_same_sequence_order_by_time_then_hash_everywhere() {
        let mut a = vec![e("b", 3, 200), e("a", 3, 100), e("z", 2, 900), e("c", 3, 200)];
        let mut b = a.clone();
        b.reverse();
        sort_entries(&mut a);
        sort_entries(&mut b);
        let order: Vec<&str> = a.iter().map(|x| x.hash.as_str()).collect();
        assert_eq!(order, vec!["z", "a", "b", "c"]);
        assert_eq!(order, b.iter().map(|x| x.hash.as_str()).collect::<Vec<_>>(), "the same on both devices");
    }

    #[test]
    fn a_review_stays_with_its_reply_and_an_older_app_passes_over_it() {
        let note = |target: &str, review: serde_json::Value| GroundingAnnotationPlain { annotation: "grounding".into(), target_hash: target.into(), grounded: None, review: Some(review), brought: None, undone: false, timestamp: 1 };
        let mut all = vec![e("a", 1, 1), e("b", 2, 2)];
        fold_annotations(&mut all, vec![note("b", serde_json::json!(1)), note("gone", serde_json::json!(9)), note("b", serde_json::json!(2))]);
        assert_eq!((all[0].review.clone(), all[1].review.clone()), (None, Some(serde_json::json!(2))), "the later one, on its own reply");
        assert!(all[1].grounded.is_none());
        // What an app from before reads: the marker it knows, and nothing to show.
        let sent = serde_json::to_value(note("b", serde_json::json!(1))).unwrap();
        assert_eq!((sent["annotation"].as_str(), sent["grounded"].is_null()), (Some("grounding"), true));
    }
}

#[cfg(test)]
mod founding_tests {
    #[test]
    fn the_twins_folded_into_an_ai_are_found_from_any_of_its_agents() {
        let ais = vec![
            serde_json::json!({ "id": "k-lead", "agentPubKey": "k-lead", "foundingKey": "f-lead", "name": "Veebo" }),
            serde_json::json!({ "id": "k-twin", "agentPubKey": "k-twin", "foundingKey": "k-twin", "foldedInto": "f-lead", "name": "Veebo" }),
            serde_json::json!({ "id": "f-far", "foundingKey": "f-far", "foldedInto": "f-lead", "name": "Veebo" }),
            serde_json::json!({ "id": "k-other", "agentPubKey": "k-other", "name": "Teresa" }),
        ];
        assert_eq!(
            super::folded_twins_from_list(&ais, "k-lead"),
            vec![("k-twin".to_string(), Some("k-twin".to_string())), ("f-far".to_string(), None)],
            "one with a cell here, one not given an agent yet"
        );
        assert!(super::folded_twins_from_list(&ais, "k-other").is_empty());
        assert!(super::folded_twins_from_list(&ais, "k-twin").is_empty(), "a twin leads nothing");
    }

    #[test]
    fn the_founding_key_is_the_record_s_or_the_agent_itself() {
        let ais = vec![
            serde_json::json!({ "id": "k-b", "agentPubKey": "k-b", "foundingKey": "k-a", "name": "Teresa" }),
            serde_json::json!({ "id": "k-c", "agentPubKey": "k-c", "name": "Veebo" }),
        ];
        assert_eq!(super::founding_from_list(&ais, "k-b"), "k-a", "a second device's agent lists at the founding key");
        assert_eq!(super::founding_from_list(&ais, "k-c"), "k-c", "no founding key recorded: the agent is the address");
        assert_eq!(super::founding_from_list(&ais, "k-x"), "k-x", "an unknown agent is its own address");
    }
}
