// Bridge to the Your Own AI Build coding agent over ACP (JSON-RPC on stdio).
//
// The agent runs as a child process (`your-own-ai-build agent stdio`). This
// module owns the process, drives the handshake (initialize -> session/new),
// and forwards traffic to the frontend as events:
//   agent-update      every session/update + agent notification (raw JSON)
//   agent-ready       { sessionId } once the session is open
//   agent-permission  a session/request_permission request needing a UI answer
//   agent-turn        the response that ends a prompt turn (stopReason, usage)
//   agent-log         stderr lines
//   agent-exit        { code } when the process terminates
//
// Permission requests are ALWAYS surfaced to the user; nothing is auto-approved.

/// The API key the app writes into its Build helper's config: random, made
/// once per run. The local endpoint takes a call carrying it as the app's
/// own helper (whose sessions the app records itself); a program that sends
/// any other key, `local` included, is an outside caller and is recorded.
pub(crate) fn harness_key() -> &'static str {
    static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        use rand::RngCore;
        let mut bytes = [0u8; 24];
        rand::thread_rng().fill_bytes(&mut bytes);
        format!("yoai-build-{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
    })
}

/// Whether an `Authorization` header is this run's Build helper's.
pub(crate) fn is_own_harness(authorization: Option<&str>, key: &str) -> bool {
    authorization.map(str::trim).and_then(|a| a.strip_prefix("Bearer ").or_else(|| a.strip_prefix("bearer "))).is_some_and(|k| k.trim() == key)
}

use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tauri_plugin_shell::ShellExt;
use tokio::sync::Mutex;

/// The window the open session was told, when it is a LOCAL one; 0 when
/// the session serves online or no session is open. The inference server
/// holds a local load to it when the model switches for an agent turn, so
/// the agent's compaction and the server's window agree.
pub static AGENT_WINDOW: AtomicU64 = AtomicU64::new(0);
/// The window a local model is asked to hold for an agent session. The
/// harness's own instructions and tool schemas take ~14k tokens before any
/// work (measured 09-23: 13.9k with two tools); below ~32k it condenses on
/// every step - each one a full model call, 20-140 s on a 4B model - and
/// the project is unusable. Clamped to the model's trained context by the
/// loader; a fine-tune pin still wins.
pub const AGENT_ROOM: u64 = 32_768;
/// Below this window a locally served session cannot start at all: the
/// harness's own instructions and tool list are sent whole with the first
/// question (measured 12-15 on helper 0.5.0 with no added tools: 8,477 to
/// 8,658 tokens), so on an 8k window the engine refuses the request before
/// the question is read and the person saw the engine's own error in red.
/// The next window up (16k) starts, short of room.
pub const AGENT_FLOOR: u64 = 12_288;
/// The offline model the open session's turns are served by, when the
/// session is a local one (set with AGENT_WINDOW).
static AGENT_SERVING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// A locally served session whose window cannot hold a project's first
/// request: what the person is told in place of sending it.
#[derive(serde::Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoRoom {
    /// The window the serving model gets on this computer, in tokens.
    pub window: u64,
    /// The offline model the session is served by.
    pub model: String,
    /// Another model on this computer that holds a project here, if any.
    pub bigger: Option<String>,
}

/// Whether a window is too small for a session to start (pure).
pub(crate) fn below_floor(local_window: u64) -> bool {
    local_window > 0 && local_window < AGENT_FLOOR
}

/// Asked before each project turn is sent: Some when the open session is
/// served on this computer by a model whose window cannot hold the first
/// request. Reads the window the model really holds when it is the loaded
/// one (a sizing made before the load can be generous: 12-15 a session was
/// told 32k and the card gave 8k).
#[tauri::command]
pub async fn agent_room(app: AppHandle) -> Result<Option<NoRoom>, String> {
    let told = AGENT_WINDOW.load(Ordering::SeqCst);
    if told == 0 {
        return Ok(None);
    }
    let Some(model) = AGENT_SERVING.lock().map_err(|e| e.to_string())?.clone() else { return Ok(None) };
    let llm = app.state::<crate::llm::LLMState>();
    let loaded = llm.first().current_model.lock().await.clone();
    let window = if loaded.as_deref() == Some(model.as_str()) { crate::llm::current_ctx_size() as u64 } else { told };
    if !below_floor(window) {
        return Ok(None);
    }
    // A model already here that the machine gives a project's room.
    let mut bigger = None;
    if let Some(best) = crate::router::agent_local_pick(&app, "code", "balanced").await {
        if !best.eq_ignore_ascii_case(&model) {
            // The smallest window that starts a session, not the full room:
            // a model that holds 16k here runs the project, short of room.
            if crate::llm::rung_for_window(&app, &best, AGENT_FLOOR).await.is_some() {
                bigger = Some(best);
            }
        }
    }
    log::info!("[agent] no room to start: '{model}' holds {window} tokens (a session needs {AGENT_FLOOR}); a model here that can: {bigger:?}");
    Ok(Some(NoRoom { window, model, bigger }))
}
/// Built-in tools removed from every session before the model sees them.
/// The tool schemas are the bulk of what a turn costs before any work
/// (09-23: 36.6 KB of schemas, ~9k tokens, of a 14k baseline); these five
/// are xAI's own workflow scripting, its feedback channel and its job
/// scheduler - not part of a project here, and ~12.7 KB of the schemas.
/// The system prompt is templated on the tools present, so it shrinks with
/// them. Helpers, plan mode, monitors and questions stay.
pub const DROPPED_TOOLS: &str = "workflow,send_feedback,scheduler_create,scheduler_list,scheduler_delete";

/// Milliseconds since the current agent process spawned (0 if unknown).
fn startup_ms(app: &AppHandle) -> u128 {
    app.state::<AgentBridgeState>()
        .started_at
        .lock()
        .unwrap()
        .map(|t| t.elapsed().as_millis())
        .unwrap_or(0)
}

pub struct AgentBridgeState {
    child: Mutex<Option<CommandChild>>,
    session_id: Mutex<Option<String>>,
    /// This session's web gate id (web_gate): which addresses the agent may read without asking.
    gate_id: Mutex<String>,
    /// The open workspace folder - the single source of truth, so every
    /// page (not just the chat route) can render the workspace slot.
    folder: Mutex<Option<String>>,
    /// Asks on screen that are a download from one site (download_grant):
    /// request id -> (the site, the option that allows this once). Only the
    /// site named here can be kept when the person ticks "don't ask again".
    download_asks: Mutex<std::collections::HashMap<u64, (String, String)>>,
    next_id: AtomicU64,
    /// Responses we await by id (extension requests such as undo). Anything
    /// not registered here keeps flowing to the frontend as `agent-turn`.
    pending: Mutex<std::collections::HashMap<u64, tokio::sync::oneshot::Sender<Value>>>,
    /// When the current agent process was spawned - startup-phase timing
    /// for the "getting this project ready" window.
    started_at: std::sync::Mutex<Option<std::time::Instant>>,
    /// Bumped on every spawn. A previous agent process dying AFTER its
    /// replacement started must neither clear the new process's state nor
    /// emit agent-exit - without this, reopening a folder raced the old
    /// process's death event and the fresh session showed "stopped".
    generation: AtomicU64,
    /// A session that carries tools is READY only once the agent reports its
    /// tool servers are up (`x.ai/mcp_initialized`): a tool started through
    /// `npx` or `uv` takes seconds, and a first message sent before that is
    /// answered by an AI that cannot see its tools ("the server is still
    /// connecting"). `Some(sid)` = the ready signal is being held for it.
    ready_held: Mutex<Option<String>>,
    /// The agent has reported its tool servers up, for the current session.
    tools_up: std::sync::atomic::AtomicBool,
    /// The permission mode the person has chosen for this session ("ask",
    /// "auto" or "all"). It can change while the session is still opening:
    /// the helper has nothing to apply it to then, so it is read from here
    /// once the session exists.
    permission_mode: Mutex<String>,
    /// The helper could not be told what this project always asks about: the
    /// session asks about everything, and no wider level is taken.
    asks_all: std::sync::atomic::AtomicBool,
    /// The helper this session runs on.
    binary: Mutex<String>,
    /// The copy of the project the session works in. `folder` stays the
    /// project's own: memory, settings and permissions are the project's.
    copy: Mutex<Option<crate::project_copy::WorkCopy>>,
}

impl AgentBridgeState {
    /// Is a project session open (or stopped-but-open)? Used by the
    /// uninstaller to refuse pulling the binary from under a live session.
    /// The open workspace folder, when there is one.
    pub async fn open_folder(&self) -> Option<String> {
        self.folder.lock().await.clone()
    }

    pub(crate) async fn helper_binary(&self) -> String {
        self.binary.lock().await.clone()
    }

    /// The copy of the project the session works in, when it works in one.
    pub(crate) async fn copy_folder(&self) -> Option<String> {
        self.copy.lock().await.as_ref().map(|c| c.folder().to_string_lossy().into_owned())
    }

    pub(crate) async fn copy_id(&self) -> Option<String> {
        self.copy.lock().await.as_ref().map(|c| c.id.clone())
    }

    /// The folder the session works in: the copy, else the project's own.
    pub(crate) async fn work_folder(&self) -> Option<String> {
        match self.copy_folder().await {
            Some(copy) => Some(copy),
            None => self.open_folder().await,
        }
    }

    pub async fn has_open_folder(&self) -> bool {
        self.folder.lock().await.is_some()
    }

    /// Is the agent's process running now? A project whose agent has ended
    /// keeps its folder (`has_open_folder` stays true), but nothing holds
    /// the helper's program file then, so it can be replaced.
    pub async fn agent_running(&self) -> bool {
        self.child.lock().await.is_some()
    }

    /// Is the open session a TOOLS session (a chat that carries tools, run
    /// in the hidden scratch workspace) rather than a project folder?
    pub async fn is_tools_session(&self) -> bool {
        self.folder
            .lock()
            .await
            .as_deref()
            .map_or(false, |f| f.contains("tool-sessions"))
    }

    pub fn new() -> Self {
        Self {
            child: Mutex::new(None),
            binary: Mutex::new(String::new()),
            session_id: Mutex::new(None),
            gate_id: Mutex::new(String::new()),
            folder: Mutex::new(None),
            copy: Mutex::new(None),
            next_id: AtomicU64::new(1),
            pending: Mutex::new(std::collections::HashMap::new()),
            download_asks: Mutex::new(std::collections::HashMap::new()),
            started_at: std::sync::Mutex::new(None),
            generation: AtomicU64::new(0),
            ready_held: Mutex::new(None),
            tools_up: std::sync::atomic::AtomicBool::new(false),
            permission_mode: Mutex::new("ask".to_string()),
            asks_all: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

/// How long a session waits for its tools before it opens without them.
const TOOLS_READY_WAIT: std::time::Duration = std::time::Duration::from_secs(45);

/// Tell the app the session is open - at once when it carries no tools or
/// they are already up, otherwise when they are (or after the wait: a tool
/// that never starts must not hang the conversation; the start-failure
/// notice then says which one).
async fn announce_ready(app: &AppHandle, sid: String, carries_tools: bool) {
    let state = app.state::<AgentBridgeState>();
    if !carries_tools || state.tools_up.load(Ordering::SeqCst) {
        log::info!("[agent] ready in {}ms", startup_ms(app));
        let _ = app.emit("agent-ready", json!({ "sessionId": sid }));
        return;
    }
    *state.ready_held.lock().await = Some(sid.clone());
    log::info!("[agent] session open - waiting for its tools before the first message");
    let app = app.clone();
    let gen = state.generation.load(Ordering::SeqCst);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(TOOLS_READY_WAIT).await;
        let state = app.state::<AgentBridgeState>();
        if state.generation.load(Ordering::SeqCst) != gen {
            return;
        }
        let held = state.ready_held.lock().await.take();
        if let Some(sid) = held {
            log::warn!("[agent] tools not reported up after {}s - opening the session without waiting longer", TOOLS_READY_WAIT.as_secs());
            let _ = app.emit("agent-ready", json!({ "sessionId": sid }));
        }
    });
}

/// The agent's "every tool server is up" notice (`x.ai/mcp_initialized`).
async fn tools_are_up(app: &AppHandle, params: Option<&Value>) {
    let state = app.state::<AgentBridgeState>();
    state.tools_up.store(true, Ordering::SeqCst);
    let count = params.and_then(|p| p.get("mcpToolCount")).and_then(Value::as_u64).unwrap_or(0);
    let ms = params.and_then(|p| p.get("elapsedMs")).and_then(Value::as_u64).unwrap_or(0);
    log::info!("[agent] tools up: {count} tool(s) in {ms} ms");
    let held = state.ready_held.lock().await.take();
    if let Some(sid) = held {
        log::info!("[agent] ready in {}ms", startup_ms(app));
        let _ = app.emit("agent-ready", json!({ "sessionId": sid }));
    }
}

const INIT_ID: u64 = 1;
const SESSION_NEW_ID: u64 = 2;
/// `session/set_model` sent right after the session opens (when a model was
/// requested). The agent ignores metas on session/new; this request is the
/// real selection mechanism - ids are the `:11435` catalog's name slugs
/// (e.g. `kimiveebo:agent`).
const SET_MODEL_ID: u64 = 3;

/// Stable identifier the agent uses to key persisted permission grants
/// (per folder, per client). Changing it would silently reset every
/// "don't ask again" the user has granted.
pub(crate) const CLIENT_IDENTIFIER: &str = "your-own-ai";

/// The agent's selectable model catalog is CONFIG-DEFINED: `session/set_model`
/// only resolves ids that exist in `~/.your-own-ai-build/config.toml` (by
/// `[model.*]` section key, or by an entry's `model` string). Nothing is
/// discovered from the local server's model list. So before starting the
/// agent, make sure the conversation's AI has an entry - appending a new
/// `[model.<slug>]` table is valid TOML and leaves the user's file intact.
/// The harness's subagent model map, by what each helper does (its own
/// descriptions): `plan` - "software architect for planning implementation
/// strategies", read-only - takes the Planning slot (the AI's own routing);
/// `explore` - read-only searching - goes to the device worker when a local
/// model is agent-ready, where the inference server decides per call
/// whether this device answers (never a load, never under memory pressure,
/// never beyond the device queue's cap); `general-purpose` - the helpers the
/// agent hands ALL file changes, builds and tests to - goes to the hands
/// worker when a model on the person's own hardware (this computer or their
/// server) is graded for it (`router::HANDS_BAR`), decided again per call;
/// otherwise it is left unmapped, so it inherits the agent's own model (the
/// Agent slot). Before 10-17 it took the Planning slot and `plan` the
/// agent's model: the wrong way round.
pub(crate) fn subagent_models_block(device_workers: bool, hands_workers: bool) -> String {
    let mut block = "[subagents.models]\n\"plan\" = \"planning\"\n".to_string();
    if device_workers {
        block.push_str("\"explore\" = \"device-worker\"\n");
    }
    if hands_workers {
        block.push_str("\"general-purpose\" = \"hands-worker\"\n");
    }
    block
}

/// The window a hands-on helper's session was told at open (0 = hands
/// workers are off). A server holding less does not take the helper.
pub static HANDS_WINDOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The window a reading helper (the device worker) was told at open.
pub static WORKER_WINDOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The harness's own caps on helpers: at most this many at once (the rest
/// queue, never fail), nested one level (a helper's helper is where cost
/// runs away unseen).
pub(crate) const SUBAGENTS_MAX_CONCURRENT: u32 = 4;
pub(crate) fn subagents_block() -> String {
    format!("[subagents]\nmax_concurrent = {SUBAGENTS_MAX_CONCURRENT}\nlimit_behavior = \"queue\"\nmax_depth = 1\n")
}

/// How long the app waits for the helper to open a session before it says
/// that none came. A session is created in a second or two; a first start
/// that also reads a large folder's settings has been seen to take ten.
pub(crate) const SESSION_START_LIMIT_SECS: u64 = 90;

/// Whether the wait for a session has run out: the helper that was asked is
/// still the one running, and it has opened none.
pub(crate) fn session_start_is_overdue(same_helper: bool, running: bool, has_session: bool) -> bool {
    same_helper && running && !has_session
}

/// What the helper said when it refused to open a session, in a line for a
/// person: its message, and the detail it gave if any. The helper's own
/// words only; nothing of the person's is in them.
pub(crate) fn session_refused_text(msg: &Value) -> String {
    let said = msg.pointer("/error/message").and_then(Value::as_str).unwrap_or("").trim();
    let detail = msg.pointer("/error/data").and_then(Value::as_str).unwrap_or("").trim();
    match (said.is_empty(), detail.is_empty()) {
        (true, true) => "The project helper would not open a session, and gave no reason.".to_string(),
        (false, true) => format!("The project helper would not open a session: {said}."),
        (true, false) => format!("The project helper would not open a session: {detail}."),
        (false, false) => format!("The project helper would not open a session: {said} ({detail})."),
    }
}

/// The name of the helper's own folder in the person's home.
const HELPER_DIR: &str = ".your-own-ai-build";
/// The variable that tells the helper where its own folder is.
pub(crate) const HELPER_HOME_VAR: &str = "YOUR_OWN_AI_BUILD_HOME";
/// Names the project to a helper that works in a copy of it: what is allowed
/// without asking is the project's.
pub(crate) const COPY_OF_VAR: &str = "YOUR_OWN_AI_BUILD_COPY_OF";

/// The helper's own folder (its settings, sessions, skills, tool list):
/// the one named in `YOUR_OWN_AI_BUILD_HOME` when that is set, else
/// `.your-own-ai-build` in the home folder.
pub(crate) fn helper_home_from(named: Option<std::ffi::OsString>, home: &std::path::Path) -> std::path::PathBuf {
    match named.filter(|n| !n.is_empty()) {
        Some(n) => std::path::PathBuf::from(n),
        None => home.join(HELPER_DIR),
    }
}

/// The helper's own folder for this app. The app writes the helper's
/// settings there and starts the helper with the folder named to it, so
/// the two always agree. Left to itself the helper finds its folder from
/// the environment's home, and the app from the system's record of it: on
/// Windows those can differ (a redirected profile), and a helper that read
/// another folder found no settings and refused to open a session
/// ("Authentication required"), with nothing shown.
pub(crate) fn helper_home(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let home = app.path().home_dir().map_err(|e| format!("cannot resolve home dir: {}", e))?;
    Ok(helper_home_from(std::env::var_os(HELPER_HOME_VAR), &home))
}

fn ensure_agent_model_entry(
    helper_home: &std::path::Path,
    slug: &str,
    agent_ctx: u64,
    plan_ctx: u64,
    device_workers: bool,
    worker_ctx: u32,
    hands_ctx: Option<u64>,
    web_allowed: bool,
) -> Result<(), String> {
    let inference_port = crate::ports::inference();
    let config_path = helper_home.join("config.toml");
    let existing = std::fs::read_to_string(&config_path).unwrap_or_default();
    let header = format!("[model.{}]", slug);
    // The key this run's Build helper sends, so the endpoint knows its own
    // helper from any other program on this computer.
    let harness_key = harness_key();
    // context_window must be the SERVING model's true window (resolved by
    // router::agent_serving_window): the agent compacts as it approaches
    // this number. Too big for a local model = truncation ("Internal
    // error" after eight good calls); the local number for an online model
    // = compacting constantly inside a million-token window.
    let ctx = agent_ctx;
    let entry = format!(
        "{header}\nmodel = \"{slug}:agent\"\nbase_url = \"http://localhost:{inference_port}/v1\"\nname = \"{slug}\"\napi_key = \"{harness_key}\"\napi_backend = \"chat_completions\"\ncontext_window = {ctx}\n",
    );
    let content = if let Some(start) = existing.find(&header) {
        // Replace our managed section in place (up to the next section or
        // EOF) so a changed context size takes effect on the next open.
        let after = &existing[start + header.len()..];
        let end = after
            .find("\n[")
            .map(|i| start + header.len() + i + 1)
            .unwrap_or(existing.len());
        format!("{}{}{}", &existing[..start], entry, &existing[end..])
    } else {
        format!("{}\n{}", existing, entry)
    };
    // Planning/helper subagents get their own catalog entry: model
    // "<slug>:plan" routes through the provider's Planning slot (reasoning-
    // lean tool-driver), and [subagents.models] points the built-in
    // subagent type at it. No harness changes - these are its own hooks.
    let plan_header = "[model.planning]";
    let ctx = plan_ctx;
    let plan_entry = format!(
        "{plan_header}\nmodel = \"{slug}:plan\"\nbase_url = \"http://localhost:{inference_port}/v1\"\nname = \"planning\"\napi_key = \"{harness_key}\"\napi_backend = \"chat_completions\"\ncontext_window = {ctx}\n",
    );
    let content = if let Some(start) = content.find(plan_header) {
        let after = &content[start + plan_header.len()..];
        let end = after
            .find("\n[")
            .map(|i| start + plan_header.len() + i + 1)
            .unwrap_or(content.len());
        format!("{}{}{}", &content[..start], plan_entry, &content[end..])
    } else {
        format!("{}\n{}", content, plan_entry)
    };
    // Explore subagents (read-only fan-out searching) are high-volume,
    // low-reasoning work - when a capable local model fits, they run on the
    // device: free, private, and the leader stays in charge. The
    // "device-worker" entry forces the offline pick via ":agent-device".
    let dw_header = "[model.device-worker]";
    let dw_ctx = worker_ctx;
    let dw_entry = format!(
        "{dw_header}\nmodel = \"{slug}:agent-device\"\nbase_url = \"http://localhost:{inference_port}/v1\"\nname = \"device-worker\"\napi_key = \"{harness_key}\"\napi_backend = \"chat_completions\"\ncontext_window = {dw_ctx}\n",
    );
    let content = if let Some(start) = content.find(dw_header) {
        let after = &content[start + dw_header.len()..];
        let end = after
            .find("\n[")
            .map(|i| start + dw_header.len() + i + 1)
            .unwrap_or(content.len());
        format!("{}{}{}", &content[..start], dw_entry, &content[end..])
    } else {
        format!("{}\n{}", content, dw_entry)
    };
    // Hands-on helpers (file changes, builds, tests) on the person's own
    // hardware: ":agent-hands" is placed per call on this computer or their
    // server, and takes the leader's route when neither can take it then.
    let hw_header = "[model.hands-worker]";
    let hw_ctx = hands_ctx.unwrap_or(dw_ctx as u64);
    let hw_entry = format!(
        "{hw_header}\nmodel = \"{slug}:agent-hands\"\nbase_url = \"http://localhost:{inference_port}/v1\"\nname = \"hands-worker\"\napi_key = \"{harness_key}\"\napi_backend = \"chat_completions\"\ncontext_window = {hw_ctx}\n",
    );
    let content = if let Some(start) = content.find(hw_header) {
        let after = &content[start + hw_header.len()..];
        let end = after
            .find("\n[")
            .map(|i| start + hw_header.len() + i + 1)
            .unwrap_or(content.len());
        format!("{}{}{}", &content[..start], hw_entry, &content[end..])
    } else {
        format!("{}\n{}", content, hw_entry)
    };
    let sub_header = "[subagents.models]";
    let sub_entry = subagent_models_block(device_workers, hands_ctx.is_some());
    let content = if let Some(start) = content.find(sub_header) {
        let after = &content[start + sub_header.len()..];
        let end = after
            .find("\n[")
            .map(|i| start + sub_header.len() + i + 1)
            .unwrap_or(content.len());
        format!("{}{}{}", &content[..start], sub_entry, &content[end..])
    } else {
        format!("{}\n{}", content, sub_entry)
    };
    let caps_header = "[subagents]\n";
    let caps_entry = subagents_block();
    let content = if let Some(start) = content.find(caps_header) {
        let after = &content[start + caps_header.len()..];
        let end = after
            .find("\n[")
            .map(|i| start + caps_header.len() + i + 1)
            .unwrap_or(content.len());
        format!("{}{}{}", &content[..start], caps_entry, &content[end..])
    } else {
        format!("{}\n{}", content, caps_entry)
    };

    // The agent's ROLE models (compaction summaries etc.) follow the current
    // AI. session_summary carries a ":summary" suffix so the inference
    // server can RECOGNIZE compaction (it was indistinguishable from a chat
    // turn - a real session showed a long silent pause that was the agent
    // tidying its context on the online model with nothing in the rail):
    // it routes it like the session's agent turns and surfaces it as a
    // step. Same suffix mechanism as ":agent" / ":plan".
    let roles_header = "[models]";
    let roles = format!(
        "{roles_header}\ndefault = \"{slug}\"\nsession_summary = \"{slug}:summary\"\nimage_description = \"{slug}\"\nweb_search = \"{slug}\"\n",
    );
    let content = if let Some(start) = content.find(roles_header) {
        let after = &content[start + roles_header.len()..];
        let end = after
            .find("\n[")
            .map(|i| start + roles_header.len() + i + 1)
            .unwrap_or(content.len());
        format!("{}{}{}", &content[..start], roles, &content[end..])
    } else {
        format!("{}\n{}", content, roles)
    };
    // The harness's own fetch stays OFF: pages are read by our `web` MCP
    // tool (inference_server.rs), which applies the address rules (no
    // local or private hosts, redirects reported, body capped) and has the
    // helper model read long pages. Web search is gated by the local server
    // on the AI's web switch. Written at every session open.
    let _ = web_allowed;
    let features_header = "[features]";
    // The helper's summary of each turn is OFF: it is a second model call
    // after every reply, for a line this app never shows (its titles are
    // its own). The same switch covers the helper's title refresh.
    let features = format!("{features_header}\nweb_fetch = false\nturn_summary = false\n");
    let content = if let Some(start) = content.find(features_header) {
        let after = &content[start + features_header.len()..];
        let end = after
            .find("\n[")
            .map(|i| start + features_header.len() + i + 1)
            .unwrap_or(content.len());
        // Keep any other feature keys the user set; web_fetch and
        // turn_summary are ours.
        let block = &content[start..end];
        let kept: Vec<&str> = block
            .lines()
            .skip(1)
            .filter(|l| {
                let l = l.trim_start();
                !l.starts_with("web_fetch") && !l.starts_with("turn_summary")
            })
            .collect();
        let rebuilt = if kept.is_empty() {
            features
        } else {
            format!("{}{}\n", features, kept.join("\n"))
        };
        format!("{}{}{}", &content[..start], rebuilt, &content[end..])
    } else {
        format!("{}\n{}", content, features)
    };
    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create agent config dir: {}", e))?;
    }
    std::fs::write(&config_path, content)
        .map_err(|e| format!("cannot write agent config: {}", e))
}

/// Replace ONE key inside a TOML table (`[header]`), keeping every other key
/// the user set; creates the table when absent. Same keep-the-rest splice as
/// the `[features]` block above, generalized.
fn splice_toml_key(content: &str, header: &str, key: &str, line: &str) -> String {
    if let Some(start) = content.find(header) {
        let after = &content[start + header.len()..];
        let end = after
            .find("\n[")
            .map(|i| start + header.len() + i + 1)
            .unwrap_or(content.len());
        let block = &content[start..end];
        let kept: Vec<&str> = block
            .lines()
            .skip(1)
            .filter(|l| !l.trim_start().starts_with(key))
            .collect();
        let rebuilt = if kept.is_empty() {
            format!("{header}\n{line}\n")
        } else {
            format!("{header}\n{line}\n{}\n", kept.join("\n"))
        };
        format!("{}{}{}", &content[..start], rebuilt, &content[end..])
    } else {
        format!("{content}\n{header}\n{line}\n")
    }
}

/// Auto-permission knobs the app owns in the agent's config.toml, written at
/// every session open. `[ui] permission_mode = "ask"` pins the harness's
/// default to asking - Auto is only ever requested per session (`_meta.autoMode`)
/// or flipped live, never left on in a file. Under Auto, grey commands are
/// judged by the SESSION's own model (`classifier = "model"` - it proposed
/// the command, so the judge call carries nothing it hasn't seen; offline
/// AIs judge locally for free) with `prompt_type = "just_command"` so only
/// the command itself is judged, never the transcript.
fn ensure_agent_permission_config(helper_home: &std::path::Path) -> Result<(), String> {
    let config_path = helper_home.join("config.toml");
    let content = std::fs::read_to_string(&config_path).unwrap_or_default();
    let content = splice_toml_key(&content, "[ui]", "permission_mode", "permission_mode = \"ask\"");
    let content = splice_toml_key(&content, "[auto_mode]", "classifier", "classifier = \"model\"");
    let content = splice_toml_key(&content, "[auto_mode]", "prompt_type", "prompt_type = \"just_command\"");
    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create agent config dir: {}", e))?;
    }
    std::fs::write(&config_path, content).map_err(|e| format!("cannot write agent config: {}", e))
}

/// How full the context may get before the session shrinks it by itself,
/// as a percent of the window. The harness's own default.
pub(crate) const AUTO_COMPACT_AT: u8 = 85;

/// The line the app owns in the agent's `[session]` table: when the session
/// compacts by itself. Off is written as 100: the harness then never starts
/// one itself (the person compacts when they choose).
pub(crate) fn compact_config_line(auto: bool) -> String {
    format!("auto_compact_threshold_percent = {}", if auto { AUTO_COMPACT_AT } else { 100 })
}

fn ensure_agent_compact_config(helper_home: &std::path::Path, auto: bool) -> Result<(), String> {
    let config_path = helper_home.join("config.toml");
    let content = std::fs::read_to_string(&config_path).unwrap_or_default();
    let content = splice_toml_key(&content, "[session]", "auto_compact_threshold_percent", &compact_config_line(auto));
    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create agent config dir: {}", e))?;
    }
    std::fs::write(&config_path, content).map_err(|e| format!("cannot write agent config: {}", e))
}

/// How full the open session's context is, as the harness itself counts it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AgentContext {
    /// Tokens in use, and the window they are counted against.
    pub used: u64,
    pub total: u64,
    /// Percent of the window in use, 0 to 100.
    pub percent: u8,
    /// The percent at which the session compacts by itself (100: it does not).
    pub compacts_at: u8,
    /// Times this session has compacted.
    pub compactions: u64,
}

/// Read the context figures out of the harness's answer to a session info
/// request, wherever in it the `context` object sits. None when the answer
/// has none (an older harness, or no session).
pub(crate) fn context_from_reply(reply: &Value) -> Option<AgentContext> {
    fn find<'a>(v: &'a Value, depth: u8) -> Option<&'a Value> {
        let obj = v.as_object()?;
        if let Some(c) = obj.get("context").filter(|c| c.get("total").is_some()) {
            return Some(c);
        }
        if depth == 0 {
            return None;
        }
        obj.values().find_map(|inner| find(inner, depth - 1))
    }
    let c = find(reply, 4)?;
    let total = c.get("total").and_then(Value::as_u64).filter(|t| *t > 0)?;
    let used = c.get("used").and_then(Value::as_u64).unwrap_or(0);
    let percent = c
        .get("usagePct")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| used.saturating_mul(100) / total)
        .min(100) as u8;
    Some(AgentContext {
        used,
        total,
        percent,
        compacts_at: c.get("autoCompactThresholdPercent").and_then(Value::as_u64).unwrap_or(u64::from(AUTO_COMPACT_AT)).min(100) as u8,
        compactions: c.get("compactionCount").and_then(Value::as_u64).unwrap_or(0),
    })
}

/// How full the open session's context is. None when no session is open
/// or the harness does not say.
#[tauri::command]
pub async fn agent_context_info(state: State<'_, AgentBridgeState>) -> Result<Option<AgentContext>, String> {
    let Some(session_id) = state.session_id.lock().await.clone() else { return Ok(None) };
    let reply = match request_reply(&state, "_x.ai/session/info", json!({ "sessionId": session_id }), std::time::Duration::from_secs(8)).await {
        Ok(r) => r,
        Err(_) => return Ok(None),
    };
    Ok(context_from_reply(&reply))
}

/// How much of one tool result the harness keeps inline, in bytes: an
/// eighth of the serving window (four bytes a token), never below 6 KB
/// (a useful page of output) and never above the harness's own 20 KB
/// default. A 5k-token scene dump on a 16k window walled a session
/// mid-task (the request overshot in ONE step, so compaction never got
/// its turn); at 8 KB it becomes a page the model can ask more of.
pub(crate) fn tool_result_cap_bytes(ctx_tokens: u64) -> usize {
    let eighth_tokens = ctx_tokens / 8;
    let bytes = eighth_tokens.saturating_mul(4);
    bytes.clamp(6_000, 20_000) as usize
}

#[cfg(test)]
mod tool_result_cap_tests {
    #[test]
    fn a_session_that_does_not_come_is_said() {
        use serde_json::json;
        // The helper refused, as it does with no settings to read.
        let refused = json!({ "jsonrpc": "2.0", "id": 2, "error": { "code": -32000, "message": "Authentication required", "data": "no auth method id provided" } });
        assert_eq!(super::session_refused_text(&refused), "The project helper would not open a session: Authentication required (no auth method id provided).");
        assert_eq!(super::session_refused_text(&json!({ "error": { "message": "Internal error" } })), "The project helper would not open a session: Internal error.");
        assert_eq!(super::session_refused_text(&json!({ "result": {} })), "The project helper would not open a session, and gave no reason.");
        // The wait has run out only for the helper that was asked, still
        // running, with no session.
        assert!(super::session_start_is_overdue(true, true, false));
        assert!(!super::session_start_is_overdue(true, true, true));
        assert!(!super::session_start_is_overdue(false, true, false));
        assert!(!super::session_start_is_overdue(true, false, false));
    }

    /// A switch made while the project is opening is kept for the session,
    /// both ways: "all" is not lost, and going back to "ask" is not either.
    #[test]
    fn a_permission_switch_while_opening_is_kept() {
        tauri::async_runtime::block_on(async {
            let bridge = super::AgentBridgeState::new();
            for mode in ["all", "ask", "auto"] {
                // No session and no process yet: kept, and not an error.
                assert_eq!(super::switch_permission_mode(&bridge, mode).await, Ok(()));
                assert_eq!(bridge.permission_mode.lock().await.as_str(), mode);
            }
            // With a session it goes to the helper, which is not running here.
            *bridge.session_id.lock().await = Some("a-session".to_string());
            assert!(super::switch_permission_mode(&bridge, "ask").await.is_err());
            // What this project always asks about is not held: no wider level.
            bridge.asks_all.store(true, std::sync::atomic::Ordering::SeqCst);
            assert!(super::switch_permission_mode(&bridge, "all").await.unwrap_err().starts_with("This session asks"));
            assert_eq!(bridge.permission_mode.lock().await.as_str(), "ask");
        });
    }

    #[test]
    fn the_permission_message_is_the_one_the_helper_reads() {
        let said = |mode: &str| {
            let m = super::permission_mode_message(mode);
            assert_eq!(m["method"], "_x.ai/yolo_mode_changed");
            assert!(m.get("id").is_none());
            let p = &m["params"];
            (p["yolo_mode"].as_bool().unwrap(), p["auto_mode"].as_bool().unwrap(), p["permission_mode"].as_str().unwrap().to_string())
        };
        assert_eq!(said("all"), (true, false, "always-approve".to_string()));
        assert_eq!(said("auto"), (false, true, "auto".to_string()));
        assert_eq!(said("ask"), (false, false, "ask".to_string()));
        // Anything not known asks.
        assert_eq!(said("something"), (false, false, "ask".to_string()));
    }

    #[test]
    fn the_helper_is_told_where_its_folder_is() {
        use std::ffi::OsString;
        use std::path::Path;
        let home = Path::new("/home/someone");
        // Nothing named: the folder in the home folder.
        assert_eq!(super::helper_home_from(None, home), home.join(".your-own-ai-build"));
        assert_eq!(super::helper_home_from(Some(OsString::new()), home), home.join(".your-own-ai-build"));
        // A folder named in the environment is the one both use.
        assert_eq!(super::helper_home_from(Some(OsString::from("/elsewhere/helper")), home), Path::new("/elsewhere/helper"));
        // The variable is the one the helper reads.
        assert_eq!(super::HELPER_HOME_VAR, "YOUR_OWN_AI_BUILD_HOME");
    }

    use super::tool_result_cap_bytes;

    #[test]
    fn subagent_blocks_name_the_caps_and_the_workers() {
        let caps = super::subagents_block();
        assert!(caps.starts_with("[subagents]\n"));
        assert!(caps.contains("max_concurrent = 4\n"));
        assert!(caps.contains("limit_behavior = \"queue\"\n"));
        assert!(caps.contains("max_depth = 1\n"));
        assert!(super::subagent_models_block(true, false).contains("\"explore\" = \"device-worker\""));
        assert!(!super::subagent_models_block(false, false).contains("explore"));
        // The planner plans on the Planning slot; the helpers that change
        // files and run tests inherit the agent's model unless a model on
        // the person's own hardware is graded for hands-on work.
        for dw in [true, false] {
            let b = super::subagent_models_block(dw, false);
            assert!(b.contains("\"plan\" = \"planning\""));
            assert!(!b.contains("general-purpose"));
            let h = super::subagent_models_block(dw, true);
            assert!(h.starts_with(&b));
            assert!(h.contains("\"general-purpose\" = \"hands-worker\""));
        }
    }

    #[test]
    fn cap_scales_with_the_window_inside_the_bounds() {
        assert_eq!(tool_result_cap_bytes(16_384), 8_192);
        assert_eq!(tool_result_cap_bytes(24_576), 12_288);
        assert_eq!(tool_result_cap_bytes(32_768), 16_384);
        assert_eq!(tool_result_cap_bytes(131_072), 20_000);
        assert_eq!(tool_result_cap_bytes(4_096), 6_000);
        assert_eq!(tool_result_cap_bytes(1_000_000), 20_000);
    }
}

async fn write_line(state: &AgentBridgeState, value: &Value) -> Result<(), String> {
    let mut guard = state.child.lock().await;
    let child = guard.as_mut().ok_or("agent is not running")?;
    let mut line = value.to_string();
    line.push('\n');
    child
        .write(line.as_bytes())
        .map_err(|e| format!("failed to write to agent: {}", e))
}


/// The helper's notification that sets the open session's permission mode.
/// The method and field names are its wire protocol and must match byte for
/// byte. The underscore is ACP's extension prefix: without it the method is
/// silently not found (a notification's error goes nowhere). Unscoped on
/// purpose: a clientIdentifier is matched against an identity taken from the
/// environment, not our registered one, so a scoped notification matches no
/// session. This process runs exactly one session, so all of them is ours.
fn permission_mode_message(mode: &str) -> Value {
    let auto = mode == "auto";
    let approve_all = mode == "all";
    json!({
        "jsonrpc": "2.0",
        "method": "_x.ai/yolo_mode_changed",
        "params": {
            "yolo_mode": approve_all,
            "auto_mode": auto,
            "permission_mode": if auto { "auto" } else if approve_all { "always-approve" } else { "ask" }
        }
    })
}

/// A newer session start bumped the generation while this one waited: it
/// stands down and leaves the session to the newer start. Not an error -
/// the front end already shows the newer start's session.
fn superseded(state: &AgentBridgeState, my_gen: u64) -> bool {
    let now = state.generation.load(Ordering::SeqCst);
    if now != my_gen {
        log::info!("[agent] a newer session start took over while this one waited - standing down (start {my_gen}, now {now})");
        return true;
    }
    false
}

#[cfg(test)]
mod start_tests {
    #[test]
    fn a_start_stands_down_once_a_newer_one_bumped_the_generation() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let gen = AtomicU64::new(0);
        let a = gen.fetch_add(1, Ordering::SeqCst) + 1;
        assert_eq!(gen.load(Ordering::SeqCst), a, "alone: carries on");
        let b = gen.fetch_add(1, Ordering::SeqCst) + 1;
        assert_ne!(gen.load(Ordering::SeqCst), a, "the older start sees it was replaced");
        assert_eq!(gen.load(Ordering::SeqCst), b, "the newer start carries on");
    }
}

#[tauri::command]
pub async fn start_build_agent(
    app_handle: AppHandle,
    state: State<'_, AgentBridgeState>,
    binary: String,
    cwd: String,
    model: Option<String>,
    ai_model: Option<String>,
    eagerness: Option<String>,
    agent_key: Option<String>,
    ai_label: Option<String>,
    // Permission mode for THIS session: "ask" (default) | "auto" | "all".
    permission_mode: Option<String>,
    // MCP servers this AI carries (names from Add-ons > Tools); resolved
    // here and handed to the agent on session/new beside project memory.
    mcp_names: Option<Vec<String>>,
    // This AI's web switch (Edit AI > Web access): on unless turned off.
    web_access: Option<bool>,
    // Whether the session shrinks its own context as it fills (on unless
    // the person turned it off under the composer).
    auto_compact: Option<bool>,
    // The copy of the project this conversation works in (project_copies.rs).
    copy: Option<String>,
) -> Result<(), String> {
    // One agent at a time: replace any previous instance. Bumping the
    // generation FIRST makes the old process's reader stand down - its
    // termination event must not touch the new session's state.
    let my_gen = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    // From here on a switch the person makes replaces this one.
    *state.permission_mode.lock().await = permission_mode.unwrap_or_else(|| "ask".to_string());
    // A new session: nothing is held for it yet and its tools are not up.
    *state.ready_held.lock().await = None;
    state.tools_up.store(false, Ordering::SeqCst);
    if let Some(old) = state.child.lock().await.take() {
        let _ = old.kill();
    }
    *state.session_id.lock().await = None;

    // The app makes its own workspaces (a tools session's folder under its
    // data folder). A project's folder is the person's: it is opened where
    // it is, never made. A conversation from another of their computers
    // names a path on that computer, and making an empty folder there (or
    // failing with the system's error where it cannot be made) is wrong
    // both ways.
    if !std::path::Path::new(&cwd).is_dir() {
        if is_app_workspace(&app_handle, &cwd) {
            std::fs::create_dir_all(&cwd).map_err(|e| format!("The app could not make its working folder: {e}"))?;
        } else {
            return Err(format!("This project's folder is not on this computer: {cwd}"));
        }
    }

    let copy = match copy {
        Some(id) => Some(crate::project_copies::to_open(&app_handle, &id, &cwd)?),
        None => None,
    };
    // Where the helper works: the copy, else the folder itself.
    let work = copy.as_ref().map_or_else(|| cwd.clone(), |c| c.folder().to_string_lossy().into_owned());

    // Checks after edits ride on the agent's Stop hook - keep its files
    // current before the process reads them.
    if let Err(e) = crate::checks::install_check_hooks(&app_handle) {
        log::warn!("[checks] hook install failed: {e}");
    }
    state.asks_all.store(false, Ordering::SeqCst);
    if !is_app_workspace(&app_handle, &cwd) {
        *state.binary.lock().await = binary.clone();
        crate::project_setup::hand_over_check(&app_handle, &cwd, &work).await;
        // A helper that cannot hold "Always ask me before" asks about everything instead.
        match crate::project_setup::hand_over_asks(&app_handle, &binary, &cwd, copy.as_ref().map(|_| work.as_str())).await {
            Ok(brings) => crate::project_brings::before_session(&app_handle, &binary, &cwd, brings)
                .await
                .map_err(|e| format!("What this project brings along could not be looked at, so it was not opened: {e}"))?,
            Err(e) => {
                log::warn!("[projects] what to always ask about was not handed over, so this session asks every time: {e}");
                state.asks_all.store(true, Ordering::SeqCst);
                *state.permission_mode.lock().await = "ask".to_string();
            }
        }
    }
    // The model must exist in the agent's config catalog before the process
    // starts, or session/set_model has nothing to resolve.
    // A single tool result's inline cap for THIS session (bytes), sized to
    // the serving window - handed to the harness as its env tier.
    let mut tool_result_cap: Option<usize> = None;
    if let Some(slug) = &model {
        let home = helper_home(&app_handle)?;
        // context_window = the SERVING model's window per slot (an online
        // Sol session has a million-token window; a local one has the
        // loaded size - the agent's compaction must believe the truth).
        // A session that carries tools starts ~10k tokens deep: the tool
        // schemas ride in every call. A local model sized to 16k walls on
        // its first big tool result (seen live: Nemotron on an 8 GB card,
        // "request (17248 tokens) exceeds the available context size
        // (16384)", the harness's condensing never got its turn). Ask for
        // reading room BEFORE the window is written into the agent's
        // config: reload at the rung that holds it when the machine can
        // afford it; say so plainly when it cannot.
        let eag = eagerness.as_deref().unwrap_or("balanced");
        let (agent_ctx, plan_ctx, local_window) = match ai_model.as_deref() {
            Some(m) => {
                let (a, local) = crate::router::agent_serving_window(&app_handle, m, eag, false).await;
                let (p, _) = crate::router::agent_serving_window(&app_handle, m, eag, true).await;
                (a, p, local)
            }
            None => {
                let l = crate::llm::current_ctx_size() as u64;
                (l, l, true)
            }
        };
        // Every LOCALLY served session needs reading room (AGENT_ROOM). The
        // model that serves the turns is grown now when it is the loaded
        // one, else loaded now in the background. Say plainly when the
        // machine, or a pin, keeps it short. An online-routed AI is not
        // sized here (its window is the catalog's; 09-23 the "tight" hint
        // fired on a million-token session).
        let mut agent_ctx = agent_ctx;
        let mut plan_ctx = plan_ctx;
        // Project work set to the person's server: the session is told the
        // SERVER's window when that is the smaller one, so the harness
        // condenses at the right size there and the server is not refused
        // for holding less than this computer (09-24: a 128k local window
        // against a 32k server kept every turn here).
        if local_window && crate::router::project_pref(&app_handle, crate::router::Job::Lead) == crate::router::ServerPref::Server {
            if let Some(server_ctx) = crate::engine::external_ctx_cached(&app_handle) {
                if server_ctx < agent_ctx {
                    log::info!(
                        "[agent] project work is set to your server: the session is told its {}k window (this computer holds {}k)",
                        server_ctx / 1024,
                        agent_ctx / 1024
                    );
                    agent_ctx = server_ctx;
                    plan_ctx = plan_ctx.min(server_ctx);
                }
            }
        }
        if local_window {
            let serving = crate::router::local_agent_serving_model(&app_handle, ai_model.as_deref().unwrap_or("")).await;
            let loaded = app_handle.state::<crate::llm::LLMState>().first().current_model.lock().await.clone();
            // A model already at the room is left alone: `ensure_context`
            // adds its own reply margin to what it is asked for, so asking
            // for AGENT_ROOM of a model at exactly AGENT_ROOM meant "grow",
            // the next rung did not fit the card, and the failed load left
            // the model UNLOADED (09-25: "too big" in the header after a
            // session open). Below the room, ask for the room less that
            // margin, so the answer is the room itself.
            let held = crate::llm::current_ctx_size() as u64;
            if serving.is_some() && serving == loaded && held >= AGENT_ROOM {
                log::info!("[agent] session: '{}' already holds {}k - nothing to grow", loaded.as_deref().unwrap_or("?"), held / 1024);
            } else if serving.is_some() && serving == loaded {
                let room = crate::llm::ensure_context(
                    app_handle.clone(),
                    app_handle.state::<crate::llm::LLMState>(),
                    (AGENT_ROOM - 1024) as u32,
                    None,
                )
                .await;
                let short = match &room {
                    Ok(r) if r.grew => {
                        log::info!("[agent] session: context grown to {} for the session's own instructions and tools", r.ctx);
                        agent_ctx = r.ctx as u64;
                        None
                    }
                    Ok(r) if r.model.is_some() && (r.ctx as u64) < AGENT_ROOM => Some(r.ctx),
                    Ok(_) => None,
                    Err(e) => {
                        log::warn!("[agent] session: could not grow the context: {e}");
                        let have = crate::llm::current_ctx_size();
                        if (have as u64) < AGENT_ROOM { Some(have) } else { None }
                    }
                };
                if let Some(ctx) = short.filter(|c| !below_floor(*c as u64)) {
                    let pinned = room
                        .as_ref()
                        .ok()
                        .and_then(|r| r.model.as_deref())
                        .map(|m| crate::tuning::get(&app_handle, m).context.is_some())
                        .unwrap_or(false);
                    let text = if pinned {
                        format!(
                            "This model's context is set to {}k, which is tight for project work. In Offline Models > Performance, choose Auto or a bigger size.",
                            ctx / 1024
                        )
                    } else {
                        format!(
                            "This model has room for a {}k context on this computer, which is tight for project work. A smaller model may have room for more.",
                            ctx / 1024
                        )
                    };
                    log::warn!("[agent] session on a {ctx}-token window - tight{}", if pinned { " (set in Performance)" } else { "" });
                    let _ = app_handle.emit("agent-hint", json!({ "kind": "context-room", "sticky": true, "text": text }));
                }
            } else if let Some(s) = &serving {
                // Load it NOW, in the background, at the room a session needs:
                // the switch on the first turn cost 18 s of blank screen
                // (09-23), while the person is still typing the question.
                // The proxy waits for a load in flight (inference_server).
                log::info!("[agent] agent turns load '{s}' - loading it now at a {AGENT_ROOM}-token window");
                // The session is told the window the pre-load will GET, not
                // the loader's default sizing (10-15: told 8k, served 32k -
                // compaction tripping four times too early).
                if let Some(rung) = crate::llm::rung_for_window(&app_handle, s, AGENT_ROOM).await {
                    if rung > agent_ctx {
                        log::info!("[agent] session told {rung} tokens - the pre-load's window (was {agent_ctx})");
                        agent_ctx = rung;
                        plan_ctx = plan_ctx.max(rung.min(AGENT_ROOM / 2)).min(rung);
                    }
                }
                let app = app_handle.clone();
                let file = s.clone();
                tauri::async_runtime::spawn(async move {
                    crate::llm::hold_window_for_next_load(&app, &file, AGENT_ROOM).await;
                    crate::llm::SEAT_FLAGS[crate::llm::FIRST].force_gguf_next_load.store(true, Ordering::SeqCst);
                    let state = app.state::<crate::llm::LLMState>();
                    if let Err(e) = crate::llm::load_model(app.clone(), state, file.clone(), false, "agent-session".to_string()).await {
                        log::warn!("[agent] could not pre-load '{file}' for the session: {e} - the first turn loads it");
                    }
                });
            }
        }
        // Growing the context can wait out a model reload (30 s on a small
        // card). A newer start that ran meanwhile owns the session now: this
        // one stops here, before it rewrites the model entries or replaces
        // the live process under a turn already running there (10-19: "The
        // agent stopped before finishing" on the first question).
        if superseded(&state, my_gen) {
            return Ok(());
        }
        AGENT_WINDOW.store(if local_window { agent_ctx } else { 0 }, Ordering::SeqCst);
        let serving_now = if local_window {
            crate::router::local_agent_serving_model(&app_handle, ai_model.as_deref().unwrap_or("")).await
        } else {
            None
        };
        if let Ok(mut serving) = AGENT_SERVING.lock() {
            *serving = serving_now;
        }
        let device_workers = crate::router::device_subagents_enabled(&app_handle).await;
        // The web is this AI's own switch (Edit AI > Web access, on unless
        // turned off) - "offline only" is about which models answer, not
        // about reading a page. Pages are read by our own tool (the `web`
        // MCP server below) under its address rules; the harness's native
        // fetch stays off so nothing bypasses them. Search goes through
        // :11435 `/v1/responses`, gated there by the same switch.
        let web_allowed = web_access.unwrap_or(true);
        let offline_only = !ai_model
            .as_deref()
            .map(|m| m.starts_with("online:") || m == "auto:online-offline")
            .unwrap_or(false);
        // Hands-on helpers on the person's own hardware: only for a session
        // whose leader answers online. A leader on this computer already
        // does the work here, and a second local model would trade places
        // with it on every call.
        // Only an AI on Auto: an AI pinned to one online model is not
        // routed per call, so its helpers would never be placed.
        let auto_online = ai_model.as_deref() == Some("auto:online-offline");
        let hands_at_open = if offline_only || local_window || !auto_online {
            None
        } else {
            crate::router::hands_place_at_open(&app_handle).await
        };
        let hands_ctx = match &hands_at_open {
            Some(crate::router::HandsPlace::Device(file)) => {
                let loaded = app_handle.state::<crate::llm::LLMState>().first().current_model.lock().await.clone();
                let held = crate::llm::current_ctx_size() as u64;
                let rung = crate::llm::rung_for_window(&app_handle, file, AGENT_ROOM).await;
                if loaded.as_deref() == Some(file.as_str()) && held >= AGENT_ROOM {
                    Some(held)
                } else if rung.is_none() {
                    // This computer cannot hold a session's room for it: the
                    // helpers stay with the leader.
                    log::info!("[agent] '{file}' cannot hold a {AGENT_ROOM}-token window here - hands-on helpers stay with the leader");
                    None
                } else {
                    // Loaded now, in the background, at the room a session
                    // needs, so the first hands-on step does not wait for it.
                    let app = app_handle.clone();
                    let file = file.clone();
                    tauri::async_runtime::spawn(async move {
                        crate::llm::hold_window_for_next_load(&app, &file, AGENT_ROOM).await;
                        crate::llm::SEAT_FLAGS[crate::llm::FIRST].force_gguf_next_load.store(true, Ordering::SeqCst);
                        let state = app.state::<crate::llm::LLMState>();
                        if let Err(e) = crate::llm::load_model(app.clone(), state, file.clone(), false, "agent-session".to_string()).await {
                            log::warn!("[agent] could not pre-load '{file}' for hands-on helpers: {e} - the first step loads it");
                        }
                    });
                    rung
                }
            }
            Some(crate::router::HandsPlace::Server(_)) => Some(crate::engine::external_ctx_cached(&app_handle).unwrap_or(AGENT_ROOM)),
            None => None,
        };
        HANDS_WINDOW.store(hands_ctx.unwrap_or(0), Ordering::SeqCst);
        // The window a reading helper is told: the loaded model's, or with
        // nothing loaded here the server's when the server would take it
        // (never the 8k default of an empty engine).
        let worker_ctx = {
            let loaded = app_handle.state::<crate::llm::LLMState>().first().current_model.lock().await.is_some();
            let server = crate::router::worker_server_pick(&app_handle).and_then(|_| crate::engine::external_ctx_cached(&app_handle));
            match (loaded, server) {
                (false, Some(ctx)) => ctx.min(u32::MAX as u64) as u32,
                _ => crate::llm::current_ctx_size(),
            }
        };
        WORKER_WINDOW.store(worker_ctx as u64, Ordering::SeqCst);
        match hands_at_open.as_ref().filter(|_| hands_ctx.is_some()) {
            Some(crate::router::HandsPlace::Device(file)) => log::info!("[agent] hands-on helpers run on this computer ('{file}') when it can take them"),
            Some(crate::router::HandsPlace::Server(id)) => log::info!("[agent] hands-on helpers run on your server ('{id}') when it answers"),
            None => {}
        }
        // An offline-only AI whose coding pick is a small model: project
        // work is slow and weaker there (field, 2026-09-23: with online routing
        // "it worked much better"). One line on the turn, with the online
        // door under it - said once per session, never on our own faults.
        if local_window && offline_only {
            if let Some(s) = crate::router::local_agent_serving_model(&app_handle, ai_model.as_deref().unwrap_or("")).await {
                let grade = crate::model_caps::agent_caps(&s);
                if grade < 6 {
                    log::info!("[agent] small coder for an offline-only AI: '{s}' grades {grade} - the online door goes on the turn");
                    let _ = app_handle.emit("agent-hint", json!({
                        "kind": "small-coder",
                        "sticky": true,
                        "text": "Project work is slow and weaker on the small models this computer runs. A larger model marked \"Agentic\" on the Offline Models page does better, if this computer can hold one."
                    }));
                }
            }
        }
        log::info!(
            "[agent] model entries: agent ctx {} / planning ctx {} / device workers {} / hands workers {} / web {}",
            agent_ctx,
            plan_ctx,
            device_workers,
            hands_ctx.map(|c| format!("at {c}")).unwrap_or_else(|| "off".to_string()),
            if web_allowed { "on (this AI's switch, or a once-only consent)" } else { "off (this AI's switch)" }
        );
        ensure_agent_model_entry(&home, slug, agent_ctx, plan_ctx, device_workers, worker_ctx, hands_ctx, web_allowed)?;
        ensure_agent_permission_config(&home)?;
        ensure_agent_compact_config(&home, auto_compact.unwrap_or(true))?;
        tool_result_cap = Some(tool_result_cap_bytes(agent_ctx));
        log::info!(
            "[agent] tool results capped at {} bytes inline for a {}-token window",
            tool_result_cap.unwrap_or(0),
            agent_ctx
        );
    }
    let mode = state.permission_mode.lock().await.clone();
    log::info!(
        "[agent] permissions for this session: {}",
        match mode.as_str() {
            "auto" => "auto (ordinary project work runs unasked)",
            "all" => "approve everything (nothing asks; all recorded)",
            _ => "ask",
        }
    );

    // An Offline Only AI gets no search tool at all: a search is answered
    // by an online model (router::model_may_search). Page reading stays.
    let disallowed = if crate::router::model_may_search(ai_model.as_deref().unwrap_or("")) {
        DROPPED_TOOLS.to_string()
    } else {
        format!("{DROPPED_TOOLS},web_search")
    };
    let mut command = crate::webview_env::strip_shell(app_handle.shell().command(&binary))
        .args(["--disallowed-tools", &disallowed, "agent", "stdio"])
        // The helper reads its settings where the app wrote them.
        .env(HELPER_HOME_VAR, helper_home(&app_handle)?)
        // git run from there starts no program a folder's own settings name.
        .envs([("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "core.fsmonitor"), ("GIT_CONFIG_VALUE_0", "false")])
        .current_dir(std::path::PathBuf::from(&work));
    if copy.is_some() {
        command = command.env(COPY_OF_VAR, &cwd);
    }
    if let Some(cap) = tool_result_cap {
        // The harness's env tier for its MCP inline cap (above the user
        // config file, below a repo's own requirements) - per session, so
        // a 16k local window and a million-token online one each get a
        // cap that fits.
        command = command.env("GROK_MAX_MCP_OUTPUT_BYTES", cap.to_string());
    }
    if superseded(&state, my_gen) {
        return Ok(());
    }
    let (mut rx, child) = command
        .spawn()
        .map_err(|e| format!("failed to start agent: {}", e))?;

    *state.child.lock().await = Some(child);
    *state.started_at.lock().unwrap() = Some(std::time::Instant::now());
    *state.folder.lock().await = Some(cwd.clone());
    *state.copy.lock().await = copy;
    crate::project_copies::tidy_soon(&app_handle);
    if !is_app_workspace(&app_handle, &cwd) {
        crate::project_setup::keep_asks_current(&app_handle, &cwd);
    }
    state.next_id.store(4, Ordering::SeqCst); // 1..=3 = handshake requests
    {
        // A fresh gate per session; the old session's allow-set goes with it.
        let mut g = state.gate_id.lock().await;
        crate::web_gate::forget(&g);
        *g = format!("gate-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    }

    let workspace = cwd.clone();
    let session_model = model.clone();
    let memory_identity = (
        agent_key.clone().unwrap_or_default(),
        ai_label.clone().unwrap_or_default(),
    );
    // The page reader joins the session only with the web allowed: the AI's
    // switch, or the person's once-only consent carried in web_access.
    let session_web = web_access.unwrap_or(true);
    let (session_mcp, skipped_tools) = crate::mcp::acp_entries_checked(&app_handle, &mcp_names.unwrap_or_default());
    for t in &skipped_tools {
        let text = format!("{} is not available in this session - {}. Open Add-ons > Tools to fix it.", t.name, t.reason);
        let _ = app_handle.emit("agent-hint", json!({ "kind": format!("tool-skipped-{}", t.name), "sticky": true, "text": text }));
    }
    if !session_mcp.is_empty() {
        log::info!(
            "[agent] MCP servers for this session: {}",
            session_mcp.iter().filter_map(|v| v["name"].as_str()).map(crate::mcp::name_for_the_log).collect::<Vec<_>>().join(", ")
        );
    }
    let reader_app = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        let mut exit_code: Option<i32> = None;
        while let Some(event) = rx.recv().await {
            let bridge = reader_app.state::<AgentBridgeState>();
            let stale = bridge.generation.load(Ordering::SeqCst) != my_gen;
            match event {
                CommandEvent::Stdout(line) => {
                    if stale {
                        continue;
                    }
                    let text = String::from_utf8_lossy(&line);
                    let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    handle_agent_message(&reader_app, &workspace, &session_model, &memory_identity, &session_mcp, session_web, msg).await;
                }
                CommandEvent::Stderr(line) => {
                    if !stale {
                        let _ = reader_app
                            .emit("agent-log", String::from_utf8_lossy(&line).trim_end());
                    }
                }
                CommandEvent::Terminated(payload) => {
                    exit_code = payload.code;
                    break;
                }
                _ => {}
            }
        }
        // A superseded process dying is nobody's news: only the CURRENT
        // generation may clear state and report an exit.
        let bridge = reader_app.state::<AgentBridgeState>();
        if bridge.generation.load(Ordering::SeqCst) == my_gen {
            *bridge.child.lock().await = None;
            *bridge.session_id.lock().await = None;
            crate::web_gate::forget(&bridge.gate_id.lock().await);
            // Keep `folder` - a crashed agent leaves the workspace open in
            // "stopped" state rather than silently closing it.
            let _ = reader_app.emit("agent-exit", json!({ "code": exit_code }));
        }
    });

    write_line(
        &state,
        &json!({
            "jsonrpc": "2.0",
            "id": INIT_ID,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientInfo": {
                    "name": CLIENT_IDENTIFIER,
                    "title": "Your Own AI",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "clientCapabilities": client_capabilities(),
                "_meta": { "clientIdentifier": CLIENT_IDENTIFIER }
            }
        }),
    )
    .await
}

/// What the app tells the helper it can take.
fn client_capabilities() -> Value {
    json!({
        "fs": { "readTextFile": false, "writeTextFile": false },
        "terminal": false,
        "_meta": {
            // The agent's hunk tracker keeps every file it writes against a
            // baseline (git HEAD or the content before its first write - no
            // git needed), attributed to the prompt that made the change.
            // That is what "Undo this turn" rejects.
            "x.ai/hunkTracker": { "mode": "agent_only" },
            // The prompt sent back with the number the helper gave the turn.
            // Undo and Review need that number, and it is only sent when
            // asked for.
            "x.ai/userMessageEcho": true
        }
    })
}

/// The address a page-reader call asks for, wherever the model put it.
fn reader_url_of(msg: &Value) -> Option<String> {
    [
        "/params/toolCall/rawInput/url",
        "/params/toolCall/rawInput/tool_input/url",
        "/params/toolCall/rawInput/input/url",
        "/params/toolCall/rawInput/arguments/url",
    ]
    .iter()
    .find_map(|p| msg.pointer(p).and_then(Value::as_str))
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
}

async fn handle_agent_message(
    app: &AppHandle,
    workspace: &str,
    session_model: &Option<String>,
    memory_identity: &(String, String),
    extra_mcp: &[Value],
    session_web: bool,
    msg: Value,
) {
    let state = app.state::<AgentBridgeState>();
    let method = msg.get("method").and_then(Value::as_str);
    let id = msg.get("id").and_then(Value::as_u64);

    match (method, id) {
        // A request FROM the agent that needs a user decision.
        (Some("session/request_permission"), Some(req_id)) => {
            // Reading the project's own memory is not something to ask the
            // user about - no other coding agent asks before checking its
            // notes, and the answer is always yes. The harness classifies
            // every `use_tool` dispatch as mutating, so it asks; answer the
            // read-only memory tool ourselves and never show a card. Writes
            // (remember_for_project, remember) still ask - the note is shown on
            // the card, with what it would replace.
            // The dispatched tool's name: at the top of the raw input, or - as
            // some models shape the call - inside its tool_input.
            let tool_name = msg
                .pointer("/params/toolCall/rawInput/tool_name")
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty())
                .or_else(|| msg.pointer("/params/toolCall/rawInput/tool_input/tool_name").and_then(Value::as_str))
                .unwrap_or("");
            // Reading a public web page through the app's own reader is a read
            // as well: the address rules refuse anything local, the rail shows
            // "Read example.com", and a card for every page would make the
            // reader useless. (Open question in the plan: an address the person
            // did not give could carry data out - gate those later.)
            let read_only_own_tool = tool_name == "project-memory__read_project_memory"
                || tool_name == "project-memory__read_memory"
                || tool_name == "page-reader__read_web_page";
            // The exfiltration gate (decided 10-15): a page read goes without a
            // card only for an address the person gave or on a site a read page
            // linked to (web_gate); any other address is the person's call.
            let reader_url = if tool_name == "page-reader__read_web_page" { reader_url_of(&msg) } else { None };
            let outside = match &reader_url {
                Some(u) => !crate::web_gate::allowed(&state.gate_id.lock().await, u),
                None => false,
            };
            if let (true, Some(u)) = (outside, &reader_url) {
                log::info!(
                    "[web] gate: not an address the person gave or a page already read - the person decides"
                );
            }
            if read_only_own_tool && !outside {
                let allow = msg
                    .pointer("/params/options")
                    .and_then(Value::as_array)
                    .and_then(|opts| {
                        opts.iter()
                            .find(|o| o.get("kind").and_then(Value::as_str) == Some("allow_once"))
                            .or_else(|| opts.iter().find(|o| {
                                o.get("kind").and_then(Value::as_str).map_or(false, |k| k.starts_with("allow"))
                            }))
                    })
                    .and_then(|o| o.get("optionId").and_then(Value::as_str))
                    .map(str::to_string);
                if let Some(opt) = allow {
                    log::info!("[agent] auto-allowed {}", if tool_name.starts_with("page-reader") { "a page read" } else { "read of the project's memory" });
                    // The grant the app made on the user's behalf belongs in
                    // the same audit record as the ones they answered - the
                    // UI logs it as an already-answered permission item.
                    let _ = app.emit(
                        "agent-permission-auto",
                        &json!({
                            "id": req_id,
                            "params": msg.get("params").cloned().unwrap_or(Value::Null),
                            "optionId": opt,
                        }),
                    );
                    let _ = write_line(
                        &state,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": { "outcome": { "outcome": "selected", "optionId": opt } }
                        }),
                    )
                    .await;
                    return;
                }
            }
            // A download from one site (download_grant reads the command,
            // strictly). On a site the person allowed for this project it is
            // answered for them, once, and shown in the record; otherwise the
            // card can offer to keep the site.
            // One the person always wants to be asked about is theirs to answer.
            let listed = msg.pointer("/params/_meta/flowsta~1askedFirst").is_some();
            let download = msg
                .pointer("/params/toolCall/rawInput/command")
                .and_then(Value::as_str)
                .filter(|_| !listed)
                .and_then(crate::download_grant::download_host)
                .zip(once_option(&msg));
            if let Some((host, opt)) = &download {
                let folder = state.folder.lock().await.clone();
                let kept = match (&folder, crate::profile::root(app)) {
                    (Some(f), Ok(dir)) => crate::download_grant::allowed(&dir, f, host),
                    _ => false,
                };
                if kept {
                    log::info!("[agent] auto-allowed a download: the person allowed this site for the project");
                    let _ = app.emit(
                        "agent-permission-auto",
                        &json!({
                            "id": req_id,
                            "params": msg.get("params").cloned().unwrap_or(Value::Null),
                            "optionId": opt,
                            "downloadHost": host,
                        }),
                    );
                    let _ = write_line(
                        &state,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": { "outcome": { "outcome": "selected", "optionId": opt } }
                        }),
                    )
                    .await;
                    return;
                }
                let mut asks = state.download_asks.lock().await;
                // Asks that were never answered (a stopped turn) do not pile up.
                if asks.len() > 64 {
                    asks.clear();
                }
                asks.insert(req_id, (host.clone(), opt.clone()));
            }
            // Never the title: it is the command or the file, and the log goes
            // into the diagnostic report.
            log::info!(
                "[agent] permission asked: tool {:?}, kind {:?}",
                tool_name,
                msg.pointer("/params/toolCall/kind").and_then(Value::as_str).unwrap_or("")
            );
            // The card and the tray row name the address when the gate asked.
            let shown = match (outside, &reader_url) {
                (true, Some(u)) => {
                    let mut m = msg.clone();
                    if let Some(t) = m.pointer_mut("/params/toolCall/title") {
                        *t = json!(format!("Read {u}"));
                    }
                    m
                }
                _ => msg.clone(),
            };
            let shown = match (&download, shown) {
                (Some((host, _)), Value::Object(mut m)) => {
                    m.insert("downloadHost".to_string(), json!(host));
                    Value::Object(m)
                }
                (_, m) => m,
            };
            let _ = app.emit("agent-permission", &shown);
        }
        // Every permission decision the harness made this session - auto-
        // approved, policy-allowed, prompted, denied - for the user's record.
        (Some("flowsta/permission_decided"), None) => {
            let _ = app.emit("agent-permission-decided", msg.get("params").cloned().unwrap_or(Value::Null));
        }
        (Some("_x.ai/mcp_initialized"), None) | (Some("x.ai/mcp_initialized"), None) => {
            tools_are_up(app, msg.get("params")).await;
            let _ = app.emit("agent-update", &msg);
        }
        // Notifications: session updates and agent housekeeping.
        (Some(_), None) => {
            if let Some(line) = compaction_log_line(&msg) {
                log::info!("[agent] {line}");
            }
            if msg.pointer("/params/update/sessionUpdate").and_then(Value::as_str) == Some("auto_compact_completed") {
                crate::project_told::session_condensed();
            }
            crate::checks::note_step(app, &msg);
            let _ = app.emit("agent-update", &msg);
        }
        // Responses to our own requests.
        (None, Some(INIT_ID)) => {
            // The project-memory MCP server: the agent saves durable notes
            // the moment it learns them (remember_for_project) and can read
            // what's already known. Served by our own :11435; the headers
            // carry the project + the writing AI's identity.
            let mut mcp_servers = if memory_identity.0.is_empty() {
                json!([])
            } else {
                json!([{
                    "type": "http",
                    "name": "project-memory",
                    "url": format!("http://127.0.0.1:{}/mcp", crate::ports::inference()),
                    "headers": [
                        { "name": "x-project", "value": workspace },
                        { "name": "x-agent-key", "value": memory_identity.0 },
                        { "name": "x-agent-label", "value": memory_identity.1 }
                    ]
                }])
            };
            // Reading web pages: our own tool, on this computer, under the
            // address rules (web_fetch.rs). The server joins the session only
            // when the web is allowed for it (the AI's switch, or a once-only
            // consent) - a tools session has no agent key, so the per-call
            // gate cannot tell the AI's switch and would let the read through.
            if !session_web {
                log::info!("[agent] no page reader for this session: web is off for this AI");
            }
            if let Some(arr) = mcp_servers.as_array_mut().filter(|_| session_web) {
                // Only headers with a value: a tools session has no memory
                // identity, and an empty header value is not a header.
                let mut headers = Vec::new();
                if !memory_identity.0.is_empty() {
                    headers.push(json!({ "name": "x-agent-key", "value": memory_identity.0 }));
                }
                if !memory_identity.1.is_empty() {
                    headers.push(json!({ "name": "x-agent-label", "value": memory_identity.1 }));
                }
                headers.push(json!({ "name": "x-yoai-gate", "value": state.gate_id.lock().await.clone() }));
                // "page-reader", not "web": the harness has native tools of
                // kind web, and a server of that name never received its
                // tool calls (10-14) while initialize and tools/list did.
                arr.push(json!({
                    "type": "http",
                    "name": "page-reader",
                    "url": format!("http://127.0.0.1:{}/mcp/page-reader", crate::ports::inference()),
                    "headers": headers
                }));
            }
            // The AI's own tools (Add-ons > Tools) ride beside project memory.
            if let Some(arr) = mcp_servers.as_array_mut() {
                arr.extend(extra_mcp.iter().cloned());
            }
            log::info!("[agent] initialized in {}ms - creating session", startup_ms(app));
            let auto_mode = state.permission_mode.lock().await.as_str() == "auto";
            let work = state.copy_folder().await.unwrap_or_else(|| workspace.to_string());
            let request = json!({
                "jsonrpc": "2.0",
                "id": SESSION_NEW_ID,
                "method": "session/new",
                "params": {
                    "cwd": work,
                    "mcpServers": mcp_servers,
                    // autoMode = this session's permission mode. The harness
                    // reads it on session/new; false is explicit so a config
                    // default can never turn Auto on behind the user's back.
                    // The mode is sent again right after session/new (below),
                    // which is also how "approve everything" arrives.
                    // A page read is bounded on our side (fetch 20 s, helper
                    // 120 s); the harness's default per-call timeout is 100
                    // minutes, so give this server its own.
                    "_meta": { "clientIdentifier": CLIENT_IDENTIFIER, "autoMode": auto_mode, "mcpConfig": { "page-reader": { "toolTimeoutMs": 180000 } } }
                }
            });
            let _ = write_line(&state, &request).await;
            // A helper that never answers: the page would wait without end
            // and say nothing. After the limit, say so.
            let waiting_app = app.clone();
            let asked_by = state.generation.load(Ordering::SeqCst);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(SESSION_START_LIMIT_SECS)).await;
                let bridge = waiting_app.state::<AgentBridgeState>();
                let same_helper = bridge.generation.load(Ordering::SeqCst) == asked_by;
                let has_session = bridge.session_id.lock().await.is_some();
                let running = bridge.child.lock().await.is_some();
                if session_start_is_overdue(same_helper, running, has_session) {
                    let reason = format!("The project helper did not answer within {SESSION_START_LIMIT_SECS} seconds.");
                    log::warn!("[agent] no session after {SESSION_START_LIMIT_SECS} s: the helper has not answered session/new");
                    let _ = waiting_app.emit("agent-start-failed", json!({ "reason": reason }));
                }
            });
        }
        (None, Some(SESSION_NEW_ID)) => {
            let session_id = msg
                .pointer("/result/sessionId")
                .and_then(Value::as_str)
                .map(str::to_string);
            match session_id {
                Some(sid) => {
                    log::info!("[agent] session created in {}ms", startup_ms(app));
                    note_project_files(app, &state).await;
                    {
                        // The mode as it is now, not as it was when the
                        // project was opened: a switch made while it opened
                        // reached no session. The lock is held over both
                        // writes so a switch made now comes after this one.
                        let mode = state.permission_mode.lock().await;
                        *state.session_id.lock().await = Some(sid.clone());
                        let _ = write_line(&state, &permission_mode_message(&mode)).await;
                    }
                    if let Some(model) = session_model {
                        // Select the conversation's AI; agent-ready follows
                        // the set_model response so the first prompt can't
                        // race onto the config-default model.
                        let request = json!({
                            "jsonrpc": "2.0",
                            "id": SET_MODEL_ID,
                            "method": "session/set_model",
                            "params": { "sessionId": sid, "modelId": model }
                        });
                        let _ = write_line(&state, &request).await;
                    } else {
                        announce_ready(app, sid.to_string(), !extra_mcp.is_empty()).await;
                    }
                }
                None => {
                    // The helper refused: said in the log and to the page,
                    // which otherwise waits on a session that will not come.
                    let reason = session_refused_text(&msg);
                    log::warn!("[agent] session/new refused: {reason}");
                    let _ = app.emit("agent-log", format!("session/new failed: {}", msg));
                    let _ = app.emit("agent-start-failed", json!({ "reason": reason }));
                }
            }
        }
        (None, Some(SET_MODEL_ID)) => {
            // Soft-fail: an unknown model id keeps the agent's default model
            // rather than killing the session - but say so loudly.
            if let Some(err) = msg.get("error") {
                let _ = app.emit(
                    "agent-log",
                    format!(
                        "couldn't set model {:?}: {} - running on the agent's default model",
                        session_model, err
                    ),
                );
            }
            let sid = state.session_id.lock().await.clone();
            if let Some(sid) = sid {
                announce_ready(app, sid, !extra_mcp.is_empty()).await;
            }
        }
        // Prompt-turn completions (and any other response to our requests).
        (None, Some(rid)) => {
            if let Some(tx) = state.pending.lock().await.remove(&rid) {
                let _ = tx.send(msg);
                return;
            }
            let _ = app.emit("agent-turn", &msg);
        }
        // Other agent-side requests (fs/terminal are disabled, so none are
        // expected) - refuse politely so the agent never hangs on us.
        (Some(_), Some(req_id)) => {
            let refusal = json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": { "code": -32601, "message": "not supported by this client" }
            });
            let _ = write_line(&state, &refusal).await;
        }
        (None, None) => {}
    }
}

/// Remember what the helper read of the project's instruction files as its
/// session started. A tools-in-chat session has no project.
async fn note_project_files(app: &AppHandle, state: &AgentBridgeState) {
    let folder = state.folder.lock().await.clone();
    let tools = crate::profile::root(app).map(|d| d.join("tool-sessions"));
    let folder = folder.filter(|f| !tools.is_ok_and(|t| std::path::Path::new(f).starts_with(t)));
    let project = folder.clone();
    let copy = state.copy.lock().await.as_ref().map(|c| c.folder());
    let _ = tauri::async_runtime::spawn_blocking(move || {
        crate::project_turn::session_began(copy.as_deref().or(folder.as_deref().map(std::path::Path::new)));
        crate::project_told::session_began(folder.as_deref(), copy.as_deref())
    })
    .await;
    if let Some(folder) = project {
        tauri::async_runtime::spawn(crate::project_setup::note_name(app.clone(), folder.clone()));
        tauri::async_runtime::spawn(crate::project_seen::share(app.clone(), folder));
    }
}

#[tauri::command]
pub async fn send_agent_prompt(
    app: AppHandle,
    state: State<'_, AgentBridgeState>,
    text: String,
    question: Option<String>,
    conversation: Option<String>,
) -> Result<u64, String> {
    // Which part of the prompt the person typed: memory searches for that.
    crate::memory_session::note_typed(question);
    // And the conversation the turn is recorded in: its own turns are not
    // "earlier" to it.
    crate::memory_session::note_conversation(conversation);
    let session_id = state
        .session_id
        .lock()
        .await
        .clone()
        .ok_or("agent session is not ready")?;
        log::info!("[agent] prompt: {} chars for session {}", text.chars().count(), session_id);
    {
        // Addresses in the person's words may be read without asking (web_gate).
        let found = crate::web_gate::addresses_in_text(&text);
        if !found.is_empty() {
            let n = crate::web_gate::allow(&state.gate_id.lock().await, found);
            log::info!("[web] gate: the session may read {n} site(s) from the person's words");
        }
    }
    crate::checks::turn_began(&app);
    crate::project_turn::turn_began().await;
    // Project instructions changed since this session was told of them, and
    // an undo it does not know of, go in front; a command for the helper itself goes alone.
    let news = if text.trim() == "/compact" { None } else { tauri::async_runtime::spawn_blocking(crate::project_told::news).await.ok().flatten() };
    let text = match news.as_ref().and_then(|n| n.note.as_ref().map(|note| (note, n.about))) {
        Some((note, about)) => {
            log::info!("[agent] {about}: {} chars go with this prompt", note.chars().count());
            format!("{note}{text}")
        }
        None => text,
    };
    let id = state.next_id.fetch_add(1, Ordering::SeqCst);
    write_line(
        &state,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "session/prompt",
            "params": {
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": text }]
            }
        }),
    )
    .await?;
    if let Some(news) = news {
        crate::project_told::told(news);
    }
    Ok(id)
}

/// Send one of our own requests to the agent and wait for its response
/// (extension methods carry the `_` prefix the protocol layer strips).
async fn request_reply(
    state: &AgentBridgeState,
    method: &str,
    params: Value,
    timeout: std::time::Duration,
) -> Result<Value, String> {
    let id = state.next_id.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = tokio::sync::oneshot::channel();
    state.pending.lock().await.insert(id, tx);
    if let Err(e) = write_line(state, &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).await {
        state.pending.lock().await.remove(&id);
        return Err(e);
    }
    match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(msg)) => Ok(msg),
        Ok(Err(_)) => Err("the agent went away before answering".into()),
        Err(_) => {
            state.pending.lock().await.remove(&id);
            Err("the agent did not answer in time".into())
        }
    }
}

/// Say something to the agent WHILE it is working. The agent takes it in at
/// its next safe point in the running turn (between steps), framed as "the
/// user sent a message while you were working" - the turn is not cancelled.
/// If no turn is running by the time it arrives, the agent runs it as a turn
/// of its own. Errors when the installed agent has no such method (the
/// caller then holds the message until the turn ends).
#[tauri::command]
pub async fn agent_interject(state: State<'_, AgentBridgeState>, text: String) -> Result<(), String> {
    let session_id = state.session_id.lock().await.clone().ok_or("agent session is not ready")?;
    let interjection_id = format!("yoai-{}", state.next_id.load(Ordering::SeqCst));
    let reply = request_reply(
        &state,
        "_x.ai/interject",
        json!({ "sessionId": session_id, "text": text, "interjectionId": interjection_id }),
        std::time::Duration::from_secs(15),
    )
    .await?;
    if let Some(why) = refused(&reply) {
        log::warn!("[agent] interjection not taken: {why}");
        return Err(format!("interjection not taken: {why}"));
    }
    log::info!("[agent] interjection delivered into the running turn ({} chars)", text.chars().count());
    Ok(())
}

/// Stop a background task or a helper the agent started - the rail's Stop
/// on a still-running row. A task: `x.ai/task/kill` (the harness ends it,
/// reports it as explicitly killed, and the AI hears so when it next
/// waits on it). A helper: `x.ai/subagent/cancel`.
#[tauri::command]
pub async fn agent_stop_task(state: State<'_, AgentBridgeState>, task_id: String, helper: bool) -> Result<(), String> {
    let session_id = state.session_id.lock().await.clone().ok_or("agent session is not ready")?;
    let (method, params) = if helper {
        ("_x.ai/subagent/cancel", json!({ "subagentId": task_id }))
    } else {
        ("_x.ai/task/kill", json!({ "sessionId": session_id, "taskId": task_id, "source": "clientUi" }))
    };
    let reply = request_reply(&state, method, params, std::time::Duration::from_secs(15)).await?;
    if let Some(why) = refused(&reply) {
        log::warn!("[agent] stop {} {task_id}: {why}", if helper { "helper" } else { "task" });
        return Err(format!("could not stop it: {why}"));
    }
    log::info!("[agent] stopped {} {task_id}", if helper { "helper" } else { "task" });
    Ok(())
}

/// Undo every file change the agent made in one turn (`prompt_index` as
/// the agent numbers prompts, from 0): edits reverted, created files
/// removed, deleted files restored - the hunk tracker's per-turn reject.
/// Returns how many hunks were reverted.
#[tauri::command]
pub async fn agent_undo_turn(state: State<'_, AgentBridgeState>, prompt_index: u64) -> Result<u64, String> {
    let session_id = state.session_id.lock().await.clone().ok_or("agent session is not ready")?;
    let reply = request_reply(
        &state,
        "_x.ai/hunk-tracker/turn-action",
        json!({ "sessionId": session_id, "promptIndex": prompt_index, "action": "reject" }),
        std::time::Duration::from_secs(30),
    )
    .await?;
    let n = undone_from_reply(&reply).map_err(|e| {
        log::warn!("[agent] undo turn {prompt_index} failed: {e}");
        "These changes could not be undone.".to_string()
    })?;
    log::info!("[agent] undo turn {prompt_index}: {n} change(s) reverted");
    if n > 0 {
        crate::project_told::undone([]);
    }
    Ok(n)
}

/// Why the helper refused, when it did: an error of the call itself, or
/// one inside its answer.
fn refused(reply: &Value) -> Option<String> {
    let err = reply.get("error").filter(|e| !e.is_null()).or_else(|| reply.pointer("/result/error").filter(|e| !e.is_null()))?;
    Some(err.as_str().or_else(|| err.get("message").and_then(Value::as_str)).unwrap_or("no reason given").to_string())
}

/// How many changes the helper put back. Its answer stands one level
/// deeper, next to an error of its own (older ones answered without that).
fn undone_from_reply(reply: &Value) -> Result<u64, String> {
    if let Some(why) = refused(reply) {
        return Err(why);
    }
    let outer = reply.get("result").ok_or("no answer")?;
    let answer = outer.get("result").filter(|r| r.is_object()).unwrap_or(outer);
    if answer.get("success").and_then(Value::as_bool) != Some(true) {
        return Err(answer.get("error").and_then(Value::as_str).unwrap_or("it was not done").to_string());
    }
    Ok(answer.get("affectedCount").and_then(Value::as_u64).unwrap_or(0))
}

/// Every change the AI made in this session that still stands, with the
/// prompt it belongs to, as the helper tells it.
pub async fn changes_of_session(state: &AgentBridgeState) -> Result<Value, String> {
    let session_id = state.session_id.lock().await.clone().ok_or("The project session that made these changes is not open any more.")?;
    let reply = request_reply(state, "_x.ai/hunk-tracker/get-hunks", json!({ "sessionId": session_id, "source": "agent" }), std::time::Duration::from_secs(30)).await?;
    if let Some(why) = refused(&reply) {
        log::warn!("[agent] the session's changes could not be read: {why}");
        return Err("The changes of this turn could not be read.".into());
    }
    Ok(reply.get("result").cloned().unwrap_or(Value::Null))
}

/// Cancel the in-flight prompt turn (ACP `session/cancel` notification).
/// The agent stops its work and still ends the turn with a response whose
/// stopReason is `cancelled` - the frontend keeps listening for it.
#[tauri::command]
pub async fn cancel_agent_turn(state: State<'_, AgentBridgeState>) -> Result<(), String> {
    let session_id = state
        .session_id
        .lock()
        .await
        .clone()
        .ok_or("agent session is not ready")?;
    write_line(
        &state,
        &json!({
            "jsonrpc": "2.0",
            "method": "session/cancel",
            "params": { "sessionId": session_id }
        }),
    )
    .await
}

/// The option that allows this one action and nothing wider: kind
/// `allow_once`, and never the helper's "approve everything from now on"
/// row, which carries that kind too.
fn once_option(msg: &Value) -> Option<String> {
    msg.pointer("/params/options")?
        .as_array()?
        .iter()
        .find(|o| {
            o.get("kind").and_then(Value::as_str) == Some("allow_once")
                && o.get("optionId").and_then(Value::as_str).is_some_and(|id| id != "enable-always-approve")
        })?
        .get("optionId")?
        .as_str()
        .map(str::to_string)
}

/// The sites downloads are allowed from without asking, in the open project.
#[tauri::command]
pub async fn download_sites(app_handle: AppHandle, state: State<'_, AgentBridgeState>) -> Result<Vec<String>, String> {
    let Some(folder) = state.folder.lock().await.clone() else { return Ok(Vec::new()) };
    Ok(crate::download_grant::sites(&crate::profile::root(&app_handle)?, &folder))
}

/// Ask again before downloads from this site, in the open project.
#[tauri::command]
pub async fn forget_download_site(app_handle: AppHandle, state: State<'_, AgentBridgeState>, host: String) -> Result<Vec<String>, String> {
    let Some(folder) = state.folder.lock().await.clone() else { return Ok(Vec::new()) };
    let dir = crate::profile::root(&app_handle)?;
    crate::download_grant::forget(&dir, &folder, &host)?;
    log::info!("[agent] downloads from a site are asked about again in this project");
    Ok(crate::download_grant::sites(&dir, &folder))
}

#[tauri::command]
pub async fn respond_agent_permission(
    app_handle: AppHandle,
    state: State<'_, AgentBridgeState>,
    request_id: u64,
    option_id: Option<String>,
    remember_site: Option<bool>,
) -> Result<(), String> {
    // "Don't ask again for downloads from <site>": kept only for the site
    // this app read out of the command when it was asked, and only with the
    // answer that allows this one download.
    let asked = state.download_asks.lock().await.remove(&request_id);
    if let (Some(true), Some((host, once)), Some(chosen)) = (remember_site, asked, &option_id) {
        if *chosen == once {
            if let Some(folder) = state.folder.lock().await.clone() {
                match crate::download_grant::allow(&crate::profile::root(&app_handle)?, &folder, &host) {
                    Ok(()) => log::info!("[agent] downloads from a site are allowed without asking in this project"),
                    Err(e) => log::warn!("[agent] the site could not be kept: {e}"),
                }
            }
        }
    }
    let outcome = match option_id {
        Some(opt) => json!({ "outcome": "selected", "optionId": opt }),
        None => json!({ "outcome": "cancelled" }),
    };
    write_line(
        &state,
        &json!({
            "jsonrpc": "2.0",
            "id": request_id,
            "result": { "outcome": outcome }
        }),
    )
    .await
}

/// Switch the OPEN session's permission mode without a restart:
/// "ask" | "auto" | "all". Applied by the harness from the next action on
/// (a card already showing keeps its answer).
#[tauri::command]
pub async fn set_agent_permission_mode(
    state: State<'_, AgentBridgeState>,
    mode: String,
) -> Result<(), String> {
    log::info!("[agent] permissions switched to {}", mode);
    switch_permission_mode(&state, &mode).await
}

async fn switch_permission_mode(state: &AgentBridgeState, mode: &str) -> Result<(), String> {
    if mode != "ask" && state.asks_all.load(Ordering::SeqCst) {
        return Err("This session asks about everything, because what this project always asks about could not be handed over. Close the project and open it again.".into());
    }
    let mut chosen = state.permission_mode.lock().await;
    *chosen = mode.to_string();
    if state.session_id.lock().await.is_none() {
        // Still opening: applied when the session is created.
        return Ok(());
    }
    write_line(state, &permission_mode_message(mode)).await
}

#[tauri::command]
pub async fn stop_build_agent(app: AppHandle, state: State<'_, AgentBridgeState>) -> Result<(), String> {
    crate::checks::taken_back(&app);
    *state.session_id.lock().await = None;
    AGENT_WINDOW.store(0, Ordering::SeqCst);
    if let Ok(mut serving) = AGENT_SERVING.lock() {
        *serving = None;
    }
    *state.folder.lock().await = None;
    *state.copy.lock().await = None;
    crate::project_turn::session_began(None);
    crate::project_copies::tidy_soon(&app);
    // The workspace is the override's scope - closing it ends the session
    // pick a user accepted from an overload offer.
    crate::router::clear_agent_online_override();
    if let Some(child) = state.child.lock().await.take() {
        child.kill().map_err(|e| format!("failed to stop agent: {}", e))?;
    }
    Ok(())
}

/// Percent-encode a path the way the agent names its session directories
/// (everything except unreserved characters - observed on disk:
/// "%2Fhome%2Fsolar%2FDocuments%2FThe%20NOW%20Times%2F..").
fn session_dir_encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len() * 3);
    for b in path.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Live tails of background-task logs. The agent streams each backgrounded
/// command's (and subagent's) output to
/// `~/.your-own-ai-build/sessions/<cwd>/<session>/terminal/call_<id>.log`
/// while the rail shows an opaque row - this reads the tails so the UI can
/// show the work as it happens. Returns only ids whose log exists.
#[tauri::command]
pub async fn read_agent_task_logs(
    app_handle: AppHandle,
    state: State<'_, AgentBridgeState>,
    tool_call_ids: Vec<String>,
) -> Result<std::collections::HashMap<String, String>, String> {
    let folder = state.work_folder().await;
    let session = state.session_id.lock().await.clone();
    let (Some(folder), Some(session)) = (folder, session) else {
        return Ok(Default::default());
    };
    let dir = helper_home(&app_handle)?
        .join("sessions")
        .join(session_dir_encode(&folder))
        .join(&session)
        .join("terminal");
    let mut out = std::collections::HashMap::new();
    for id in tool_call_ids {
        // Ids come from ACP tool calls - keep the path strictly inside the
        // terminal dir.
        if id.contains('/') || id.contains("..") {
            continue;
        }
        let path = dir.join(format!("{}.log", id));
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let tail_start = bytes.len().saturating_sub(32768);
        let mut tail = String::from_utf8_lossy(&bytes[tail_start..]).to_string();
        // Strip ANSI color codes - these are raw process logs.
        while let Some(s) = tail.find('\u{1b}') {
            let rest = &tail[s..];
            let end = rest
                .char_indices()
                .skip(1)
                .find(|(_, c)| c.is_ascii_alphabetic())
                .map(|(i, _)| s + i + 1)
                .unwrap_or(tail.len());
            tail.replace_range(s..end, "");
        }
        out.insert(id, tail);
    }
    Ok(out)
}

/// Whether `path` is a workspace the app itself keeps: under its data folder.
fn is_app_workspace(app: &tauri::AppHandle, path: &str) -> bool {
    use tauri::Manager as _;
    let p = std::path::Path::new(path);
    app.path().app_data_dir().map(|d| p.starts_with(&d)).unwrap_or(false) || crate::profile::root(app).map(|d| p.starts_with(&d)).unwrap_or(false)
}

/// Dropped-path classifier for the chat's drag-and-drop: a folder drop opens
/// the folder, a file drop stays an attachment.
#[tauri::command]
pub fn path_is_dir(path: String) -> bool {
    std::path::Path::new(&path).is_dir()
}

/// Is the Build agent binary present? Gates the Build-related settings so
/// they only show once Build is installed (or a dev path is configured).
#[tauri::command]
pub fn path_is_file(path: String) -> bool {
    std::path::Path::new(&path).is_file()
}

#[tauri::command]
pub async fn build_agent_status(app: AppHandle, state: State<'_, AgentBridgeState>) -> Result<Value, String> {
    let running = state.child.lock().await.is_some();
    let session = state.session_id.lock().await.clone();
    let folder = state.folder.lock().await.clone();
    // A tools-in-chat session works in a per-AI scratch workspace under the
    // app's data dir: not a project, so no page shows it as one.
    let tools = folder
        .as_deref()
        .map(|f| {
            crate::profile::root(&app)
                .map(|d| std::path::Path::new(f).starts_with(d.join("tool-sessions")))
                .unwrap_or(false)
        })
        .unwrap_or(false);
    // The level the session works with now: a page that comes back to it
    // shows that one.
    let level = state.permission_mode.lock().await.clone();
    let copy = state.copy.lock().await.as_ref().map(crate::project_copies::shown);
    Ok(json!({ "running": running, "sessionId": session, "folder": folder, "copy": copy, "tools": tools, "permissionMode": level }))
}

/// Kill the agent on app exit (called from the RunEvent::ExitRequested handler).
pub fn kill_on_exit(app_handle: &AppHandle) {
    crate::checks::taken_back(app_handle);
    let state = app_handle.state::<AgentBridgeState>();
    let mut child = state.child.blocking_lock();
    if let Some(c) = child.take() {
        let _ = c.kill();
    }
}

#[cfg(test)]
mod harness_key_tests {
    use super::*;

    #[test]
    fn only_this_runs_key_is_the_apps_own_helper() {
        let key = harness_key();
        assert!(key.len() > 40 && key == harness_key(), "one key per run");
        assert!(is_own_harness(Some(&format!("Bearer {key}")), key));
        assert!(is_own_harness(Some(&format!("  bearer {key} ")), key));
        assert!(!is_own_harness(Some("Bearer local"), key), "an outside program using the old key is recorded");
        assert!(!is_own_harness(Some(key), key), "not a bearer header");
        assert!(!is_own_harness(None, key));
    }
}

/// The log's line when the session condenses its working notes, in figures
/// only: a report about lost or invented work is read against it. None for
/// every other update.
fn compaction_log_line(msg: &Value) -> Option<String> {
    let update = msg.pointer("/params/update")?;
    let figure = |key: &str| update.get(key).and_then(Value::as_u64).map_or_else(|| "?".to_string(), |n| n.to_string());
    match update.get("sessionUpdate").and_then(Value::as_str)? {
        "auto_compact_started" => Some(format!(
            "condensing the session: {} of {} tokens in use ({}%)",
            figure("tokens_used"),
            figure("context_window"),
            figure("percentage")
        )),
        "auto_compact_completed" => Some(format!(
            "session condensed: {} tokens down to {}, in {} ms",
            figure("tokens_before"),
            figure("tokens_after"),
            figure("elapsed_ms")
        )),
        "auto_compact_failed" => {
            // The helper's words can quote the engine's answer: only which
            // kind of failure it was is written.
            let e = update.get("error").and_then(Value::as_str).unwrap_or("").to_lowercase();
            let why = if e.contains("degenerate") {
                "the summary was too short to use"
            } else if e.contains("empty response") {
                "the model gave no summary"
            } else if e.contains("context") || e.contains("too long") {
                "the summary request did not fit the window"
            } else {
                "another error"
            };
            Some(format!("the session could not be condensed: {why}"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod context_tests {
    #[test]
    fn condensing_is_logged_in_figures_and_never_in_words() {
        use serde_json::json;
        let update = |u: serde_json::Value| json!({ "method": "_x.ai/session/update", "params": { "sessionId": "s", "update": u } });
        let line = |u| super::compaction_log_line(&update(u));
        assert_eq!(
            line(json!({ "sessionUpdate": "auto_compact_started", "tokens_used": 14100, "context_window": 16384, "percentage": 86, "reason": "x" })).as_deref(),
            Some("condensing the session: 14100 of 16384 tokens in use (86%)")
        );
        assert_eq!(
            line(json!({ "sessionUpdate": "auto_compact_completed", "tokens_before": 14100, "tokens_after": 9800, "elapsed_ms": 21000, "summary_preview": "my secret plan" })).as_deref(),
            Some("session condensed: 14100 tokens down to 9800, in 21000 ms")
        );
        assert_eq!(
            line(json!({ "sessionUpdate": "auto_compact_failed", "error": "compact failed: API error: my secret plan" })).as_deref(),
            Some("the session could not be condensed: another error")
        );
        assert_eq!(line(json!({ "sessionUpdate": "agent_message_chunk", "content": { "text": "hello" } })), None);
    }

    #[test]
    fn the_answer_given_for_the_person_allows_once_and_never_everything() {
        let ask = |options: Value| json!({ "params": { "options": options } });
        // The helper lists its "approve everything from now on" row first,
        // with the kind of a single allow: it is never the one picked.
        let offered = ask(json!([
            { "optionId": "enable-always-approve", "kind": "allow_once", "name": "Always allow on all sessions" },
            { "optionId": "allow-always-command", "kind": "allow_always", "name": "Always allow this command" },
            { "optionId": "allow-once", "kind": "allow_once", "name": "Allow once" },
            { "optionId": "reject-once", "kind": "reject_once", "name": "Reject" },
        ]));
        assert_eq!(super::once_option(&offered).as_deref(), Some("allow-once"));
        // With no single allow on offer nothing is answered: the person is asked.
        let none = ask(json!([
            { "optionId": "enable-always-approve", "kind": "allow_once" },
            { "optionId": "allow-always-command", "kind": "allow_always" },
            { "optionId": "reject-once", "kind": "reject_once" },
        ]));
        assert_eq!(super::once_option(&none), None);
        assert_eq!(super::once_option(&json!({})), None);
    }

    use super::*;

    #[test]
    fn the_context_figures_are_read_from_a_session_info_answer() {
        let reply = json!({ "jsonrpc": "2.0", "id": 7, "result": { "success": true, "sessionId": "s1", "cwd": "/work", "data": {
            "turns": 4,
            "context": { "used": 20100, "total": 32768, "usagePct": 61, "compactionCount": 2, "autoCompactThresholdPercent": 85, "freeTokens": 12668 }
        } } });
        assert_eq!(context_from_reply(&reply), Some(AgentContext { used: 20100, total: 32768, percent: 61, compacts_at: 85, compactions: 2 }));
    }

    #[test]
    fn a_percent_the_answer_leaves_out_is_worked_out_and_never_passes_a_hundred() {
        let reply = json!({ "result": { "context": { "used": 16384, "total": 32768 } } });
        let c = context_from_reply(&reply).unwrap();
        assert_eq!((c.percent, c.compacts_at, c.compactions), (50, AUTO_COMPACT_AT, 0));
        let over = json!({ "result": { "context": { "used": 40000, "total": 32768 } } });
        assert_eq!(context_from_reply(&over).unwrap().percent, 100);
    }

    #[test]
    fn a_window_that_cannot_hold_the_first_request_is_below_the_floor() {
        // The measured first request (8,658 tokens) does not fit 8k and fits 16k.
        assert!(below_floor(4_096));
        assert!(below_floor(8_192));
        assert!(!below_floor(16_384));
        assert!(!below_floor(AGENT_ROOM));
        // No local window (an online session, or none open): nothing to say.
        assert!(!below_floor(0));
        assert!(AGENT_FLOOR > 8_658 + 1_024 && AGENT_FLOOR < 16_384);
    }

    #[test]
    fn an_answer_with_no_context_or_an_empty_window_gives_nothing() {
        assert_eq!(context_from_reply(&json!({ "result": { "success": true } })), None);
        assert_eq!(context_from_reply(&json!({ "error": { "message": "method not found" } })), None);
        assert_eq!(context_from_reply(&json!({ "result": { "context": { "used": 0, "total": 0 } } })), None);
        // Some other object called "context" is not the figures.
        assert_eq!(context_from_reply(&json!({ "result": { "context": { "label": "x" } } })), None);
    }

    #[test]
    fn compacting_by_itself_is_one_line_in_the_session_table_and_keeps_the_rest() {
        let had = "[ui]\npermission_mode = \"ask\"\n\n[session]\nenv_http_headers = {}\n";
        let on = splice_toml_key(had, "[session]", "auto_compact_threshold_percent", &compact_config_line(true));
        assert!(on.contains("[session]\nauto_compact_threshold_percent = 85\nenv_http_headers = {}"), "{on}");
        assert!(on.contains("[ui]\npermission_mode = \"ask\""));
        // Turned off, then on again: one line, never two.
        let off = splice_toml_key(&on, "[session]", "auto_compact_threshold_percent", &compact_config_line(false));
        assert!(off.contains("auto_compact_threshold_percent = 100"));
        assert_eq!(off.matches("auto_compact_threshold_percent").count(), 1);
        // No table yet: it is made.
        let made = splice_toml_key("", "[session]", "auto_compact_threshold_percent", &compact_config_line(true));
        assert!(made.contains("[session]\nauto_compact_threshold_percent = 85"));
    }
}

#[cfg(test)]
mod what_the_helper_is_told {
    use super::*;

    #[test]
    fn it_is_asked_for_the_number_of_each_turn() {
        let can = client_capabilities();
        assert_eq!(can.pointer("/_meta/x.ai~1userMessageEcho"), Some(&json!(true)));
        assert_eq!(can.pointer("/_meta/x.ai~1hunkTracker/mode"), Some(&json!("agent_only")));
    }

    #[test]
    fn what_an_undo_did_is_read_from_the_helpers_answer() {
        assert_eq!(undone_from_reply(&json!({"result": {"result": {"success": true, "affectedCount": 2}, "error": null}})), Ok(2));
        assert_eq!(undone_from_reply(&json!({"result": {"success": true, "affectedCount": 1}})), Ok(1));
        assert_eq!(undone_from_reply(&json!({"result": {"result": {"success": false, "error": "the file is gone"}}})), Err("the file is gone".into()));
        assert_eq!(undone_from_reply(&json!({"result": {"result": null, "error": {"message": "no session"}}})), Err("no session".into()));
        assert_eq!(undone_from_reply(&json!({"error": {"code": 1, "message": "unknown method"}})), Err("unknown method".into()));
        assert!(undone_from_reply(&json!({"result": null})).is_err());
    }
}
