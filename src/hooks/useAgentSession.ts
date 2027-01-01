/**
 * Folder (Build agent) session state for the chat.
 *
 * Owns the open-folder lifecycle and translates the agent bridge's Tauri
 * events (ACP session traffic) into the chat's message list. ONE reply
 * bubble per agent turn: the AI's current words stream into the bubble
 * body; everything along the way - tool steps with their real results,
 * superseded narration, model thoughts, permission asks - lives in the
 * bubble's working log (rendered by AgentWorkingBox). Text the AI was
 * saying gets demoted into the log as narration whenever more activity
 * follows it, so whatever is in the bubble body when the turn ends IS the
 * final answer, already streamed in place with full chrome.
 *
 * The conversation is the window: while a folder is open, every prompt
 * goes through the agent session instead of the direct model call.
 */

import { hearInstruction, setOpenProject } from "../utils/ruleOffers";
import { instructionsGiven, type InstructionsGiven } from "../utils/projectInstructions";
import { skillNameFromPath } from "../utils/skills";
import { maskText } from "../utils/secretMask";
import { invoke } from "@tauri-apps/api/core";
import { describeAction, subjectOfLabel, errorOf, tooLargeToRead, noRoomWords, outOfRoomWords, refusedForRoom, type NoRoom, type ProjectDoor } from "../utils/actionLabels";
import { projectDoor } from "../utils/projectDoor";
import { MCP_PRESETS } from "../utils/mcp";
import { summaryOf } from "../utils/agentSummary";
import { uiLog } from "../utils/uiLog";
import {
  beginTurn,
  updateTurn,
  endTurn,
  dropTurn,
  getTurn,
  isLive,
  allTurns,
  liveAgentTurn,
  turnWithPermission,
  newAgentOwner,
  claimAgentSession,
  ownsAgentSession,
  TURNS_EVENT,
  PERMISSION_ANSWER_EVENT,
} from "../utils/turns";
import { lastKnownEntitled } from "../utils/entitlement";
import { $, useSignal, useStore, useVisibleTask$, type Signal } from "@builder.io/qwik";
import { v4 as uuidv4 } from "uuid";
import { startConversation, recordMessage, waitForHolochainReady } from "../utils/holochainTranscripts";
import {
  rememberConversationFolder,
  rememberLastConversation,
  clearWaitingNotes,
  keepWaitingNotes,
  waitingNotes,
} from "../utils/conversationResume";
import type {
  AgentAction,
  AgentActionDiff,
  AgentPermission,
  Message,
  PermissionLedger,
  SelectedAiModel,
  LibraryDocGiven,
  AgentLogItem,
} from "../types";
import {
  buildSupportsAutoPermissions,
  permissionModeForFolder,
  permissionModeForTools,
  setPermissionModeForFolder,
  setPermissionModeForTools,
  type AgentPermissionMode,
} from "../utils/agentPermissions";
import { askedChange, computeLineDiff } from "../utils/lineDiff";
import { activeTools } from "../utils/carry";
import {
  memoryPromptBlock,
} from "../utils/workspaceMemory";
import type { UseChatState } from "./useChat";
import { agentProblemText, extractOnlineError } from "../utils/onlineErrors";
import { autoCompactOn, isProgramCommand } from "../utils/projectContext";
import { resolveBinaryPath } from "../utils/helperBinary";
import { condensingLabel } from "../utils/condensingLabel";
import type { NextTime } from "../utils/projectAsks";
import { asText, reasonOf, sayCommand, sayPage } from "../utils/requestWords";
import { turnChanged } from "../utils/projectChanges";
import { turnFilesOf, undoneWords, type AfterUndo } from "../utils/turnUndo";
import { COPY_CHANGED_EVENT, copyBelongs, copyPlace, isFirstMessage, type WorkCopy } from "../utils/projectCopy";

export { resolveBinaryPath };

export interface AgentSessionState {
  folderPath: string | null;
  /** The copy of the project this conversation works in. `folderPath` stays
   *  the project's own: memory, settings and permissions go by that. */
  copy: WorkCopy | null;
  /** project = a folder the person opened; tools = a scratch workspace the
   *  chat runs its tool-carrying turns in (no folder shown, no folder memory). */
  mode: "project" | "tools" | null;
  /** The AI a tools session belongs to - another AI's turns never ride it. */
  sessionAiId: string | null;
  /** When the last turn finished cleanly; null once the next one is sent.
   *  The folder chip says "done" while it is set. */
  lastFinishedAt: number | null;
  /** This session's coder is a small local model on an offline-only AI
   *  (the bridge said so at open): a failed turn gets the online door. */
  smallCoder: boolean;
  /** The tool set the open tools session started with (joined names) - a
   *  changed set opens a fresh session, since the harness fixes tools at start. */
  sessionTools: string;
  /** How the session's tools were launched (mcp_tools_signature). A changed
   *  setting changes it, and the next message opens a fresh session. */
  sessionToolsSig: string;
  /** Tool calls this session has made - a tools conversation that has used
   *  a tool stays in its session (utils/toolsGate.ts, "sticky"). */
  sessionToolCalls: number;
  /** Tool servers that failed to start for this session (from their stderr
   *  logs) - surfaced as notices on the next turn, then cleared. */
  toolStartFailures: { name: string; tail: string }[];
  /** App hints that arrived before a turn existed (a session-start notice,
   *  e.g. a tight context window) - shown on the next turn, once each. */
  startNotices: { kind: string; text: string }[];
  /** idle = no folder open; starting = process/handshake in flight;
   *  ready = session open, waiting for input; working = turn in flight;
   *  stopped = process exited while a folder was open (needs reopen). */
  status: "idle" | "starting" | "ready" | "working" | "stopped";
  statusNote: string;
  /** ACP request id of the permission ask currently awaiting an answer. */
  pendingPermissionId: number | null;
  /** True while the pending permission card is scrolled out of view -
   *  drives the floating jump pill. */
  pendingCardOffscreen: boolean;
  /** The current activity in a word or two ("Reading config.mjs..") -
   *  shown on the live pill when the user has scrolled away from the tip. */
  liveStatus: string;
  /** Set while the agent is retrying a failed model call ("Retrying (7/15)
   *  - context size exceeded..") - the rail's pearl shows this instead of a
   *  stale action label, so a retry loop never looks like a hang. */
  retryStatus: string;
  /** The model the local server routed the current agent call to (bare id,
   *  e.g. "gpt-5.6-sol") when it is ONLINE - so a silent stretch can be
   *  named for what it is: waiting on a provider, not local thinking. Empty
   *  for offline picks. */
  waitingOn: string;
  /** The last route event said the person's own server serves this turn. */
  lastRouteServer: boolean;
  /** The model the running turn's last call went to, as `servedBy` names
   *  one. Empty before the first call. */
  servedNow: string;
  /** The project-model offer has been made this session (once is enough). */
  struggleShown: boolean;
  /** The small-coder notice's words, kept for the first turn's offer line. */
  smallCoderText: string;
  /** Why routing picked the serving model (from the agent-route event). */
  routeReason: string;
  /** Helpers this turn spawned, by where their model calls ran (agent-route events with a role). */
  helpers: { device: number; online: number; server: number };
  /** The project's rules file the harness reads, for the rail chip ("Instructions: AGENTS.md · 14"). */
  rulesFile: InstructionsGiven | null;
  /** Generation tok/s of the latest model call, from the engine's own timings. */
  lastCallTps: number;
  /** Every file path the agent touched this session (viewer feed). */
  touchedFiles: string[];
  /** Set when a turn died on an overloaded upstream model: the explicit
   *  switch offer ("use <alt> for this session?"). Never a silent reroute. */
  overloadOffer: { failedName: string; alt: string; altName: string } | null;
  /** This session's permission mode: ask (default) or auto (ordinary
   *  project work runs unasked; every decision still recorded). */
  permissionMode: AgentPermissionMode;
  /** Installed harness supports auto permissions (v0.2.0+). When false the
   *  Auto controls are disabled and point at the update card. */
  autoPermissionsSupported: boolean;
}

/** Upstream-refusal signatures worth an offer: provider overload / rate
 *  limits, surfaced through the proxy as 429s. */
/** Four minutes with nothing from a local model: the turn is stopped. */
const STEP_CEILING_MS = 4 * 60_000;

const OVERLOAD_RE = /overload|429|too many requests|rate.?limit/i;

/** A resumed conversation restores the transcript for the USER's eyes, but
 *  the agent process starts blank - it never saw those turns, so it forgets
 *  commands it gave ten minutes ago. This digest (built from the chain's
 *  own record) rides invisibly ahead of the first prompt of a session that
 *  opened onto existing history. Plain text = model-agnostic: whichever
 *  model serves the session reads the same past. */
function buildResumeDigest(messages: Message[]): string {
  const turns = messages.filter(
    (m) => (m.role === "user" || m.role === "assistant") && m.content && !m.error,
  );
  const recent = turns.slice(-12);
  const parts: string[] = [];
  let budget = 5000;
  for (const m of recent) {
    const cap = m.role === "user" ? 300 : 600;
    let text = m.content.replace(/\s+/g, " ").trim();
    if (text.length > cap) text = text.slice(0, cap) + " ..";
    if (text.length > budget) break;
    budget -= text.length;
    parts.push(`${m.role === "user" ? "User" : "You"}: ${text}`);
  }
  if (!parts.length) return "";
  return (
    "[Restored context - this conversation continued across a session restart. What happened earlier:]\n" +
    parts.join("\n") +
    "\n[End of restored context. Continue naturally - you can rely on the above, including any commands or plans you already worked out.]\n\n"
  );
}

export interface UseAgentSessionProps {
  chatState: UseChatState;
  selectedAi: Signal<SelectedAiModel>;
}

const RECENT_FOLDERS_KEY = "build-recent-folders";
const RECENT_FOLDERS_MAX = 6;

/** Recent workspaces, most-recent-first - feeds the header slot's menu. */
export function readRecentFolders(): string[] {
  try {
    const raw = JSON.parse(localStorage.getItem(RECENT_FOLDERS_KEY) || "[]");
    return Array.isArray(raw) ? raw.filter((p) => typeof p === "string") : [];
  } catch {
    return [];
  }
}

export function recordRecentFolder(path: string) {
  try {
    const next = [path, ...readRecentFolders().filter((p) => p !== path)].slice(
      0,
      RECENT_FOLDERS_MAX,
    );
    localStorage.setItem(RECENT_FOLDERS_KEY, JSON.stringify(next));
  } catch {
    /* recents are a convenience */
  }
}

/** Name slug for the AI, matching the local server's slug rules. The bridge
 *  writes a `[model.<slug>]` entry into the agent's config (its catalog is
 *  config-defined - nothing is discovered from the server) and selects it
 *  with session/set_model; the entry's model string is `<slug>:agent`. */
function aiModelSlug(ai: SelectedAiModel): string {
  return (ai.label || ai.id)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

/** A thought that is still open ends the moment anything else arrives -
 *  its row then says how long it took. */
function closeThought(log: AgentLogItem[]): AgentLogItem[] {
  const now = Date.now();
  for (let i = 0; i < log.length; i++) {
    const it = log[i];
    if (it.type === "thought" && it.endedAt == null) log[i] = { ...it, endedAt: now };
  }
  return log;
}

/** MCP tool names arrive as "<server>__<tool>" - never show that raw.
 *  Known tools get proper labels; unknown ones become readable words. */
function humanizeMcpName(name: string): string {
  const known: Record<string, string> = {
    "project-memory__remember_for_project": "Remember something for this project",
    "project-memory__read_project_memory": "Read the project's memory",
    "project-memory__read_memory": "Read your memory",
    "project-memory__remember": "Remember something",
  };
  if (known[name]) return known[name];
  // "<server>__<tool>" -> "Tool words (server)": the server half says WHICH
  // integration the agent reached for, which is what a reader wants to know.
  const [server, ...rest] = name.split("__");
  const tool = rest.length ? rest.join("__") : name;
  const words = tool.replace(/[_-]+/g, " ").trim();
  const label = words.charAt(0).toUpperCase() + words.slice(1);
  return rest.length ? `${label} (${server.replace(/[_-]+/g, " ")})` : label;
}

/** Short human handle for a permission receipt: the command if there is
 *  one, else the tool title. A change to a file is named by its title
 *  ("Edit src/invoice.js"): its detail is the tool's raw arguments.
 *  Receipts may shorten; the CARD never does. */
function receiptSubject(p: AgentPermission): string {
  // In the card's words, when they say all of it.
  const said = p.command ? sayCommand(p.command) : p.page ? sayPage(p.page) : undefined;
  const text = said?.read ? asText(said.does.slice(0, p.page ? 2 : undefined)).replace(/\.$/, "") : "";
  // "The command below" stands on the card, not under a receipt.
  if (text && !/\bbelow\b/.test(text)) return text.charAt(0).toLowerCase() + text.slice(1);
  const fileChange = (p.kind === "edit" || p.kind === "delete") && !!p.title;
  const s = p.command || (fileChange ? p.title.replace(/`/g, "") : p.detail || p.title);
  return s.length > 48 ? s.slice(0, 45) + "..." : s;
}

/** Step label for a just-allowed ask - the agent stays silent while it
 *  executes, so the rail grows the step itself the moment Allow is clicked. */
function permissionActionLabel(p: AgentPermission): string {
  const base = (s: string) => s.split("/").filter(Boolean).pop() || s;
  if (p.command) {
    const c = p.command.length > 48 ? p.command.slice(0, 45) + "..." : p.command;
    return `Running ${c}`;
  }
  if (p.kind === "edit" && p.locations?.length) return `Editing ${base(p.locations[0])}`;
  if (p.kind === "delete" && p.locations?.length) return `Deleting ${base(p.locations[0])}`;
  if (p.kind === "fetch") return "Fetching from the web";
  return p.title;
}

/** Honest scope wording for an "always" grant, derived from the agent's own
 *  option name - edits persist per session, commands/domains per folder. */
function alwaysScope(optionName: string): string {
  return optionName.toLowerCase().includes("session")
    ? "this session"
    : "always in this project";
}

/** First ACP diff content item on a tool call → a real rendered diff
 *  (permission cards and completed rail steps share this). */
function extractDiff(content: unknown): AgentActionDiff | undefined {
  if (!Array.isArray(content)) return undefined;
  const d = content.find((c: any) => c?.type === "diff");
  if (!d || typeof d.newText !== "string") return undefined;
  // No old text: what is given is the whole file, new or not.
  return { ...diffOf(typeof d.path === "string" ? d.path : "", typeof d.oldText === "string" ? d.oldText : null, d.newText), ...(d.oldText ? {} : { whole: true }) };
}

/** A rendered diff of one file's old and new text. */
function diffOf(path: string, oldText: string | null, newText: string): AgentActionDiff {
  const { lines, added, removed } = computeLineDiff(oldText, newText);
  // A no-op edit (identical text) has nothing to show - skip the block
  // rather than render a lone fold marker.
  if (added === 0 && removed === 0) {
    return { path, added, removed, lines: [] };
  }
  return {
    path,
    added,
    removed,
    // Rendering cap - a full-file rewrite should not flood the DOM.
    lines: lines.length > 1200 ? [...lines.slice(0, 1200), { sign: "…" as const, text: "" }] : lines,
  };
}


/** Pull the step's real result out of a completion update - directory
 *  trees, file text, command output - for the expandable view. */
function actionOutput(update: any): { output?: string; outputLines?: number } {
  let text = "";
  const ro = update.rawOutput;
  if (ro && typeof ro === "object") {
    const c = ro.Content?.content ?? ro.content;
    if (typeof c === "string") text = c;
  } else if (typeof ro === "string") {
    text = ro;
  }
  if (!text && Array.isArray(update.content)) {
    text = update.content
      .map((c: any) => c?.content?.text ?? "")
      .filter(Boolean)
      .join("\n");
  }
  if (!text) return {};
  const outputLines = text.split("\n").length;
  return {
    output: text.length > 4000 ? text.slice(0, 4000) + "\n..." : text,
    outputLines,
  };
}

/** A project turn that had no room to start: the reason goes in the turn
 *  (never as an error), the way up on the line above the message field
 *  unless the person asked not to be offered it for this AI. */
function sayNoRoom(props: { chatState: { messages: Message[] }; selectedAi: { value: { id?: string } } }, id: string | null, short: NoRoom, door: ProjectDoor = { kind: "none" }) {
  if (!id) return;
  let entitled = false;
  let off = false;
  try {
    entitled = lastKnownEntitled() === "yes";
    off = localStorage.getItem(`project-offer-off:${props.selectedAi.value.id}`) === "1";
  } catch {
    /* unknown = no plan, offer shown */
  }
  const { reason, offer } = noRoomWords(short, entitled, door);
  const get = !short.bigger && door.kind === "get" ? { filename: door.filename, label: door.label, sizeGb: door.sizeGb } : undefined;
  props.chatState.messages = props.chatState.messages.map((m) =>
    m.id === id
      ? {
          ...m,
          isLoading: false,
          error: undefined,
          agentLog: [...(m.agentLog ?? []).filter((i) => i.id !== "hint-no-room"), { id: "hint-no-room", type: "notice" as const, text: reason }],
          projectOffer: off ? undefined : { text: offer, bigger: short.bigger ?? undefined, plan: entitled, get },
        }
      : m,
  );
}

export function useAgentSession(props: UseAgentSessionProps) {
  const state = useStore<AgentSessionState>({
    folderPath: null,
    copy: null,
    mode: null,
    sessionAiId: null,
    lastFinishedAt: null,
    smallCoder: false,
    sessionTools: "",
    sessionToolsSig: "",
    sessionToolCalls: 0,
    toolStartFailures: [],
    startNotices: [],
    status: "idle",
    statusNote: "",
    pendingPermissionId: null,
    pendingCardOffscreen: false,
    liveStatus: "",
    retryStatus: "",
    waitingOn: "",
    lastRouteServer: false,
    servedNow: "",
    struggleShown: false,
    smallCoderText: "",
    routeReason: "",
    helpers: { device: 0, online: 0, server: 0 },
    rulesFile: null,
    /** Generation tok/s of the latest model call, from the engine's own timings. */
    lastCallTps: 0,
    touchedFiles: [],
    overloadOffer: null,
    permissionMode: "ask",
    autoPermissionsSupported: true,
  });

  // A prompt waiting for the session: typed before the handshake finished,
  // typed mid-turn, or typed as the answer to a permission card.
  const queued = useSignal<string | null>(null);
  // The most recent user prompt - the overload offer resends it after the
  // user accepts a model switch, so the failed question gets its answer.
  const lastPrompt = useSignal<string>("");
  /** The question a model declined that was already handed to another once. */
  const declinedPrompt = useSignal<string>("");
  // Set when a session comes up with conversation history already on
  // screen (a resume, or a folder reopen mid-conversation): the next
  // prompt carries the restored-context digest.
  const digestPending = useSignal(false);
  // Workspace memory: loaded from the chain at agent-ready, injected ahead
  // of the session's FIRST prompt, revised at session end when real work
  // happened.
  /** The project's memory rows as layer-1 text (rules/commands/locations). */
  /** The open project's id (`project_identity_for`), empty until known. */
  const projectId = useSignal("");
  const memoryPending = useSignal(false);
  /** What the person typed in the prompt last handed over. */
  const lastTyped = useSignal("");
  const toolsPending = useSignal(false);
  const sessionTurns = useSignal(0);
  // Rolling digest refreshed at every turn end - session-end paths (New,
  // close, folder switch) fire AFTER the chat may already be reset, so the
  // reviser can never rebuild it from live messages.
  const sessionDigest = useSignal("");

  /** A session ended. Nothing is rewritten here any more: each exchange of
   *  the session waits, like a chat's, to be looked at in idle time for
   *  what it settled, and what is kept shows in Memory with an undo. The
   *  notes an older build left waiting for its rewrite are dropped. */
  const distillMemory$ = $(async (folderPath: string, _digest: string) => {
    clearWaitingNotes(folderPath, props.selectedAi.value.aiConfig?.agentPubKey);
  });

  /** Session end housekeeping. */
  const reviseMemory$ = $(async (folderPath: string) => {
    if (sessionTurns.value === 0) return;
    sessionTurns.value = 0;
    await distillMemory$(folderPath, sessionDigest.value);
  });
  // The message id of the current turn's reply bubble.
  const turnId = useSignal<string | null>(null);
  /** Counts the projects opened: a slower one before the last gives way. */
  const opening = useSignal(0);
  // This hook instance's token for the agent session (see utils/turns.ts):
  // the live agent turn is handled by whichever mounted hook holds it.
  const ownerId = useSignal(0);
  const listening = useSignal(false);

  const invokeTauri = $(async (cmd: string, args?: Record<string, unknown>) => {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke(cmd, args);
  });

  /** Record a user turn to the Holochain transcript (starting the
   *  conversation if needed) - the agent path bypasses useChat's recording,
   *  and "Holochain holds everything" is a headline feature. Text turns
   *  now; the rail/cards on-chain are the launch release gate. */
  const recordUserTurn = $(async (text: string) => {
    const ai = props.selectedAi.value;
    const agentKey = ai.aiConfig?.agentPubKey;
    if (!agentKey) {
      // No agent key = this AI never provisioned - NOTHING in this
      // conversation will record. Same loudness as the assistant side.
      console.error("[Agent] User turn NOT recorded - AI has no agent key (provisioning failed?)");
      return;
    }
    const model = ai.aiConfig?.model || "agent";
    // Starting a conversation can take a while. Another one can be on
    // screen by then, in another project: nothing of this one is for it.
    const turn = turnId.value;
    const onScreen = () => !turn || props.chatState.messages.some((m) => m.id === turn);
    const inProject = state.mode === "project" ? state.folderPath : null;
    let conversation = props.chatState.conversationHash;
    let seq = props.chatState.messageSequence;
    if (!conversation) {
      const title = text.length > 80 ? text.slice(0, 80) + "..." : text;
      // Right after launch the conductor may still be starting; a record
      // that lands late beats a conversation that never exists. This runs
      // off the turn's critical path (fire-and-forget from the bubble).
      await waitForHolochainReady(90_000);
      // The project's id is asked for when its session opens. A page that
      // was left and came back to has missed that.
      const folder = inProject;
      const project = folder ? (onScreen() && projectId.value) || (await invoke<string>("project_identity_for", { folder }).catch(() => "")) : "";
      const hash = await startConversation(agentKey, ai.label, model, title, undefined, project || undefined);
      if (!hash) {
        console.error("[Agent] User turn NOT recorded - starting the conversation failed (see warning above)");
        return;
      }
      conversation = hash;
      seq = 0;
      if (turn) updateTurn(turn, { conversationHash: hash });
      if (folder) rememberConversationFolder(hash, folder);
      if (onScreen()) {
        props.chatState.conversationHash = hash;
        props.chatState.messageSequence = 0;
        if (state.copy && folder && state.folderPath === folder) void copyBelongs(state.copy, hash);
        rememberLastConversation({ hash, agentKey, aiId: ai.id, title });
      }
    }
    if (onScreen()) props.chatState.messageSequence = seq + 1;
    const actionHash = await recordMessage(
      agentKey,
      conversation,
      "user",
      text,
      seq,
      model,
    );
    if (!actionHash) {
      console.error(`[Agent] User turn record FAILED (seq ${seq}) - see warning above`);
    }
  });

  const recordAssistantTurn = $(async (bubble: Message) => {
    const ai = props.selectedAi.value;
    const agentKey = ai.aiConfig?.agentPubKey;
    const hash = props.chatState.conversationHash;
    // A turn can honestly end on an action with no closing words - the
    // working log is still the answer's substance and must reach the
    // transcript ("Holochain holds everything"). Only a turn with neither
    // words nor work has nothing to record.
    if (!agentKey || !hash) {
      // This is a LOST TURN - say so loudly instead of skipping in silence
      // (a missing conversation hash here has already cost two answers).
      console.error(
        `[Agent] Turn NOT recorded - missing ${agentKey ? "conversation hash" : "agent key"}`,
      );
      return;
    }
    if (!bubble.content && !(bubble.agentLog ?? []).length) return;
    const seq = props.chatState.messageSequence;
    props.chatState.messageSequence = seq + 1;
    // At once: the person may change a file themselves a moment later.
    const changes = bubble.agentSurface !== "tools" && state.mode === "project" ? await turnChanged(bubble.agentLog ?? [], ai.aiConfig?.foundingKey ?? agentKey, ai.label) : undefined;
    // A message sent while the AI works ends this record before the helper
    // says which models served the turn: then the one of its last call.
    const served = bubble.servedBy || (state.mode === "project" ? state.servedNow : "") || ai.aiConfig?.model || "agent";
    if (changes) {
      changes.models = bubble.servedByAll?.length ? bubble.servedByAll : [served];
      const turnFiles = { top: changes.top ?? "", files: changes.files.map(({ path, was, now }) => ({ path, was, now })) };
      if (turnFiles.top) props.chatState.messages = props.chatState.messages.map((m) => (m.id === bubble.id ? { ...m, turnFiles } : m));
    }
    const tokens = bubble.tokens;
    // Persist the working log WITHOUT step outputs (labels, statuses,
    // receipts, thoughts, counts are the audit trail; raw outputs are
    // heavy and reproducible). Old entries read back with no log at all.
    // ⚠️ The transcript DNA rejects entries over 1 MiB of ciphertext - a
    // 99-tool session's un-slimmed log crossed it and the WHOLE turn was
    // lost. Permission items get the same treatment as steps (receipt,
    // not bulk), and a size ladder below guarantees the write fits.
    let items = (bubble.agentLog ?? []).map((i) => {
      if (i.type === "action") {
        const { output: _output, diff, liveLine, specificity: _s, ...action } = i.action as any;
        // The task's last printed line survives (200 chars) so a reopened
        // turn still says what it last did; the full log stays on disk.
        const lastLine = action.lastLine ?? (liveLine ? String(liveLine).slice(0, 200) : undefined);
        return {
          ...i,
          action: diff
            ? // Keep the receipt (path + counts), drop the heavy lines.
              { ...action, lastLine, diff: { path: diff.path, added: diff.added, removed: diff.removed } }
            : { ...action, lastLine },
        };
      }
      if (i.type === "thought" && i.text.length > 2000) {
        return { ...i, text: i.text.slice(0, 2000) + ".." };
      }
      if (i.type === "permission") {
        const p = i.permission;
        return {
          ...i,
          permission: {
            ...p,
            command:
              p.command && p.command.length > 500
                ? p.command.slice(0, 500) + ".."
                : p.command,
            detail:
              p.detail && p.detail.length > 2000 ? p.detail.slice(0, 2000) + ".." : p.detail,
            diff: p.diff
              ? { path: p.diff.path, added: p.diff.added, removed: p.diff.removed }
              : undefined,
            options: [],
          },
        };
      }
      return i;
    });
    // Size ladder: never lose a whole turn to an oversized log. Each rung
    // trades detail for fit; the last keeps the story's ends with an
    // honest gap marker.
    const jsonSize = (x: unknown) => JSON.stringify(x).length;
    const LOG_BUDGET = 700_000;
    if (jsonSize(items) > LOG_BUDGET) {
      items = items.filter((i) => i.type !== "thought");
    }
    if (jsonSize(items) > LOG_BUDGET) {
      items = items.map((i) =>
        i.type === "action" && i.action.detail && i.action.detail.length > 200
          ? { ...i, action: { ...i.action, detail: i.action.detail.slice(0, 200) + ".." } }
          : i,
      );
    }
    if (jsonSize(items) > LOG_BUDGET && items.length > 80) {
      // Permission decisions are the audit trail and narration is the
      // spoken story - both survive the trim wherever they sat; only the
      // steps in the middle are dropped.
      const head = items.slice(0, 40);
      const tail = items.slice(-40);
      const middleKept = items.slice(40, -40).filter((i) => i.type === "permission" || i.type === "narration");
      items = [
        ...head,
        ...middleKept,
        {
          id: "log-trimmed",
          type: "narration" as const,
          text: `.. ${items.length - 80 - middleKept.length} steps trimmed to fit the transcript ..`,
        },
        ...tail,
      ];
    }
    // What memory gave this turn (found once, at the port, for the
    // person's prompt): recorded with the reply as pointers, and the
    // reply's quotations are checked against it for the line under it.
    let given: Record<string, unknown> | undefined;
    // "Remember that", read from the person's words where the prompt was built.
    let saidRemember: "before" | "this" | null = null;
    try {
      const turn = await invoke<{ question: string; given: Record<string, unknown> | null; givenTexts: string[]; remember?: "before" | "this" | null } | null>("memory_session_given");
      const typed = lastTyped.value.trim();
      if (turn && typed && turn.question.trim().endsWith(typed)) saidRemember = turn.remember ?? null;
      if (!(turn?.given && typed && turn.question.trim().endsWith(typed))) {
        uiLog(`[memory] session reply has no record: turn ${turn ? "kept" : "none"}, given ${!!turn?.given}, typed ${typed.length} chars, question ends with it ${!!turn && !!typed && turn.question.trim().endsWith(typed)}`);
      }
      if (turn?.given && typed && turn.question.trim().endsWith(typed)) {
        given = turn.given;
        const checked = await invoke<{ check: { quoted: boolean[]; notGiven: string[] }; given: Record<string, unknown> | null; line: import("../utils/memory").ReplyLine | null }>(
          "memory_reply_checked",
          { reply: bubble.content, given, texts: turn.givenTexts, question: turn.question },
        ).catch(() => null);
        if (checked?.given) given = checked.given;
        uiLog(`[memory] session reply checked: ${checked ? `line ${checked.line?.kind ?? "none"}` : "the check did not answer"}`);
        const shown = { given, givenLine: checked?.line ?? undefined, givenLive: turn.givenTexts.length ? turn.givenTexts : undefined, quotesNotGiven: checked?.check.notGiven.length ? checked.check.notGiven : undefined };
        props.chatState.messages = props.chatState.messages.map((m) => (m.id === bubble.id ? { ...m, ...shown } : m));
        if (checked?.check.quoted.some(Boolean)) {
          void invoke("memory_keep_quoted", { reply: bubble.content, given, texts: turn.givenTexts, ai: ai.aiConfig?.foundingKey ?? agentKey }).catch((e) => console.warn("[memory] keeping what was quoted failed:", e));
        }
      }
    } catch (e) {
      console.warn("[memory] what the session turn was given could not be read:", e);
    }
    const actionHash = await recordMessage(
      agentKey,
      hash,
      "assistant",
      bubble.content,
      seq,
      served,
      undefined,
      tokens && tokens.total_tokens
        ? {
            prompt_tokens: tokens.prompt_tokens ?? 0,
            completion_tokens: tokens.completion_tokens ?? 0,
            total_tokens: tokens.total_tokens,
          }
        : undefined,
      // Routing provenance: folder decisions belong in the on-chain audit
      // exactly like chat turns (the Settings ledger is only a live window).
      // Built from whatever the bubble carries - it used to exist only when
      // there was a routing reason, which would drop everything else.
      bubble.routingReason || bubble.library?.length || bubble.sources?.length || given
        ? {
            ...(given ? { given } : {}),
            ...(bubble.routingReason ? { routing_reason: bubble.routingReason, routing_task: "agent" } : {}),
            ...(bubble.library?.length
              ? { library: bubble.library.map(({ doc_id, name, passages, best }) => ({ doc_id, name, passages, best })) }
              : {}),
            ...(bubble.sources?.length ? { sources: bubble.sources.map(({ url, title }) => ({ url, title })) } : {}),
          }
        : undefined,
      {
        // Every agent turn gets a record, steps or not (a tools turn that
        // answered from its documents made none, and came back from the
        // drawer as a plain reply with "Answer again with tools" - 09-25),
        // and the record says which surface it ran on.
        agentLog: items.length || bubble.permissionLedger || bubble.agentTurn
          ? { items, stats: bubble.agentStats, permissions: bubble.permissionLedger, surface: bubble.agentSurface, ...(changes ? { changes } : {}) }
          : undefined,
        folderPath: state.folderPath ?? undefined,
      },
    );
    // Lines of the person's notes that answered are kept as rows that
    // point at the note, as a direct reply's are.
    if (actionHash && bubble.library?.some((g) => g.idx?.length) && lastTyped.value.trim()) {
      void import("../utils/memoryNotes")
        .then(({ noteAnswered }) => noteAnswered({ conversation: hash, agentKey, question: lastTyped.value.trim(), reply: bubble.content, given: bubble.library ?? [] }))
        .catch((e) => console.warn("[memory] keeping the note lines that answered failed:", e));
    }
    // What the person can say in place of a control works here as it does
    // in a direct chat: "remember that", "that's done", "that's right",
    // "forget that", "keep this conversation out of memory". Fixed words,
    // read on the device; any other message changes nothing.
    const typedNow = lastTyped.value.trim();
    if (actionHash && typedNow) {
      const msgs = props.chatState.messages;
      const at = msgs.findIndex((m) => m.id === bubble.id);
      const mine = at > 0 ? [...msgs.slice(0, at)].reverse().find((m) => m.role === "user") : undefined;
      const mineAt = mine ? msgs.findIndex((m) => m.id === mine.id) : -1;
      const before = mineAt > 0 ? [...msgs.slice(0, mineAt)].reverse().find((m) => m.role === "assistant" && !!m.content) : undefined;
      if (mine) {
        const target =
          saidRemember === "this"
            ? { messageId: mine.id, role: "user" as const, text: typedNow, seq: undefined }
            : saidRemember === "before" && before
              ? { messageId: before.id, role: "assistant" as const, text: before.content, seq: before.sequence }
              : null;
        const used = ((before?.given as { note_items?: string[] } | undefined)?.note_items ?? []).filter((id) => typeof id === "string");
        void import("../utils/memoryKeep")
          .then(async ({ keepSaid, doneSaid, saidControl }) => {
            if (target) await keepSaid({ ...target, aiId: ai.id, conversation: hash });
            if (typedNow.length <= 120) {
              await doneSaid({ messageId: mine.id, aiId: ai.id, text: typedNow, conversation: hash });
              await saidControl({ messageId: mine.id, aiId: ai.id, text: typedNow, conversation: hash, used });
            }
          })
          .catch((e) => console.warn("[memory] what was said in place of a control failed:", e));
      }
    }
    // recordMessage returns the entry's action hash, or null after logging
    // the failure - one line either way, so the console always answers
    // "did this turn reach the chain?".
    if (actionHash) {
      console.log(`[Agent] Turn recorded on-chain (seq ${seq})`);
      // For what is kept with the reply later (a review of its changes).
      props.chatState.messages = props.chatState.messages.map((m) => (m.id === bubble.id ? { ...m, transcriptHash: actionHash } : m));
      updateTurn(bubble.id, { assistant: { transcriptHash: actionHash } });
    } else {
      console.error(`[Agent] Turn record FAILED (seq ${seq}) - see warning above`);
    }
  });

  /** When the agent last sent anything for the running turn (a step, a
   *  chunk of text or thought), or the engine said how far it has read its
   *  prompt: the ceiling below measures silence from
   *  here. */
  const lastRailEventAt = useSignal(0);

  /** The turn's single reply bubble, pushed at Enter. Mounting it anchors
   *  the question to the top and shows the avatar + action bar instantly. */
  const startTurnBubble = $((userText: string, attachedFiles?: string[], library?: LibraryDocGiven[], surface?: "project" | "tools") => {
    const id = uuidv4();
    turnId.value = id;
    const kind: "project" | "tools" = surface ?? (state.mode === "tools" ? "tools" : "project");
    uiLog(`[send] agent bubble ${id.slice(0, 8)} (${kind})`);
    const userMsg: Message = {
      id: uuidv4(),
      role: "user",
      content: userText,
      model: "user",
      ...(attachedFiles?.length ? { attachedFiles } : {}),
    };
    const assistantMsg: Message = {
      id,
      role: "assistant",
      content: "",
      model: props.selectedAi.value.id,
      aiLabel: props.selectedAi.value.label,
      aiImageUrl: props.selectedAi.value.imageUrl || undefined,
      isLoading: true,
      agentTurn: true,
      agentSurface: kind,
      // The AI's own documents whose passages rode with this prompt
      // (shown under Sources, recorded with the turn as names and counts).
      ...(library?.length ? { library } : {}),
      // A tool server that died at start is invisible otherwise - say so
      // on the turn, once, with the reason its log gave.
      agentLog: [
        ...state.toolStartFailures.map((f) => ({
          id: `toolstart-${f.name}-${id}`,
          type: "notice" as const,
          text: `${f.name} didn't start, so its tools are not available this session. Its log says: ${f.tail}`,
        })),
        ...state.startNotices.map((n) => ({
          id: `hint-${n.kind || uuidv4()}`,
          type: "notice" as const,
          text: n.text,
        })),
      ],
    };
    props.chatState.messages = [...props.chatState.messages, userMsg, assistantMsg];
    uiLog("[send] agent bubble: messages placed");
    try { lastRailEventAt.value = Date.now(); } catch (e) { uiLog(`[send] agent bubble: rail stamp failed: ${String(e).slice(0, 160)}`, "error"); throw e; }
    uiLog("[send] agent bubble: rail stamped");
    try { state.toolStartFailures = []; state.startNotices = []; } catch (e) { uiLog(`[send] agent bubble: notices reset failed: ${String(e).slice(0, 160)}`, "error"); throw e; }
    uiLog("[send] agent bubble: notices reset");
    try { props.chatState.isLoading = true; } catch (e) { uiLog(`[send] agent bubble: loading flag failed: ${String(e).slice(0, 160)}`, "error"); throw e; }
    uiLog("[send] agent bubble: loading set");
    // The turn lives at the app root from here (ALWAYS_ON_AND_THREADS.md step
    // 1b): leave the page and it keeps going; come back and the page attaches.
    // Stop on the turn cancels over ACP, the same as the page's Stop.
    const controller = new AbortController();
    controller.signal.addEventListener("abort", () => {
      invokeTauri("cancel_agent_turn").catch(() => {});
    });
    try {
      claimAgentSession(ownerId.value);
    } catch (e) {
      uiLog(`[send] agent bubble: claim failed: ${String(e).slice(0, 160)}`, "error");
      throw e;
    }
    uiLog("[send] agent bubble: session claimed, registering the turn");
    try {
    beginTurn(
      {
        id,
        kind,
        aiId: props.selectedAi.value.id,
        agentKey: props.selectedAi.value.aiConfig?.agentPubKey ?? props.selectedAi.value.id,
        aiLabel: props.selectedAi.value.label,
        conversationHash: props.chatState.conversationHash ?? null,
        question: userText,
        model: props.selectedAi.value.aiConfig?.model ?? null,
        state: "running",
        startedAt: Date.now(),
        user: userMsg,
        assistant: assistantMsg,
        stopAtBoundary: null,
      },
      controller,
    );
    // Fire-and-forget - chat always works even if the conductor is down.
    recordUserTurn(userText).catch(() => {});
    } catch (e) {
      uiLog(`[send] agent bubble: registering failed: ${String(e).slice(0, 160)}`, "error");
      throw e;
    }
    uiLog("[send] agent bubble: turn registered");
  });

  /** The turn's bubble goes up the moment the person sends, before the
   *  documents search that rides with the prompt (an embedding model cold
   *  start plus the search took ~3 s on 09-23 with nothing on screen, while
   *  a direct chat moves at once). sendPrompt$ then fills in the rest. */
  const prepared = useSignal(false);
  /** A turn that struggled, to be told once the turn is over. */
  const strugglePending = useSignal<{ turnId: string; model: string; pinned: boolean; entitled: boolean } | null>(null);
  /** The turn the ceiling already stopped, so it stops it once. */
  const ceilingTurn = useSignal<string | null>(null);
  /** Skill name (lower case) -> glyph name, from the installed skills. */
  const skillGlyphs = useSignal<Record<string, string>>({});
  const prepareTurn$ = $(async (text: string, files?: string[], surface?: "project" | "tools", status?: string) => {
    if (state.status === "working") return; // mid-turn: sendPrompt$ interjects
    if (!text.trim()) return;
    // Before the session exists, the wait is the session (its tool servers
    // starting, a model loading); once it is up, the documents search. A
    // caller that only knows "something is coming" passes its own word.
    const word = status ?? (state.status === "ready" ? "Looking through documents.." : "Getting your tools ready..");
    if (prepared.value) {
      // Raised already (on the keystroke, before the tools gate): only the
      // word changes.
      state.liveStatus = word;
      return;
    }
    await startTurnBubble(text, files, undefined, surface);
    prepared.value = true;
    state.liveStatus = word;
  });

  /** The bubble raised by prepareTurn$ was for a session that did not open:
   *  take it down again so the direct chat path can speak instead. */
  const discardPreparedTurn$ = $(() => {
    if (!prepared.value) return;
    prepared.value = false;
    const id = turnId.value;
    turnId.value = null;
    props.chatState.isLoading = false;
    state.liveStatus = "";
    if (id) dropTurn(id);
    const msgs = props.chatState.messages;
    const at = msgs.findIndex((m) => m.id === id);
    props.chatState.messages = at > 0 ? [...msgs.slice(0, at - 1), ...msgs.slice(at + 1)] : msgs.filter((m) => m.id !== id);
  });

  /** Send a prompt into the live session (session must be ready). */
  const dispatchPrompt = $(async (text: string) => {
    state.status = "working";
    state.lastFinishedAt = null;
    state.lastRouteServer = false;
    state.servedNow = "";
    state.helpers = { device: 0, online: 0, server: 0 };
    state.liveStatus = "Thinking..";
    uiLog("[send] agent: preparing the wire");
    props.chatState.isLoading = true;
    // First prompt after a resume: the restored-context digest rides ahead
    // of the question ON THE WIRE only - the bubble and the transcript keep
    // the clean question (the digest is derived from the chain; recording
    // it again would just duplicate history).
    let wire = text;
    // A command for the program itself goes alone: with anything in front
    // of it, it would be read as words for the AI. What waits to ride the
    // first prompt keeps waiting for it.
    const command = isProgramCommand(text);
    // A model on this computer whose window cannot hold a project's first
    // request: nothing is sent (the engine would refuse it, and the person
    // saw its error in red, 12-15). The turn says why, and the line above
    // the message field carries the way up.
    if (!command && state.mode === "project") {
      let short: NoRoom | null = null;
      try {
        short = ((await invokeTauri("agent_room")) as NoRoom | null) ?? null;
      } catch {
        short = null;
      }
      if (short) {
        const id = turnId.value;
        uiLog(`[send] agent: not sent, no room (${short.model} holds ${short.window}; a model here that can: ${short.bigger ?? "none"})`);
        // Nothing here can run it: what the catalog has for this computer.
        sayNoRoom(props, id, short, short.bigger ? undefined : await projectDoor());
        state.status = "ready";
        state.liveStatus = "";
        props.chatState.isLoading = false;
        turnId.value = null;
        if (id) dropTurn(id);
        return;
      }
    }
    if (!command && digestPending.value) {
      digestPending.value = false;
      // Exclude the just-asked question + its loading bubble (appended by
      // startTurnBubble before dispatch on every path).
      // The digest goes to a new session: secrets in it are hidden first.
      const digest = await maskText(buildResumeDigest(props.chatState.messages.slice(0, -2)));
      if (digest) wire = digest + text;
    }
    if (!command && memoryPending.value) {
      memoryPending.value = false;
      // One line ahead of a project session's first prompt: the AI can
      // keep something for this project. What the project already holds
      // reaches the session through its rules, what search finds, and
      // the note of what holds now.
      wire = memoryPromptBlock() + wire;
      // AGENTS.md itself is read by the harness (repo root down to the
      // working folder, deeper files first, CLAUDE.md and rules folders too)
      // and put at the start of its context; the app's own copy only feeds
      // the rail chip. Putting it on the wire here said it twice (10-15).
    }
    if (!command && toolsPending.value) {
      toolsPending.value = false;
      // How to use the tools this AI carries (from their listings) - once
      // per session, ahead of the first question, on the wire only.
      try {
        const { toolsGuidanceBlock } = await import("../utils/mcp");
        const block = await toolsGuidanceBlock(activeTools(props.selectedAi.value.aiConfig), state.mode === "tools");
        if (block) wire = block + wire;
      } catch { /* no guidance this session */ }
    }
    try {
      uiLog(`[send] agent: send_agent_prompt (${wire.length} chars)`);
      // The person's own words are named beside the whole prompt: memory
      // searches for them, not for the guidance joined in front.
      lastTyped.value = text;
      const cfg = props.selectedAi.value.aiConfig;
      if (!command) void hearInstruction(text, null, cfg?.foundingKey ?? cfg?.agentPubKey ?? null);
      await invokeTauri("send_agent_prompt", { text: wire, question: command ? null : text, conversation: props.chatState.conversationHash ?? null });
      uiLog("[send] agent: the prompt is with the program");
    } catch (err) {
      state.status = "ready";
      props.chatState.isLoading = false;
      // The turn bubble has no turn to receive - drop it if still empty.
      const id = turnId.value;
      props.chatState.messages = props.chatState.messages.filter(
        (m) => !(m.id === id && m.content === "" && !(m.agentLog ?? []).length),
      );
      turnId.value = null;
      props.chatState.error = JSON.stringify({
        code: "AGENT_SEND_FAILED",
        message: String(err),
      });
    }
  });

  /** Opens the project, in the copy of it that the conversation on screen
   *  works in when it has one. `made`: the copy just made for it. */
  const openFolder$ = $(async (path: string, made?: WorkCopy) => {
    // Replacing a live session? The outgoing folder's memory revision
    // happens first (fire-and-forget on ITS folder path).
    const outgoing = state.folderPath;
    if (outgoing && sessionTurns.value > 0) {
      reviseMemory$(outgoing).catch(() => {});
    }
    const me = ++opening.value;
    let copy = made ?? null;
    if (!made) {
      // While the copy is looked for, another conversation can come on
      // screen: then it is that one's copy the session works in.
      for (let whose: string | null | undefined; whose !== (props.chatState.conversationHash ?? null); ) {
        whose = props.chatState.conversationHash ?? null;
        // One without its record yet keeps the copy it was given.
        const unnamed = !whose && state.folderPath === path && props.chatState.messages.length ? state.copy : null;
        copy = whose ? await copyPlace(path, whose, "opening").then((p) => p.copy, () => null) : unnamed;
      }
      if (me !== opening.value) return;
    }
    state.copy = copy;
    state.folderPath = path;
    state.mode = "project";
    // The session is started for THIS AI (its model, its tools). Recorded
    // so a later switch of AI reopens the session for the new one instead
    // of sending the new AI's turns through the old AI's session (field,
    // 09-23: Teresa's turn ran in Veebo's session with Obsidian).
    state.sessionAiId = props.selectedAi.value.aiConfig?.id ?? null;
    state.status = "starting";
    state.statusNote = "Starting the agent...";
    state.touchedFiles = [];
    // This folder's permission mode (its own choice, else the Settings
    // default; off unless the user turned it on) - the session opens with it.
    // An old harness (< v0.2.0) cannot honor our Auto semantics (folder
    // boundary, decision records): force Ask and disable the toggle.
    try {
      const st = (await invokeTauri("build_install_status")) as {
        installed: boolean;
        installed_version: string | null;
      };
      state.autoPermissionsSupported =
        !st.installed || buildSupportsAutoPermissions(st.installed_version);
    } catch {
      state.autoPermissionsSupported = true;
    }
    state.permissionMode = state.autoPermissionsSupported
      ? await permissionModeForFolder(path)
      : "ask";
    recordRecentFolder(path);
    try {
      await invokeTauri("start_build_agent", {
        binary: resolveBinaryPath(),
        cwd: path,
        model: aiModelSlug(props.selectedAi.value),
        // The raw model setting + eagerness let the bridge resolve which
        // model will actually SERVE agent turns, and write that model's
        // true context window into the agent's config.
        aiModel: props.selectedAi.value.aiConfig?.model ?? null,
        eagerness: localStorage.getItem("routingOnlineShare") || "frontier",
        // Identity for the project-memory MCP server: notes the agent
        // saves deliberately are written to THIS AI's chain, labeled.
        agentKey: props.selectedAi.value.aiConfig?.agentPubKey ?? null,
        aiLabel: props.selectedAi.value.label ?? null,
        permissionMode: state.permissionMode,
        // Tools this AI carries (Add-ons > Tools) - the bridge resolves them.
        mcpNames: activeTools(props.selectedAi.value.aiConfig),
        // This AI's web switch (Edit AI > Web access): on unless turned off.
        webAccess: props.selectedAi.value.aiConfig?.webAccess ?? true,
        // The session shrinks its own context as it fills, unless the
        // person turned that off under the composer.
        autoCompact: autoCompactOn(),
        copy: state.copy?.id ?? null,
      });
      // Warm the embedding model now, while the person types: the
      // documents search that rides with the first prompt paid the
      // model's cold start at send (~2 s of nothing on screen, 09-23).
      import("../utils/embeddings")
        .then(({ embedTexts }) => embedTexts(["warm up"]).catch(() => {}))
        .catch(() => {});
    } catch (err) {
      state.status = "idle";
      state.folderPath = null;
      state.copy = null;
      props.chatState.error = JSON.stringify({
        code: "AGENT_START_FAILED",
        message: String(err),
      });
    }
  });

  /** A message of a conversation that should have a copy and has none, in
   *  a project that asks for one: make it and open the session in it. False: that did not
   *  work, it is said, and nothing is sent. The person asked for their own
   *  files to be left alone, so the work never goes on in them by itself. */
  const giveItsCopy = $(async (): Promise<boolean> => {
    const folder = state.folderPath;
    if (!folder || state.mode !== "project" || state.copy) return true;
    const turn = turnId.value;
    // Making a copy can take a while, and the person may have gone on to
    // another conversation or project: that one keeps its own place.
    const onScreen = () => state.folderPath === folder && (!turn || props.chatState.messages.some((m) => m.id === turn));
    let why = "";
    try {
      const place = await copyPlace(folder, props.chatState.conversationHash ?? null, isFirstMessage(props.chatState.messages) ? "first" : "later", props.chatState.messages.some((m) => m.inCopy));
      if (!onScreen()) {
        if (turn) dropTurn(turn);
        if (turnId.value === turn) turnId.value = null;
        uiLog("[copy] another conversation is on screen now: nothing was sent");
        return false;
      }
      if (!place.copy && !place.whyNot) return true;
      if (place.copy) {
        state.liveStatus = "Making a copy to work on..";
        await openFolder$(folder, place.copy);
        const hash = props.chatState.conversationHash;
        if (hash) void copyBelongs(place.copy, hash);
        if (state.folderPath) return true;
      } else {
        why = place.whyNot ?? "";
      }
    } catch (err) {
      why = String(err);
    }
    const id = turnId.value;
    turnId.value = null;
    props.chatState.isLoading = false;
    state.liveStatus = "";
    if (id) dropTurn(id);
    props.chatState.messages = props.chatState.messages.filter((m) => m.id !== id);
    // A session that did not open has said so itself.
    if (why) {
      props.chatState.error = JSON.stringify({
        code: "COPY_NOT_MADE",
        message: `No copy of this project could be made, so nothing was sent. ${why} To work in the project itself, turn off "Work on a copy" in its settings.`,
      });
    }
    return false;
  });

  /** User prompt entry point while a folder is open. */
  /** Send a prompt. `extra.context` (attached documents' extracted text)
   *  rides on the WIRE ahead of the prompt but never into the bubble - the
   *  bubble shows a chip per `extra.files` name instead. Same split as the
   *  resume digest in dispatchPrompt: what the model reads vs what the
   *  user sees are different strings. */
  const sendPrompt$ = $(async (text: string, extra?: { context?: string; files?: string[]; library?: LibraryDocGiven[]; docsGiven?: boolean }) => {
    if (!text.trim() && !extra?.context) return;
    const wire = extra?.context ? `${extra.context}\n\n${text}` : text;
    lastPrompt.value = wire;
    state.overloadOffer = null;
    props.chatState.error = null;
    if (state.status !== "ready" && state.status !== "starting" && state.status !== "working") {
      props.chatState.error = JSON.stringify({
        code: "AGENT_NOT_RUNNING",
        message: "The project's agent is not running. Reopen the project.",
      });
      return;
    }
    if (state.status === "working") {
      // The agent is mid-turn: say it to the agent NOW. It takes the message
      // in at its next safe point (between steps) without cancelling the
      // turn - the way a message typed to a working agent should land. The
      // listener scope owns the turn's bubble, so it does the split there.
      window.dispatchEvent(
        new CustomEvent("yoai-agent-interject", { detail: { text, wire, files: extra?.files, library: extra?.library } }),
      );
      return;
    }
    if (prepared.value) {
      prepared.value = false;
      // The bubble is up already (prepareTurn$): add the documents that
      // rode along, so Sources can name them.
      if (extra?.library?.length || extra?.docsGiven) {
        const id = turnId.value;
        const library = extra.library?.length ? extra.library : undefined;
        const docsGiven = !!extra.docsGiven;
        props.chatState.messages = props.chatState.messages.map((m) =>
          m.id === id ? { ...m, ...(library ? { library } : {}), docsGiven } : m,
        );
      }
    } else {
      await startTurnBubble(text, extra?.files, extra?.library);
    }
    if (!(await giveItsCopy())) return;
    if (state.status === "ready") {
      await dispatchPrompt(wire);
    } else {
      // Starting: hold until agent-ready.
      queued.value = wire;
    }
  });

  /** Overload offer answers: accept = pin the alternative for the rest of
   *  this workspace session (router-side override, cleared on close), then
   *  re-ask the failed question. The Agent slot setting stays untouched. */
  const acceptOverloadOffer$ = $(async () => {
    const offer = state.overloadOffer;
    if (!offer) return;
    state.overloadOffer = null;
    try {
      await invokeTauri("set_agent_online_override", { model: offer.alt });
    } catch {
      return;
    }
    if (lastPrompt.value) await sendPrompt$(lastPrompt.value);
  });

  const dismissOverloadOffer$ = $(() => {
    state.overloadOffer = null;
  });


  /** Send the last prompt again (after a setting changed what serves it). */
  const resendLast$ = $(async () => {
    if (lastPrompt.value && state.status === "ready") await sendPrompt$(lastPrompt.value);
  });

  // Live background-task visibility. The terminal log is the truth and it
  // OUTLIVES the turn: a backgrounded command keeps writing after its step
  // completes, after the user stops the turn, and into the next turn.
  // The old tailer only watched the CURRENT turn's steps and only while a
  // turn was running - a real session stopped a turn while a 10-minute
  // script ran, started another, and the rail went silent (and its pearl
  // froze on the last line it had read: "Hungary to sink barges" while
  // the file had long moved on). Now: tail execute steps from the recent
  // bubbles, keep tailing while a turn runs OR any watched log is still
  // growing, and let a log that has gone quiet fall back to its final
  // line rather than posing as live.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track, cleanup }) => {
    const working = track(() => props.chatState.isLoading);
    track(() => props.chatState.messages.length);
    if (!state.folderPath) return;
    // Bytes seen per log - growth means the task is still alive.
    const seen = new Map<string, number>();
    let idleTicks = 0;
    const timer = setInterval(async () => {
      // A model this computer runs that has sent nothing for four minutes
      // - no step, no text, no thought, no reading of its prompt, and no command of its own still
      // running - is usually going in circles (10-19: a 4B model wrote one
      // file's contents for six minutes at 13 tokens a second). Stop the
      // turn once, say so on it, and offer the way up. Online models and
      // a running command (a background task, a helper) are left alone.
      if (working && state.mode === "project" && lastRailEventAt.value > 0) {
        const id = turnId.value;
        const m = id ? props.chatState.messages.find((x) => x.id === id) : undefined;
        const aiModel = props.selectedAi.value.aiConfig?.model || "";
        const offline = aiModel === "auto:offline" || aiModel === "auto:my-hardware" || aiModel.toLowerCase().endsWith(".gguf");
        const openStep = (m?.agentLog ?? []).some((i) => i.type === "action" && (i.action.status === "in_progress" || i.action.status === "pending"));
        const quiet = Date.now() - lastRailEventAt.value;
        if (id && m && offline && !openStep && quiet > STEP_CEILING_MS && ceilingTurn.value !== id) {
          ceilingTurn.value = id;
          const mins = Math.round(quiet / 60_000);
          uiLog(`[rail] ceiling: nothing from ${aiModel} for ${mins} min - stopping the turn`);
          props.chatState.messages = props.chatState.messages.map((x) =>
            x.id === id
              ? { ...x, agentLog: [...(x.agentLog ?? []), { id: `ceiling-${id}`, type: "notice" as const, text: `Stopped: nothing came from the model for ${mins} minutes. A model this computer runs that goes quiet this long is usually going in circles.` }] }
              : x,
          );
          if (!state.struggleShown) {
            state.struggleShown = true;
            let entitled = false;
            try {
              entitled = lastKnownEntitled() === "yes";
            } catch {
              /* unknown = no plan */
            }
            strugglePending.value = { turnId: id, model: aiModel, pinned: aiModel.toLowerCase().endsWith(".gguf"), entitled };
          }
          try {
            await invokeTauri("cancel_agent_turn");
          } catch {
            /* the turn is ending anyway */
          }
        }
      }
      // Recent bubbles' execute steps (last 3 agent turns): the previous
      // turn's background task is exactly the one still running.
      const bubbles = props.chatState.messages
        .filter((m) => m.role === "assistant" && (m.agentLog?.length ?? 0) > 0)
        .slice(-3);
      // Execute steps by their own id, plus every id a wait step is
      // blocked on (the awaited task IS an execute step, possibly from a
      // previous turn) - both read the same terminal log.
      // A wait names a TASK id; the log on disk is named by the tool-call
      // id of the command that owns it. Translate through `taskId`.
      const owner: Record<string, string> = {};
      for (const b of bubbles) for (const i of b.agentLog ?? []) {
        if (i.type === "action" && i.action.taskId) owner[i.action.taskId] = i.action.toolCallId;
      }
      const ids = Array.from(new Set(bubbles
        .flatMap((b) => b.agentLog ?? [])
        .flatMap((i) => {
          if (i.type !== "action") return [];
          if (i.action.kind === "execute") return [i.action.toolCallId];
          if (i.action.waitFor?.length) return i.action.waitFor.map((w) => owner[w] ?? w);
          return [];
        })
        .filter(Boolean))).slice(-8);
      if (!ids.length) return;
      try {
        const logs = (await invokeTauri("read_agent_task_logs", {
          toolCallIds: ids,
        })) as Record<string, string>;
        if (!Object.keys(logs).length) return;
        let anyGrew = false;
        const alive = new Set<string>();
        for (const [id, text] of Object.entries(logs)) {
          const prev = seen.get(id) ?? -1;
          if (text.length !== prev) {
            // First sight of a log proves nothing about liveness (a
            // finished task's log is "new" to a freshly armed tailer) -
            // count it alive only while the turn is working; after that,
            // only real growth between ticks does.
            if (prev !== -1) { anyGrew = true; alive.add(id); }
            else if (working) alive.add(id);
            seen.set(id, text.length);
          }
        }
        // Not working and nothing has grown for a while: the background
        // jobs are done - stop polling until the next turn re-arms us.
        if (!working) idleTicks = anyGrew ? 0 : idleTicks + 1;
        props.chatState.messages = props.chatState.messages.map((m) => {
          if (!bubbles.some((b) => b.id === m.id)) return m;
          return {
            ...m,
            agentLog: (m.agentLog ?? []).map((i) => {
              if (i.type !== "action") return i;
              // A wait step reads the log of the task it is blocked on - of
              // several, the one still growing, else the last named; an
              // execute step reads its own.
              const waits = (i.action.waitFor ?? []).map((w) => owner[w] ?? w);
              const logId = waits.length
                ? waits.find((w) => alive.has(w)) ?? waits.filter((w) => logs[w] !== undefined).pop() ?? waits[0]
                : i.action.toolCallId;
              const tail = logs[logId];
              if (tail === undefined) return i;
              const lines = tail.split("\n").map((l) => l.trim()).filter(Boolean);
              const last = lines[lines.length - 1];
              // liveLine only while the log is still growing: a finished
              // task's last line must not sit in the pearl as if current.
              // lastLine is what it printed last, kept for the record.
              return {
                ...i,
                action: {
                  ...i.action,
                  output: tail.trim(),
                  outputLines: lines.length,
                  liveLine: alive.has(logId) && i.action.status !== "completed" && i.action.status !== "failed" ? last : undefined,
                  lastLine: last ? last.slice(0, 200) : i.action.lastLine,
                },
              };
            }),
          };
        });
        if (!working && idleTicks >= 5) clearInterval(timer);
      } catch {
        /* logs are a live convenience */
      }
    }, 2000);
    cleanup(() => clearInterval(timer));
  });

  /**
   * Tools in chat: the agent harness behind an ordinary conversation. The AI
   * carries MCP tools, so its turns run through a session in a per-AI
   * scratch workspace - same loop, same approvals, same steps in the thread -
   * with none of the project trappings (no folder pill, no recent folder, no
   * folder memory, no project-memory notes). Returns false when it cannot
   * start (Build not installed, no agent-ready model): the caller answers
   * directly instead.
   */
  const openToolsSession$ = $(async (opts?: { web?: boolean }): Promise<boolean> => {
    const ai = props.selectedAi.value;
    const aiId = ai.aiConfig?.id;
    const names = activeTools(ai.aiConfig);
    // The app's own web reader rides every session: a page question can open
    // a tools session for an AI that carries no other tool.
    if (!aiId || (!names.length && !opts?.web)) return false;
    let path: string;
    try {
      path = (await invokeTauri("tool_session_dir", { aiId })) as string;
    } catch {
      return false;
    }
    const sig = (await invokeTauri("mcp_tools_signature", { names }).catch(() => "")) as string;
    if (
      state.folderPath === path &&
      state.sessionAiId === aiId &&
      state.sessionTools === names.join(",") &&
      state.sessionToolsSig === sig &&
      (state.status === "ready" || state.status === "working" || state.status === "starting")
    ) {
      return true;
    }
    if (state.folderPath && state.mode === "project" && sessionTurns.value > 0) {
      reviseMemory$(state.folderPath).catch(() => {});
    }
    state.folderPath = path;
    state.copy = null;
    state.mode = "tools";
    state.sessionAiId = aiId;
    state.sessionTools = names.join(",");
    state.sessionToolsSig = sig;
    state.sessionToolCalls = 0;
    state.status = "starting";
    state.statusNote = "Getting your tools ready...";
    state.touchedFiles = [];
    try {
      const st = (await invokeTauri("build_install_status")) as { installed: boolean; installed_version: string | null };
      // Installed = the installer's record, or a binary at the recorded path
      // (the same two truths the chat page reads for its Build gate).
      const present = st.installed || ((await invokeTauri("path_is_file", { path: resolveBinaryPath() }).catch(() => false)) as boolean);
      if (!present) {
        state.folderPath = null;
        state.mode = null;
        state.status = "idle";
        return false;
      }
      state.autoPermissionsSupported = !st.installed || buildSupportsAutoPermissions(st.installed_version);
    } catch {
      state.autoPermissionsSupported = true;
    }
    state.permissionMode = state.autoPermissionsSupported ? permissionModeForTools(aiId) : "ask";
    try {
      await invokeTauri("start_build_agent", {
        binary: resolveBinaryPath(),
        cwd: path,
        model: aiModelSlug(ai),
        aiModel: ai.aiConfig?.model ?? null,
        eagerness: localStorage.getItem("routingOnlineShare") || "frontier",
        // No project-memory server for a tools session: notes belong to folders.
        agentKey: null,
        aiLabel: ai.label ?? null,
        permissionMode: state.permissionMode,
        mcpNames: names,
        // The person's once-only consent (Just this once, Dig deeper) carries
        // into the session: the page reader is there for this session only.
        webAccess: opts?.web ? true : (ai.aiConfig?.webAccess ?? true),
        autoCompact: autoCompactOn(),
      });
      return true;
      // Warm the embedding model now, while the person types: the
      // documents search that rides with the first prompt paid the
      // model's cold start at send (~2 s of nothing on screen, 09-23).
      import("../utils/embeddings")
        .then(({ embedTexts }) => embedTexts(["warm up"]).catch(() => {}))
        .catch(() => {});
    } catch (err) {
      state.status = "idle";
      state.folderPath = null;
      state.mode = null;
      console.warn("[Agent] tools session did not start:", err);
      return false;
    }
  });

  const closeFolder$ = $(async () => {
    const closing = state.folderPath;
    if (closing && sessionTurns.value > 0 && state.mode === "project") {
      reviseMemory$(closing).catch(() => {});
    }
    state.folderPath = null;
    state.copy = null;
    state.mode = null;
    state.sessionAiId = null;
    state.lastFinishedAt = null;
    state.smallCoder = false;
    state.smallCoderText = "";
    state.struggleShown = false;
    state.sessionTools = "";
    state.sessionToolsSig = "";
    state.sessionToolCalls = 0;
    state.status = "idle";
    state.statusNote = "";
    state.pendingPermissionId = null;
    state.overloadOffer = null;
    queued.value = null;
    props.chatState.isLoading = false;
    try {
      await invokeTauri("stop_build_agent");
    } catch {
      // Already gone is fine.
    }
  });

  /** The copy this conversation works in goes, with what was not brought
   *  in. Its session ends first: it works in there. The project opens
   *  again, and the next message makes a new copy. */
  const discardCopy$ = $(async () => {
    const copy = state.copy;
    const folder = state.folderPath;
    if (!copy || !folder || state.status === "working") return;
    await invokeTauri("stop_build_agent").catch(() => {});
    try {
      await invokeTauri("project_copy_discard", { id: copy.id });
      state.copy = null;
    } finally {
      await openFolder$(folder);
    }
  });

  const cancelTurn$ = $(async () => {
    try {
      await invokeTauri("cancel_agent_turn");
    } catch {
      // Session already ended; agent-turn/agent-exit handlers clean up.
    }
  });

  /** Update a permission item (by ACP request id) wherever it lives. */
  const updatePermission = $(
    (requestId: number, mutate: (p: AgentPermission) => AgentPermission) => {
      const apply = (m: Message): Message => {
        if (!m.agentLog?.some((i) => i.type === "permission" && i.permission.requestId === requestId)) {
          return m;
        }
        return {
          ...m,
          agentLog: m.agentLog.map((i) =>
            i.type === "permission" && i.permission.requestId === requestId
              ? { ...i, permission: mutate(i.permission) }
              : i,
          ),
        };
      };
      props.chatState.messages = props.chatState.messages.map(apply);
      // The card may live on a turn this page came back to (its bubble is
      // the root's copy until the turn ends).
      const owning = turnWithPermission(requestId);
      if (owning) {
        const next = apply(owning.assistant);
        const answered = (next.agentLog ?? []).some((i) => i.type === "permission" && i.permission.requestId === requestId && i.permission.state !== "pending");
        updateTurn(owning.id, { assistant: next, ...(answered && owning.state === "waiting" ? { state: "running" as const } : {}) });
      }
    },
  );

  /** Switch this project's permission mode (remembered for the folder) and
   *  apply it to the open session live - the harness honours it from the
   *  next ask. */
  const setPermissionMode$ = $(async (mode: AgentPermissionMode) => {
    if (mode !== "ask" && !state.autoPermissionsSupported) return;
    state.permissionMode = mode;
    if (state.mode === "tools") {
      if (state.sessionAiId) setPermissionModeForTools(state.sessionAiId, mode);
    } else if (state.folderPath) {
      setPermissionModeForFolder(state.folderPath, mode).catch((err) => console.warn("[Agent] the permission choice was not kept for this folder:", err));
    }
    if (state.status !== "idle" && state.status !== "stopped") {
      try {
        await invokeTauri("set_agent_permission_mode", { mode });
      } catch (err) {
        // It goes on asking about everything; the choice itself is kept.
        if (String(err).startsWith("This session asks")) state.permissionMode = "ask";
        console.warn("[Agent] permission mode switch did not reach the agent:", err);
      }
    }
  });

  /** Answer the pending permission card with a button. `next` is what was
   *  chosen for the next time: "always" upgrades to the agent's
   *  always-variant option when it offers one, "ask" puts the command on the
   *  project's "Always ask me before" list and "follow" takes it off. */
  const respondPermission$ = $(
    async (requestId: number, decision: "allow" | "reject", next?: NextTime) => {
      let perm: AgentPermission | undefined;
      for (const m of [...props.chatState.messages, ...allTurns().filter((t) => t.kind !== "chat").map((t) => t.assistant)]) {
        for (const i of m.agentLog ?? []) {
          if (i.type === "permission" && i.permission.requestId === requestId) perm = i.permission;
        }
      }
      if (!perm || perm.state !== "pending") return;

      const always = next === "always";
      const wantKinds =
        decision === "allow"
          ? always
            ? ["allow_always", "allow_once"]
            : ["allow_once", "allow_always"]
          : ["reject_once", "reject_always"];
      // A desktop-class client is offered one extra option first: switch
      // the whole session to approve-everything. Never pick it here - the
      // card's "always" is a grant for THIS action, nothing wider.
      const choices = perm.options.filter((o) => o.optionId !== "enable-always-approve");
      // "Don't ask again for downloads from <site>": the app keeps the site
      // itself and allows this one download. The helper's own "always" would
      // remember this exact command instead, and ask at the next address.
      const keepSite = decision === "allow" && always && !!perm.downloadHost;
      if (keepSite || (decision === "reject" && perm.downloadHost)) {
        wantKinds.splice(0, wantKinds.length, decision === "allow" ? "allow_once" : "reject_once");
      }
      let option = undefined as (typeof perm.options)[number] | undefined;
      for (const k of wantKinds) {
        option = choices.find((o) => o.kind === k);
        if (option) break;
      }
      option ??= choices[0];
      if (!option) return;

      const scoped = option.kind?.endsWith("always");
      // Kept before the answer goes out, so the very next command is held to
      // it; a slow save does not hold the answer back.
      let listNote = "";
      if (perm.command && (next === "ask" || next === "follow")) {
        const save = invokeTauri("project_next_time", { command: perm.command, entry: perm.askedFirst ?? null, ask: next === "ask" }).then(
          (taken) =>
            taken === false
              ? ". What you chose for next time is saved, and starts when this project is opened again"
              : next === "ask"
                ? ", and always asks from now on"
                : perm?.everything
                  ? ", and no longer asks about it"
                  : ", and it is off your \"Always ask me before\" list",
          (e) => {
            console.warn("[Agent] what to do next time could not be kept:", e);
            return ". What you chose for next time could not be saved";
          },
        );
        listNote = (await Promise.race([save, new Promise<string>((r) => setTimeout(() => r(next === "ask" ? ", and always asks from now on" : ""), 4000))])) as string;
      }
      const receipt =
        keepSite
          ? `Allowed: ${receiptSubject(perm)} - downloads from ${perm.downloadHost} always allowed in this project`
          : decision === "allow"
          ? `Allowed: ${receiptSubject(perm)} - ${scoped ? alwaysScope(option.name) : "once"}${listNote}`
          : `Declined: ${receiptSubject(perm)}${scoped ? ` - ${alwaysScope(option.name)}` : ""}${listNote}`;

      await updatePermission(requestId, (p) => ({
        ...p,
        state: "answered",
        receipt,
        decision,
        scope: scoped || keepSite ? "always" : "once",
        optionKind: option!.kind,
        answeredAt: new Date().toISOString(),
        via: "button",
      }));
      state.pendingPermissionId = null;

      if (decision === "allow") {
        // The agent executes silently after a grant - grow the step on the
        // rail NOW so Allow is visibly consequential. The agent's eventual
        // completion update merges into this node by tool call id.
        const label = permissionActionLabel(perm);
        state.liveStatus = `${label}..`;
        const tcId = perm.toolCallId ?? `perm-${requestId}`;
        const grow = (m: Message): Message => {
          const log = m.agentLog;
          if (!log?.some((i) => i.type === "permission" && i.permission.requestId === requestId)) {
            return m;
          }
          if (log.some((i) => i.type === "action" && i.action.toolCallId === tcId)) {
            return m;
          }
          return {
            ...m,
            agentLog: [
              ...log,
              {
                id: `action-${tcId}`,
                type: "action" as const,
                action: {
                  toolCallId: tcId,
                  label,
                  kind: perm.kind,
                  status: "in_progress" as const,
                  locations: perm.locations,
                  detail: perm.command ?? perm.locations?.[0],
                },
              },
            ],
          };
        };
        props.chatState.messages = props.chatState.messages.map(grow);
        const owning = turnWithPermission(requestId);
        if (owning) updateTurn(owning.id, { assistant: grow(owning.assistant) });
      } else {
        state.liveStatus = "Thinking..";
      }

      await invokeTauri("respond_agent_permission", {
        requestId,
        optionId: option.optionId,
        rememberSite: keepSite,
      });
    },
  );

  /** Typing while a card waits = decline with instructions: reject once,
   *  show the reply in place, send the text as the next prompt when the
   *  turn ends. The rest of the interrupted turn lands in a fresh bubble
   *  below the user's reply. */
  const answerPermissionByReply$ = $(async (text: string) => {
    const requestId = state.pendingPermissionId;
    if (requestId === null) return;
    let perm: AgentPermission | undefined;
    for (const m of [...props.chatState.messages, ...allTurns().filter((t) => t.kind !== "chat").map((t) => t.assistant)]) {
      for (const i of m.agentLog ?? []) {
        if (i.type === "permission" && i.permission.requestId === requestId) perm = i.permission;
      }
    }
    if (!perm || perm.state !== "pending") return;

    const option =
      perm.options.find((o) => o.kind === "reject_once") ??
      perm.options.find((o) => o.kind?.startsWith("reject"));
    await updatePermission(requestId, (p) => ({
      ...p,
      state: "answered",
      receipt: "Declined - you replied instead",
      decision: "reject",
      scope: "once",
      optionKind: option?.kind,
      answeredAt: new Date().toISOString(),
      via: "reply",
    }));
    state.pendingPermissionId = null;
    state.liveStatus = "Thinking..";
    await startTurnBubble(text);
    queued.value = text;
    if (option) {
      await invokeTauri("respond_agent_permission", {
        requestId,
        optionId: option.optionId,
      });
    }
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  /** A page that comes back to a conversation whose agent turn is still
   *  running at the root takes the turn over: this hook's listeners handle
   *  its events from here (the hook that started it lets go), the composer
   *  shows Stop, a pending card is answerable, and the turn is recorded
   *  here when it ends. Only once this hook's listeners are up. */
  const adoptLiveTurn$ = $(() => {
    if (!listening.value) return;
    const live = liveAgentTurn();
    if (!live || live.id === turnId.value) return;
    const hash = props.chatState.conversationHash;
    if (!hash || live.conversationHash !== hash) return;
    turnId.value = live.id;
    claimAgentSession(ownerId.value);
    state.status = "working";
    const pending = (live.assistant.agentLog ?? []).find((i) => i.type === "permission" && i.permission.state === "pending");
    state.pendingPermissionId = pending?.type === "permission" ? pending.permission.requestId : null;
    state.liveStatus = state.pendingPermissionId !== null ? "Waiting for you.." : "Working..";
    props.chatState.isLoading = true;
    uiLog(`[turns] adopted ${live.id.slice(0, 8)} ${live.kind} on ${hash.slice(0, 12)}`);
  });
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    track(() => props.chatState.conversationHash);
    track(() => listening.value);
    void adoptLiveTurn$();
  });

  useVisibleTask$(async ({ cleanup }) => {
    const { listen } = await import("@tauri-apps/api/event");
    ownerId.value = newAgentOwner();

    // The bubble is written in two places while they differ: the page's
    // list (when this page started the turn) and the root's copy (what a
    // page that comes back renders until the turn ends and folds it in).
    const mutateTurn = (mutate: (m: Message) => Message) => {
      const id = turnId.value;
      if (!id) return;
      props.chatState.messages = props.chatState.messages.map((m) =>
        m.id === id ? mutate(m) : m,
      );
      const t = getTurn(id);
      if (t) updateTurn(id, { assistant: mutate(t.assistant) });
    };

    // A message sent while the agent works (see sendPrompt$). The running
    // bubble is closed as far as it got and recorded; the person's message
    // and a fresh bubble follow, so the conversation reads in the order it
    // happened. Steps still running move to the fresh bubble - their
    // updates keep arriving and must find them.
    const onInterject = async (ev: Event) => {
      const { text, wire, files, library } = (ev as CustomEvent).detail as {
        text: string;
        wire: string;
        files?: string[];
        library?: LibraryDocGiven[];
      };
      const oldId = turnId.value;
      const isOpen = (i: { type: string; action?: { status?: string } }) =>
        i.type === "action" && (i.action?.status === "in_progress" || i.action?.status === "pending");
      const before = props.chatState.messages.find((m) => m.id === oldId);
      const running = (before?.agentLog ?? []).filter(isOpen);
      // To the helper it is still the same turn, under the same number.
      const turnNumber = before?.promptIndex;
      mutateTurn((m) => ({
        ...m,
        isLoading: false,
        agentLog: (m.agentLog ?? []).filter((i) => !isOpen(i)),
      }));
      recordTurnOnce(oldId);
      if (oldId) endTurn(oldId, "done");
      await startTurnBubble(text, files, library);
      if (running.length) {
        mutateTurn((m) => ({ ...m, agentLog: [...running, ...(m.agentLog ?? [])] }));
      }
      if (typeof turnNumber === "number") mutateTurn((m) => ({ ...m, promptIndex: turnNumber }));
      try {
        await invokeTauri("agent_interject", { text: wire });
      } catch (e) {
        // An agent without the method: hold the message until the turn ends.
        console.warn("[Agent] interjection not taken - it waits for the turn to end:", e);
        queued.value = wire;
      }
    };
    window.addEventListener("yoai-agent-interject", onInterject);
    // Stop on a still-running row: a background task or a helper. The
    // harness ends it and says so (task_completed / subagent_finished), so
    // the row closes on its word, not ours.
    const onStopTask = async (ev: Event) => {
      const { id, helper } = (ev as CustomEvent).detail as { id: string; helper: boolean };
      if (!id) return;
      uiLog(`[rail] stop ${helper ? "helper" : "task"} ${id}`);
      try {
        await invokeTauri("agent_stop_task", { taskId: id, helper });
      } catch (e) {
        uiLog(`[rail] stop failed: ${String(e)}`);
      }
    };
    window.addEventListener("yoai-agent-stop-task", onStopTask);
    // "Allow" / "Don't allow" from the tray while this page is away: answered
    // here, by the hook that owns the session (kept with the session
    // listeners below, not with the page's own).
    const onPermissionAnswer = (ev: Event) => {
      if (!ownsAgentSession(ownerId.value)) return;
      const d = (ev as CustomEvent).detail as { turnId: string; requestId: number; decision: "allow" | "reject" };
      if (!d || d.turnId !== turnId.value) return;
      uiLog(`[tray] ${d.decision === "allow" ? "allowed" : "declined"} ask ${d.requestId} from the tray`);
      void respondPermission$(d.requestId, d.decision);
    };
    window.addEventListener(PERMISSION_ANSWER_EVENT, onPermissionAnswer);

    const unReady = await listen<{ sessionId: string }>("agent-ready", async () => {
      if (!ownsAgentSession(ownerId.value)) return;
      state.status = "ready";
      state.statusNote = "";
      // Fetched tool icons, for the rail's tool steps.
      import("../utils/toolIcons").then((m) => m.loadToolIcons()).catch(() => {});
      // The installed skills' own icons, for the rail's skill steps.
      try {
        const { listSkills } = await import("../utils/skills");
        const m: Record<string, string> = {};
        for (const s of await listSkills()) if (s.icon) m[s.name.toLowerCase()] = s.icon;
        skillGlyphs.value = m;
      } catch {
        /* no skills listing */
      }
      // A session that comes up with history already on screen is a resume
      // (or a mid-conversation reopen) - the agent itself starts blank, so
      // the next prompt must carry the restored-context digest.
      digestPending.value = props.chatState.messages.some(
        (m) => m.role === "assistant" && !!m.content,
      );
      sessionTurns.value = 0;
      sessionDigest.value = "";
      // Tool servers start with the session; a few seconds later their
      // stderr logs know whether they lived. Ask once, surface on the turn.
      state.toolStartFailures = [];
      const carried = props.selectedAi.value.aiConfig?.mcp ?? [];
      if (carried.length) {
        setTimeout(async () => {
          try {
            const failures = (await invokeTauri("mcp_start_failures", { names: carried })) as { name: string; tail: string }[];
            if (failures?.length) {
              state.toolStartFailures = failures;
              // A turn already on screen (typed during startup) gets it now.
              const current = turnId.value;
              if (current && props.chatState.isLoading) {
                props.chatState.messages = props.chatState.messages.map((m) =>
                  m.id === current
                    ? { ...m, agentLog: [...(m.agentLog ?? []), ...failures.map((f) => ({ id: `toolstart-${f.name}-${current}`, type: "notice" as const, text: `${f.name} didn't start, so its tools are not available this session. Its log says: ${f.tail}` }))] }
                    : m,
                );
                state.toolStartFailures = [];
              }
            }
          } catch { /* no verdict */ }
        }, 4000);
      }
      // Load this folder's workspace memory; the first prompt carries it.
      // Fire-and-forget - a slow chain read must not delay readiness, and
      // a prompt sent before it lands simply goes without (next session
      // catches up).
      memoryPending.value = false;
      toolsPending.value = !!props.selectedAi.value.aiConfig?.mcp?.length;
      const folder = state.mode === "project" ? state.folderPath : null;
      if (folder) {
        // The first prompt always carries at least the tool hint; the
        // memory content joins it when the chain read lands in time.
        memoryPending.value = true;
        // The project's own instructions file, named in the work log. The
        // helper reads the files itself, and is told when they change
        // (`src-tauri/src/project_told.rs`).
        state.rulesFile = null;
        instructionsGiven(folder)
          .then((given) => {
            if (state.folderPath === folder) state.rulesFile = given;
          })
          .catch(() => { /* nothing to name */ });
        // The project's own memory rows (rules, commands, locations) by its
        // id - the same project on every machine (the memory design §13.1).
        projectId.value = "";
        setOpenProject("");
        invoke<string>("project_identity_for", { folder })
          .then(async (pid) => {
            projectId.value = pid;
            setOpenProject(pid, folder);
          })
          .catch(() => { /* older backend */ });
        // Notes an older build left waiting for its session-end rewrite.
        waitingNotes(folder, props.selectedAi.value.aiConfig?.agentPubKey)
          .then((leftover) => {
            if (leftover) distillMemory$(folder, leftover).catch(() => {});
          })
          .catch(() => {});
      }
      const q = queued.value;
      if (q) {
        queued.value = null;
        await dispatchPrompt(q);
      }
    });

    // Helper (subagent) sessions. The harness streams a helper's own tool
    // calls, text and thoughts under the CHILD session id, on the same
    // connection. Its steps nest under the helper's row; its text and
    // thoughts are never the AI's own (the AI's reply carries the helper's
    // result when the helper returns). Child session id -> helper tool-call id.
    const helperSessions = new Map<string, string>();

    const unUpdate = await listen<any>("agent-update", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      const update = e.payload?.params?.update;
      if (!update) return;
      const kind = update.sessionUpdate;
      lastRailEventAt.value = Date.now();
      const fromSession = typeof e.payload?.params?.sessionId === "string" ? e.payload.params.sessionId : undefined;
      const helperOf = fromSession ? helperSessions.get(fromSession) : undefined;
      if (helperOf && kind !== "tool_call" && kind !== "tool_call_update") return;

      if (kind === "retry_state") {
        // The agent retries failed model calls with backoff (up to 15x) -
        // without surfacing it, a retry loop is indistinguishable from a
        // hang. Show attempt count + the reason's meat on the pearl/pill.
        if (update.type === "retrying") {
          const raw = String(update.reason ?? "model call failed");
          const reason = (raw.split(": ").pop() ?? raw).replace(/\.$/, "");
          const text = `Retrying (${update.attempt}/${update.max_retries}) - ${reason.slice(0, 80)}..`;
          state.retryStatus = text;
          state.liveStatus = text;
        } else {
          state.retryStatus = "";
          state.liveStatus = "Thinking..";
        }
        return;
      }
      // Any real progress means the retry resolved, and the prompt is in.
      if (state.retryStatus) state.retryStatus = "";
      if (state.liveStatus.startsWith("Taking in ")) state.liveStatus = "Thinking..";

      if (kind === "user_message_chunk") {
        // The agent echoes our prompt with the number it gave this turn -
        // the key for undoing the turn's file changes later.
        const pi = update?._meta?.promptIndex;
        if (typeof pi === "number") mutateTurn((m) => (m.promptIndex === pi ? m : { ...m, promptIndex: pi }));
      } else if (kind === "agent_message_chunk") {
        // ALL text streams as narration in the working box during the turn
        // (the opening words are part of the work story, Cursor-style). The
        // bubble body is written ONCE, at turn end - ChatMessage's reveal
        // machinery is forward-only, so content must never shrink; the
        // demote-and-clear design duplicated text on screen.
        const text = update.content?.text ?? "";
        mutateTurn((m) => {
          const log = closeThought([...(m.agentLog ?? [])]);
          const last = log[log.length - 1];
          if (last?.type === "narration") {
            log[log.length - 1] = { ...last, text: last.text + text };
          } else {
            log.push({ id: uuidv4(), type: "narration", text, at: Date.now() });
          }
          return { ...m, agentLog: log };
        });
      } else if (kind === "agent_thought_chunk") {
        const text = update.content?.text ?? "";
        mutateTurn((m) => {
          const log = [...(m.agentLog ?? [])];
          const last = log[log.length - 1];
          if (last?.type === "thought" && last.endedAt == null) {
            log[log.length - 1] = { ...last, text: last.text + text };
          } else {
            log.push({ id: uuidv4(), type: "thought", text, at: Date.now() });
          }
          return { ...m, agentLog: log };
        });
      } else if (kind === "subagent_spawned" || kind === "subagent_progress" || kind === "subagent_finished") {
        // The harness's word on a helper: started (with its session id, so
        // its steps can nest), a progress tick every couple of seconds, and
        // the end with its result. All ride the parent session.
        const helperId = String(update.subagent_id ?? "");
        uiLog(`[rail] ${kind} ${helperId}${update.child_session_id ? ` session ${update.child_session_id}` : ""}${update.status ? ` ${update.status}` : ""}`);
        if (!helperId) return;
        mutateTurn((m) => {
          const log = [...(m.agentLog ?? [])];
          let idx = -1;
          if (kind === "subagent_spawned") {
            // The newest helper row not yet tied to a helper, by preference
            // the one whose brief matches the description.
            const brief = String(update.description ?? "").trim().slice(0, 40);
            for (let i = log.length - 1; i >= 0; i--) {
              const it = log[i];
              if (it.type !== "action" || it.action.icon !== "helper" || it.action.helperId) continue;
              if (idx < 0) idx = i;
              if (brief && (it.action.label ?? "").includes(brief)) {
                idx = i;
                break;
              }
            }
          } else {
            idx = log.findIndex((it) => it.type === "action" && it.action.helperId === helperId);
          }
          if (idx < 0) return m;
          const item = log[idx] as { id: string; type: "action"; action: AgentAction };
          const a = item.action;
          if (kind === "subagent_spawned") {
            if (typeof update.child_session_id === "string") helperSessions.set(update.child_session_id, a.toolCallId);
            log[idx] = { ...item, action: { ...a, helperId, status: "in_progress", endedAt: undefined, liveLine: "Starting" } };
          } else if (kind === "subagent_progress") {
            const n = Number(update.tool_call_count ?? 0);
            log[idx] = { ...item, action: { ...a, liveLine: n ? `${n} tool call${n === 1 ? "" : "s"} so far` : a.liveLine } };
          } else {
            const stopped = update.status === "cancelled";
            const failed = update.status !== "completed" && !stopped;
            const n = Number(update.tool_calls ?? 0);
            const firstLine = typeof update.output === "string"
              ? update.output.split("\n").map((l: string) => l.trim()).find((l: string) => l)
              : undefined;
            const reason = typeof update.error === "string" && update.error.trim() ? update.error.trim().slice(0, 500) : "The helper failed.";
            log[idx] = {
              ...item,
              action: {
                ...a,
                helperDone: true,
                status: failed ? "failed" : "completed",
                endedAt: a.endedAt ?? Date.now(),
                liveLine: undefined,
                lastLine: stopped ? "Stopped" : firstLine?.slice(0, 200) ?? (n ? `${n} tool call${n === 1 ? "" : "s"}` : a.lastLine),
                error: failed ? a.error ?? reason : a.error,
              },
            };
          }
          return { ...m, agentLog: log };
        });
      } else if (kind === "task_backgrounded") {
        const callId = String(update.tool_call_id ?? "");
        const taskId = String(update.task_id ?? "");
        uiLog(`[rail] task_backgrounded ${callId} task ${taskId}`);
        if (callId && taskId) {
          mutateTurn((m) => {
            const log = closeThought([...(m.agentLog ?? [])]);
            const i = log.findIndex((it) => it.type === "action" && it.action.toolCallId === callId);
            if (i < 0) return m;
            const item = log[i] as { id: string; type: "action"; action: AgentAction };
            log[i] = {
              ...item,
              action: { ...item.action, taskId, status: "in_progress", endedAt: undefined, liveLine: item.action.liveLine ?? "Running in the background" },
            };
            uiLog(`[rail] ${callId} runs in the background as task ${taskId} - Stop is on its row`);
            return { ...m, agentLog: log };
          });
        }
      } else if (kind === "background_tasks" || kind === "task_completed") {
        // The harness's own word on background tasks (v0.4.0): a durable
        // list snapshot, or one task's completion with its output tail.
        // Rows keyed by the task id (the tool-call id of the backgrounded
        // command) take the status, the end time and the last line from
        // it, so a task that outlives the turn still ends on screen.
        const rows: any[] = kind === "background_tasks"
          ? (update.tasks ?? [])
          : update.task_snapshot
            ? [{
                task_id: update.task_snapshot.task_id,
                status: update.task_snapshot.exit_code === 0 || (!update.task_snapshot.exit_code && !update.task_snapshot.signal) ? "completed" : "failed",
                ended_at: update.task_snapshot.end_time ?? null,
                exit_code: update.task_snapshot.exit_code ?? null,
                signal: update.task_snapshot.signal ?? null,
                output: typeof update.task_snapshot.output === "string" ? update.task_snapshot.output : undefined,
                explicitly_killed: !!update.task_snapshot.explicitly_killed,
              }]
            : [];
        if (rows.length) {
          mutateTurn((m) => {
            const log = [...(m.agentLog ?? [])];
            let changed = false;
            for (const r of rows) {
              for (let i = 0; i < log.length; i++) {
                const item = log[i];
                if (item.type !== "action" || (item.action.toolCallId !== r.task_id && item.action.taskId !== r.task_id)) continue;
                const a = item.action;
                // A task the harness has already ended is settled: a later
                // list snapshot (status "failed", signal "killed", nothing
                // more) must not repaint a stopped row as failed.
                if (a.taskDone) continue;
                const done = r.status === "completed" || r.status === "failed";
                const lastLine = typeof r.output === "string" && r.output.trim()
                  ? r.output.trim().split("\n").pop()!.slice(0, 200)
                  : undefined;
                const stopped = !!r.explicitly_killed || r.signal === "killed";
                const failed = r.status === "failed" && !stopped;
                log[i] = {
                  ...item,
                  action: {
                    ...a,
                    status: failed ? "failed" : done ? "completed" : a.status,
                    taskDone: done ? true : a.taskDone,
                    endedAt: done ? a.endedAt ?? Date.now() : a.endedAt,
                    lastLine: stopped ? "Stopped" : lastLine ?? a.lastLine,
                    liveLine: done ? undefined : a.liveLine,
                    error: failed
                      ? a.error ?? (r.exit_code != null ? `exit code ${r.exit_code}` : r.signal ? `stopped by ${r.signal}` : "The task failed.")
                      : a.error,
                  },
                };
                changed = true;
              }
            }
            return changed ? { ...m, agentLog: log } : m;
          });
        }
      } else if (kind === "turn_completed") {
        // The agent narrates its own turn stats - stamp them so the action
        // bar (Tokens, Model) and the collapsed stub can be honest instead
        // of empty. The actual upstream model comes from modelUsage.
        // (Stats first: a failed turn's finish below records the message.)
        const usage = update.usage;
        if (usage) {
          const modelKeys = Object.keys(usage.modelUsage ?? {});
          const modelKey: string | undefined = modelKeys[0];
          // Origin comes from what actually served the turn, not the AI's
          // setting: local models are always .gguf files, so a non-gguf
          // server on a pinned-online OR Auto AI is an online pick (Auto
          // routing kimi showed "on device" when this read the setting).
          const aiModel = props.selectedAi.value.aiConfig?.model || "";
          // The person's own server is neither: the route event said so,
          // or the AI is pinned to one of its models.
          const servedServer = state.lastRouteServer || aiModel.startsWith("external:");
          const servedOnline =
            !servedServer &&
            (aiModel.startsWith("online:") ||
              (aiModel.startsWith("auto:") &&
                !!modelKey &&
                !modelKey.toLowerCase().endsWith(".gguf")));
          // The folder's own name, on either path separator; a tools session
          // runs in a hidden workspace whose path (and account name) is not
          // for the screen - it is named for what it is.
          const rawFolder = state.folderPath ?? "";
          const hiddenToolsWorkspace = /[\\/]tool-sessions[\\/]/.test(rawFolder);
          const folder = hiddenToolsWorkspace
            ? null
            : rawFolder.split(/[\\/]/).filter(Boolean).pop();
          // The cost line: a tools session carries every tool's definition
          // on every turn (about 10k tokens) - say so where the tokens show.
          const toolCount = state.sessionTools ? state.sessionTools.split(",").filter(Boolean).length : 0;
          const where = hiddenToolsWorkspace
            ? toolCount > 0
              ? `Tools session · ${toolCount} tool${toolCount === 1 ? "" : "s"} carried - their definitions ride every turn (about 10k tokens)`
              : "Tools session"
            : `Agent session in ${folder ?? "your project"}`;
          mutateTurn((m) => ({
            ...m,
            tokens: {
              prompt_tokens: usage.inputTokens,
              completion_tokens: usage.outputTokens,
              total_tokens: usage.totalTokens,
              // The engine's own measure of the last call (agent-call-timing).
              ...(state.lastCallTps > 0 ? { tokens_per_second: state.lastCallTps } : {}),
            },
            servedBy: modelKey
              ? servedServer
                ? `external:${modelKey}`
                : servedOnline
                  ? `online:${modelKey}`
                  : modelKey
              : m.servedBy,
            servedByAll: modelKeys.map((k) => (k.toLowerCase().endsWith(".gguf") ? k : servedServer ? `external:${k}` : `online:${k}`)),
            routingReason: state.routeReason ? `${where} - ${state.routeReason}` : where,
            agentStats: {
              durationMs: usage.apiDurationMs,
              modelCalls: usage.modelCalls,
            },
          }));
        }
        // A failed turn's REAL reason lives here (agent_result), not in
        // the RPC response's generic "Internal error" - finish with it
        // now; the later response is a no-op (finishTurn runs once).
        if (update.stop_reason === "error") {
          const raw =
            typeof update.agent_result === "string" ? update.agent_result : "";
          const online = raw ? extractOnlineError(raw) : null;
          if (online) {
            // Raise the standard billing/auth card; the bubble stays human.
            props.chatState.error = JSON.stringify(online);
            finishTurn("The online model couldn't continue - details below.");
          } else {
            finishTurn(
              agentProblemText(raw) ??
                (raw ? `The agent hit a problem: ${raw}` : "The agent hit an error."),
            );
          }
        }
      } else if (kind === "plan") {
        // The agent's live task plan. Protocol: every update carries the
        // complete list - replace the plan item's entries in place so the
        // checklist keeps its position in the story and just ticks along.
        const entries = (update.entries ?? [])
          .map((en: any) => ({
            content: String(en?.content ?? ""),
            priority: en?.priority,
            status: en?.status ?? "pending",
          }))
          .filter((en: any) => en.content);
        if (entries.length) {
          const active = entries.find((en: any) => en.status === "in_progress");
          state.liveStatus = active ? `${active.content}..` : "Planning..";
          mutateTurn((m) => {
            const log = closeThought([...(m.agentLog ?? [])]);
            const idx = log.findIndex((i) => i.type === "plan");
            if (idx >= 0) {
              log[idx] = { ...log[idx], type: "plan", entries };
            } else {
              log.push({ id: `plan-${uuidv4()}`, type: "plan", entries });
            }
            return { ...m, agentLog: log };
          });
        }
      } else if (kind === "auto_compact_started") {
        // Mid-turn context compaction is a real model call that can run a
        // minute - it goes ON THE RAIL as a step, because the pearl derives
        // its label from in-progress steps (a status field alone never
        // reaches the tip) and the transcript should hold it too.
        state.liveStatus = "Condensing its working notes..";
        mutateTurn((m) => ({
          ...m,
          agentLog: [
            ...(m.agentLog ?? []),
            {
              id: `compact-${uuidv4()}`,
              type: "action",
              action: {
                toolCallId: `compact-${(m.agentLog ?? []).length}`,
                // The agent compacting its OWN context window (a summary call on the
                // session's model) - not the AI's persistent memory. The old label
                // ("Tidying the conversation memory") read as the latter and confused a
                // real session; name the thing precisely.
                label: condensingLabel(),
                kind: "compact",
                status: "in_progress",
              },
            },
          ],
        }));
      } else if (kind === "auto_compact_failed") {
        // The helper goes on with the session as it was: the step says it did
        // not work rather than staying in progress.
        state.liveStatus = "Thinking..";
        mutateTurn((m) => ({
          ...m,
          agentLog: (m.agentLog ?? []).map((i) =>
            i.type === "action" && i.action.kind === "compact" && i.action.status === "in_progress"
              ? { ...i, action: { ...i.action, label: condensingLabel(), status: "failed" as const } }
              : i,
          ),
        }));
      } else if (kind === "auto_compact_completed") {
        state.liveStatus = "Thinking..";
        mutateTurn((m) => ({
          ...m,
          agentLog: (m.agentLog ?? []).map((i) =>
            i.type === "action" && i.action.kind === "compact" && i.action.status === "in_progress"
              ? { ...i, action: { ...i.action, label: condensingLabel(), status: "completed" as const } }
              : i,
          ),
        }));
      } else if (kind === "tool_call" || kind === "tool_call_update") {
        const toolCallId = update.toolCallId || uuidv4();
        // The subject of an earlier step in this turn, so a wait or a stop
        // is named after the task it concerns ("Waiting for generate.sh").
        const turnLog = props.chatState.messages.find((m) => m.id === turnId.value)?.agentLog ?? [];
        const subjectOf = (id: string) => {
          for (const item of turnLog) {
            if (item.type === "action" && (item.action.toolCallId === id || item.action.taskId === id || item.action.helperId === id)) {
              return item.action.helperId === id ? "the helper" : subjectOfLabel(item.action.labelDone ?? item.action.label);
            }
          }
          return undefined;
        };
        const serverLabel = (server: string) => MCP_PRESETS.find((m) => m.id === server)?.title;
        const human = describeAction(update, { subjectOf, skillNameFromPath, serverLabel, aiName: props.selectedAi.value.aiConfig?.name ?? props.selectedAi.value.label });
        if (human.specificity === 0 && kind === "tool_call") {
          // A tool the table does not know: say so in the log, so the next
          // fixture can be added (the label falls back to the agent's title).
          console.warn("[rail] unknown tool, title used:", human.name ?? update.name, update.kind, update.title);
        }
        // The agent's plan tool call (todo_write, kind "plan") is the same
        // information as the ACP plan update that renders the checklist -
        // a bare "Plan" action row on top of it is noise.
        if (human.kind === "plan") {
          state.liveStatus = "Planning..";
          return;
        }
        if (kind === "tool_call") state.sessionToolCalls += 1;
        // A skill step wears the skill's own glyph when its SKILL.md names one.
        const skillName = human.kind === "skill" ? human.label.replace(/^Using skill: /, "").trim().toLowerCase() : "";
        const glyph = skillName ? skillGlyphs.value[skillName] : undefined;
        const out = actionOutput(update);
        const diff = extractDiff(update.content);
        // A backgrounded command's result names its task: "<task-id>…</task-id>".
        // Waits and kills refer to that id, and the tailer reads the log of
        // the step that owns it.
        const taskId = out.output ? /<task-id>\s*([^<\s]+)\s*<\/task-id>/.exec(out.output)?.[1] : undefined;
        // A call the harness refused ("Tool `x` was not executed: …") is a
        // failed step whatever status rode the update.
        const refused = !!out.output && /was not executed/i.test(out.output);
        // The harness reports a command that exited non-zero, timed out or
        // was killed as a COMPLETED call with the facts in its raw output
        // (`exit_code`, `timed_out`, `signal`; 09-24: `exit 3` read as done).
        // That is a failed step, with what it printed as the reason.
        const ro = update.rawOutput;
        const exitCode = ro && typeof ro === "object" && typeof ro.exit_code === "number" ? (ro.exit_code as number) : undefined;
        const timedOut = !!(ro && typeof ro === "object" && ro.timed_out);
        const signal = ro && typeof ro === "object" && typeof ro.signal === "string" ? (ro.signal as string) : undefined;
        // A non-zero exit with output behind it is not a failed step: the
        // last command of a chain failing (`git status` outside a repo,
        // `cat` of a file that is not there) while everything before it
        // printed - the model reads the output and carries on (10-19: two
        // such steps on a healthy online turn showed red and counted as a
        // struggle). The row says "exit 128"; red is for a command that
        // printed nothing, timed out or was killed.
        const printed = !!(out.output ?? "").trim();
        const commandFailed = (exitCode !== undefined && exitCode !== 0 && !printed) || timedOut || !!signal;
        const exitNoted = exitCode !== undefined && exitCode !== 0 && !commandFailed ? exitCode : undefined;
        // A read too large for one call: the tool said how much fits and the
        // AI reads a part. Shown on the row, not as a failed step (12-15:
        // 3 of 48 steps in one run were red for this, each with "Try again").
        const saidWhy = errorOf(update);
        const tooLarge = !refused && !commandFailed && tooLargeToRead(saidWhy ?? out.output) ? (saidWhy ?? out.output)!.slice(0, 600) : undefined;
        const status = refused || commandFailed ? "failed" : tooLarge ? "completed" : update.status;
        const error = tooLarge ? undefined : refused
          ? out.output!.slice(0, 500)
          : commandFailed
            ? [
                (out.output ?? "").trim().split("\n").filter(Boolean).slice(-3).join("\n"),
                timedOut ? "The command timed out." : signal ? `Stopped by ${signal}.` : `Exit code ${exitCode}.`,
              ].filter(Boolean).join("\n").slice(0, 500)
            : errorOf(update);
        const finished = status === "completed" || status === "failed";
        if (status === "failed") queueMicrotask(midTurnStruggle);
        uiLog(`[rail] ${kind} ${String(human.name ?? update.name ?? "?").replace(/^.*__/, "")} ${status ?? "-"} ${toolCallId}${taskId ? ` task ${taskId}` : ""}${helperOf ? ` in helper ${helperOf}` : ""}`);
        if (!status || status === "in_progress" || status === "pending") {
          state.liveStatus = `${human.label}..`;
        } else {
          state.liveStatus = "Thinking..";
        }
        const locations = (update.locations ?? [])
          .map((l: any) => l?.path)
          .filter(Boolean);
        for (const p of locations) {
          if (!state.touchedFiles.includes(p)) state.touchedFiles = [...state.touchedFiles, p];
        }
        mutateTurn((m) => {
          const log = closeThought([...(m.agentLog ?? [])]);
          let idx = -1;
          for (let i = log.length - 1; i >= 0; i--) {
            const item = log[i];
            if (item.type === "action" && item.action.toolCallId === toolCallId) {
              idx = i;
              break;
            }
          }
          if (idx < 0 && kind === "tool_call_update" && human.specificity === 0) return m;
          if (idx >= 0) {
            const prevItem = log[idx] as { id: string; type: "action"; action: any };
            const prev = prevItem.action;
            // A later update replaces the label only with one at least as
            // specific: a wait named after its task never gives way to a
            // bare "Background Task", and a title never beats the table.
            const upgrade = human.specificity >= (prev.specificity ?? 0);
            const wasOver = prev.status === "completed" || prev.status === "failed";
            const nowOpen = status === "in_progress" || status === "pending";
            if (wasOver && nowOpen) uiLog(`[rail] REOPENED ${toolCallId} by ${kind} ${status}`);
            // A helper the harness has already announced keeps running after
            // its start call returns (a backgrounded helper's call answers
            // "started"); its row ends on the harness's finished event.
            const holdHelper = prev.icon === "helper" && !!prev.helperId && !prev.helperDone && status === "completed";
            // A backgrounded command's start call answers at once with its
            // task id; the row runs until the harness reports the task ended.
            const holdTask = !!(taskId ?? prev.taskId) && !prev.taskDone && status === "completed" && !refused;
            if (holdTask) uiLog(`[rail] hold ${toolCallId} running: task ${taskId ?? prev.taskId} not ended yet`);
            log[idx] = {
              ...prevItem,
              action: {
                ...prev,
                status: holdHelper || holdTask ? prev.status : status || prev.status,
                parent: prev.parent ?? helperOf,
                kind: upgrade ? human.kind : prev.kind,
                taskId: taskId ?? prev.taskId,
                icon: upgrade ? human.icon : prev.icon,
                label: upgrade ? human.label : prev.label,
                labelDone: upgrade ? human.labelDone : prev.labelDone,
                specificity: Math.max(human.specificity, prev.specificity ?? 0),
                name: human.name ?? prev.name,
                server: human.server ?? prev.server,
                glyph: glyph ?? prev.glyph,
                detail: human.detail ?? prev.detail,
                locations: locations.length ? locations : prev.locations,
                output: out.output ?? prev.output,
                outputLines: out.outputLines ?? prev.outputLines,
                diff: diff ?? prev.diff,
                waitFor: human.waitFor ?? prev.waitFor,
                endedAt: finished && !holdHelper && !holdTask ? prev.endedAt ?? Date.now() : prev.endedAt,
                // A finished step's live line is over: what a command
                // printed stays behind the row, not under it.
                liveLine: finished ? undefined : prev.liveLine,
                error: error ?? prev.error,
                exitCode: exitNoted ?? prev.exitCode,
                tooLarge: tooLarge ?? prev.tooLarge,
                memoryScope: human.memoryScope ?? prev.memoryScope,
                memoryOwner: prev.memoryOwner ?? (human.memoryScope === "ai" ? props.selectedAi.value.id : undefined),
              },
            };
          } else {
            log.push({
              id: `action-${toolCallId}`,
              type: "action",
              action: {
                toolCallId,
                label: human.label,
                labelDone: human.labelDone,
                kind: human.kind,
                icon: human.icon,
                specificity: human.specificity,
                name: human.name,
                server: human.server,
                glyph,
                status: status || "in_progress",
                locations,
                detail: human.detail,
                diff,
                waitFor: human.waitFor,
                taskId,
                parent: helperOf,
                startedAt: Date.now(),
                endedAt: finished ? Date.now() : undefined,
                error,
                exitCode: exitNoted,
                tooLarge,
                memoryScope: human.memoryScope,
                memoryOwner: human.memoryScope === "ai" ? props.selectedAi.value.id : undefined,
                ...out,
              },
            });
          }
          return { ...m, agentLog: log };
        });
      }
    });

    // Which model the local server just routed an agent call to - the
    // pearl names online waits after it ("Waiting on gpt-5.6-sol..").
    // The model server taking a long prompt in (the harness's instructions
    // and tools are ~10k tokens; on a small card that is a silent minute):
    // the pearl says how far along it is instead of "Thinking..".
    const unProgress = await listen<any>("llm-prompt-progress", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      if (state.status !== "working") return;
      const tokens = Number(e.payload?.tokens);
      const progress = Number(e.payload?.progress);
      // Still reading is not silence: a full window can take a slow computer
      // longer than the four minutes the ceiling waits.
      lastRailEventAt.value = Date.now();
      if (!(tokens >= 1500) || !Number.isFinite(progress)) return;
      // Condensing a full session can take minutes on a small card: its step
      // says how much is read, then that it is being written.
      const condensing = condensingLabel(progress);
      const standing = props.chatState.messages
        .find((m) => m.id === turnId.value)
        ?.agentLog?.find((i) => i.type === "action" && i.action.kind === "compact" && i.action.status === "in_progress");
      if (standing?.type === "action") {
        if (standing.action.label !== condensing) {
          mutateTurn((m) => ({
            ...m,
            agentLog: (m.agentLog ?? []).map((i) =>
              i.type === "action" && i.action.kind === "compact" && i.action.status === "in_progress"
                ? { ...i, action: { ...i.action, label: condensing } }
                : i,
            ),
          }));
        }
        return;
      }
      if (state.liveStatus === "Thinking.." || state.liveStatus.startsWith("Taking in ")) {
        // Not thinking: the model server is reading the agent's long opening
        // prompt (its instructions and tools) - say so, and say what it is.
        const what = state.mode === "tools" ? "Taking in the question and the tools" : "Taking in the project so far";
        state.liveStatus = `${what} · ${Math.round(progress * 100)}%`;
      }
    });
    const unTiming = await listen<any>("agent-call-timing", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      const tps = Number(e.payload?.tokens_per_second);
      state.lastCallTps = Number.isFinite(tps) && tps > 0 ? tps : 0;
    });
    const unRoute = await listen<any>("agent-route", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      const model = typeof e.payload?.model === "string" ? e.payload.model : "";
      // A helper's call: count it where it ran and leave the leader's
      // waiting line and reason alone.
      if (e.payload?.role === "device-worker") {
        const where = e.payload?.server ? "server" : e.payload?.online ? "online" : "device";
        state.helpers = { ...state.helpers, [where]: state.helpers[where] + 1 };
        return;
      }
      // The pearl names what the turn waits on: an online model, or the
      // person's own server (Settings > Engines) serving the turn.
      state.waitingOn = e.payload?.online
        ? model.replace(/^online:/, "")
        : e.payload?.server
          ? "your server"
          : "";
      state.lastRouteServer = !!e.payload?.server;
      const bare = model.replace(/^(online|external):/, "");
      state.servedNow = !bare ? "" : e.payload?.online ? `online:${bare}` : e.payload?.server ? `external:${bare}` : bare;
      // Why routing picked it - shown on the turn's Model button (e.g.
      // "online by default (Ornith on your device is as capable)").
      state.routeReason = typeof e.payload?.reason === "string" ? e.payload.reason : "";
    });

    // App-side hints about the agent's work that the agent itself may not
    // word for the user - today: a web search refused because the AI is
    // offline-only, with how to turn it on. Rendered as narration in the
    // rail at its true position.
    const unHint = await listen<any>("agent-hint", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      const text = typeof e.payload?.text === "string" ? e.payload.text : "";
      if (!text) return;
      const kind = String(e.payload?.kind ?? "");
      // The small-coder notice goes on the offer line above the composer at
      // the first turn's end (one door for the way up), not into the rail.
      if (kind === "small-coder") {
        state.smallCoder = true;
        state.smallCoderText = text;
        return;
      }
      // A search this Offline Only AI could not run: the "live information"
      // line above the composer when the turn ends, with the online door.
      if (kind === "search-offline") {
        let off = false;
        try {
          off = localStorage.getItem(`live-offer-off:${props.selectedAi.value.id}`) === "1";
        } catch {
          /* preference only */
        }
        if (!off) mutateTurn((m) => ({ ...m, liveOffer: true }));
        return;
      }
      // Before any turn exists (a session-start notice): keep it for the
      // first turn's bubble instead of dropping it on the floor.
      if (!turnId.value) {
        if (!state.startNotices.some((n) => kind && n.kind === kind)) state.startNotices.push({ kind, text });
        return;
      }
      mutateTurn((m) => {
        const log = [...(m.agentLog ?? [])];
        // Once per turn per hint kind - the agent may retry the tool.
        if (kind && log.some((i) => i.id === `hint-${kind}`)) return m;
        // sticky = must outlive the fold: a notice, not narration.
        const type = e.payload?.sticky ? ("notice" as const) : ("narration" as const);
        log.push({ id: kind ? `hint-${kind}` : uuidv4(), type, text });
        return { ...m, agentLog: log };
      });
    });

    const unPermission = await listen<any>("agent-permission", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      const params = e.payload?.params ?? {};
      const tc = params.toolCall ?? {};
      const locations = (tc.locations ?? [])
        .map((l: any) => l?.path)
        .filter(Boolean);
      // An edit that arrives with no diff still names the text it replaces:
      // the card shows that change, not the arguments as text.
      const sentDiff = extractDiff(tc.content);
      const asked = !sentDiff && tc.kind === "edit" ? askedChange(tc.rawInput) : undefined;
      const permission: AgentPermission = {
        requestId: e.payload?.id,
        toolCallId: typeof tc.toolCallId === "string" ? tc.toolCallId : undefined,
        title: tc.title
          ? tc.title.includes("__")
            ? humanizeMcpName(tc.title)
            : tc.title
          : "The agent asks for permission",
        kind: tc.kind,
        command:
          typeof tc.rawInput?.command === "string" ? tc.rawInput.command : undefined,
        // Only with a command: another tool's "description" is part of what it is given.
        why: typeof tc.rawInput?.command === "string" ? reasonOf(tc.rawInput.description) : undefined,
        page: tc.kind === "fetch" && typeof tc.rawInput?.url === "string" ? tc.rawInput.url : undefined,
        // The exact payload of a tool ask (the note being remembered, the
        // query being run..) - the card must show what is actually asked.
        detail: (() => {
          const input = tc.rawInput;
          if (asked) return undefined;
          if (!input || typeof input !== "object" || typeof input.command === "string") {
            return undefined;
          }
          // use_tool dispatch: the ask's real payload is tool_input (the
          // note being remembered), never the tool_name string.
          const payload =
            input.tool_input && typeof input.tool_input === "object" ? input.tool_input : input;
          if (typeof payload.note === "string") return payload.note;
          const strings = Object.entries(payload).filter(
            ([, v]) => typeof v === "string" && (v as string).trim(),
          );
          if (strings.length === 1) return strings[0][1] as string;
          return strings.length
            ? strings.map(([k, v]) => `${k}: ${v}`).join("\n")
            : undefined;
        })(),
        diff: sentDiff ?? (asked ? diffOf(asked.path, asked.oldText, asked.newText) : undefined),
        locations,
        downloadHost: typeof e.payload?.downloadHost === "string" ? e.payload.downloadHost : undefined,
        options: (params.options ?? []).map((o: any) => ({
          optionId: o.optionId,
          name: o.name,
          kind: o.kind,
        })),
        state: "pending",
        // Why this ask reached the user (the harness's prompt trigger) -
        // meaningful under Auto: "Auto stopped here because ..".
        promptReason:
          typeof params._meta?.["flowsta/promptReason"] === "string"
            ? params._meta["flowsta/promptReason"]
            : undefined,
        askedFirst: typeof params._meta?.["flowsta/askedFirst"] === "string" ? params._meta["flowsta/askedFirst"] : undefined,
        coversMore: params._meta?.["flowsta/coversMore"] === true,
        inProject: state.mode !== "tools",
        everything: state.permissionMode === "all",
      };
      state.pendingPermissionId = permission.requestId;
      state.pendingCardOffscreen = false;
      state.liveStatus = "Waiting for you..";
      if (turnId.value) updateTurn(turnId.value, { state: "waiting" });
      mutateTurn((m) => {
        // Idempotent by request id: a re-delivered event (seen once in the
        // wild as two identical pending cards) must not add a second card.
        if (
          (m.agentLog ?? []).some(
            (i) => i.type === "permission" && i.permission.requestId === permission.requestId,
          )
        ) {
          return m;
        }
        return {
          ...m,
          agentLog: [
            ...(m.agentLog ?? []),
            { id: `perm-${permission.requestId}`, type: "permission", permission },
          ],
        };
      });
      // A `remember` ask says what it would replace (the memory design
      // §5.3): the self-edit is found at execution, so the card asks the
      // cache first and adds the line while the person is still reading.
      const toolName: string = typeof tc.rawInput?.tool_name === "string" ? tc.rawInput.tool_name : (tc.title ?? "");
      if (toolName === "project-memory__remember") {
        const payload = tc.rawInput?.tool_input && typeof tc.rawInput.tool_input === "object" ? tc.rawInput.tool_input : tc.rawInput ?? {};
        if (typeof payload.text === "string") {
          invoke<string | null>("memory_would_replace", {
            scopeWord: typeof payload.scope === "string" ? payload.scope : "person",
            kind: typeof payload.kind === "string" ? payload.kind : "note",
            text: payload.text,
            agentKey: props.selectedAi.value.aiConfig?.agentPubKey ?? null,
            folder: state.mode === "project" ? state.folderPath : null,
          })
            .then((old) => {
              if (!old) return;
              mutateTurn((m) => ({
                ...m,
                agentLog: (m.agentLog ?? []).map((i) =>
                  i.type === "permission" && i.permission.requestId === permission.requestId
                    ? { ...i, permission: { ...i.permission, detail: `${i.permission.detail ?? payload.text}\nReplaces: ${old}` } }
                    : i,
                ),
              }));
            })
            .catch(() => undefined);
        }
      }
    });

    // A permission the APP answered on the user's behalf (the harness asks
    // before every project-memory read; the app allows it by policy). It
    // never shows a card, but it belongs in the same record as the asks
    // the user answered - logged already-answered, via "auto".
    const unPermissionAuto = await listen<any>("agent-permission-auto", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      const params = e.payload?.params ?? {};
      const tc = params.toolCall ?? {};
      const opt = (params.options ?? []).find((o: any) => o.optionId === e.payload?.optionId);
      const scoped = typeof opt?.kind === "string" && opt.kind.endsWith("always");
      // A download from a site the person allowed for this project.
      const site = typeof e.payload?.downloadHost === "string" ? (e.payload.downloadHost as string) : undefined;
      const permission: AgentPermission = {
        requestId: e.payload?.id,
        toolCallId: typeof tc.toolCallId === "string" ? tc.toolCallId : undefined,
        title: tc.title
          ? tc.title.includes("__")
            ? humanizeMcpName(tc.title)
            : tc.title
          : "Read this project's memory",
        kind: tc.kind,
        command: site && typeof tc.rawInput?.command === "string" ? tc.rawInput.command : undefined,
        downloadHost: site,
        locations: (tc.locations ?? []).map((l: any) => l?.path).filter(Boolean),
        options: [],
        state: "answered",
        receipt: site
          ? `Allowed: download from ${site} - always allowed in this project`
          : "Allowed automatically - reading this project's memory (app policy)",
        decision: "allow",
        scope: scoped ? "always" : "once",
        optionKind: opt?.kind,
        answeredAt: new Date().toISOString(),
        via: "auto",
      };
      mutateTurn((m) => {
        if (
          (m.agentLog ?? []).some(
            (i) => i.type === "permission" && i.permission.requestId === permission.requestId,
          )
        ) {
          return m;
        }
        return {
          ...m,
          agentLog: [
            ...(m.agentLog ?? []),
            { id: `perm-${permission.requestId}`, type: "permission", permission },
          ],
        };
      });
    });

    // Every permission decision the harness made, live (fork notification
    // `flowsta/permission_decided`, teed off its PermissionEvent stream).
    // Auto-approved actions become answered permission items (via "auto",
    // with which judge allowed them) so the rail shows a receipt and the
    // record holds the decision; everything else - policy-allowed reads,
    // earlier grants, the prompted ones (which already have their card) -
    // rolls into the turn's compact ledger.
    const unDecided = await listen<any>("agent-permission-decided", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      const ev = e.payload?.event;
      if (!ev || typeof ev !== "object") return;
      // Our vocabulary in the user's records, not the wire protocol's.
      const rawReason: string = String(ev.decision_reason ?? "");
      const reason = rawReason === "yolo" ? "approve_everything" : rawReason;
      const autoApproved = !!ev.auto_approved;
      const prompted = !!ev.user_prompted;
      mutateTurn((m) => {
        const prev: PermissionLedger = m.permissionLedger ?? {
          byReason: {},
          total: 0,
          autoApproved: 0,
          prompted: 0,
        };
        const byReason = { ...prev.byReason, [reason || "unknown"]: (prev.byReason[reason || "unknown"] ?? 0) + 1 };
        const ledger: PermissionLedger = {
          byReason,
          total: prev.total + 1,
          autoApproved: prev.autoApproved + (autoApproved ? 1 : 0),
          prompted: prev.prompted + (prompted ? 1 : 0),
          mode: typeof ev.permission_mode === "string" ? ev.permission_mode : prev.mode,
        };
        let agentLog = m.agentLog;
        if (String(ev.decision) !== "allow" && typeof ev.tool_id === "string") {
          // Auto stopped this call. The step ends red and says why, so a
          // glyph never breathes on for a call that was never run.
          const why =
            reason === "auto_classifier_block"
              ? "Auto stopped here: not ordinary project work. Allow it if you want it run."
              : reason === "auto_outside_workspace"
                ? "Auto stopped here: this touches something outside the project folder."
                : `Not allowed to run here${reason ? ` (${reason.replace(/_/g, " ")})` : ""}.`;
          agentLog = (agentLog ?? []).map((i) =>
            i.type === "action" && i.action.toolCallId === ev.tool_id && i.action.status !== "completed"
              ? { ...i, action: { ...i.action, status: "failed" as const, error: i.action.error ?? why, endedAt: i.action.endedAt ?? Date.now() } }
              : i,
          );
        }
        if (autoApproved && !prompted && String(ev.decision) === "allow") {
          const toolCallId = typeof ev.tool_id === "string" ? ev.tool_id : undefined;
          const requestId = -1 - (prev.total + 1); // negative: never collides with ACP ids
          const detail: string | undefined =
            typeof ev.access_detail === "string" && ev.access_detail.trim()
              ? ev.access_detail.slice(0, 500)
              : undefined;
          const autoReason: AgentPermission["autoReason"] =
            reason === "auto_fast_path"
              ? "fast_path"
              : reason === "auto_classifier_allow"
                ? "model"
                : reason === "approve_everything"
                  ? "always"
                  : "app_policy";
          const subject = detail ?? String(ev.tool_name ?? "an action");
          const why =
            autoReason === "fast_path"
              ? "routine work in the project"
              : autoReason === "model"
                ? "judged ordinary work by the AI"
                : autoReason === "always"
                  ? "your approve-everything setting"
                  : "on the routine list";
          const permission: AgentPermission = {
            requestId,
            toolCallId,
            title: String(ev.tool_name ?? "action"),
            kind: typeof ev.access_kind === "string" ? ev.access_kind : undefined,
            command: typeof ev.access_kind === "string" && ev.access_kind.toLowerCase().includes("bash") ? detail : undefined,
            detail: typeof ev.access_kind === "string" && ev.access_kind.toLowerCase().includes("bash") ? undefined : detail,
            options: [],
            state: "answered",
            receipt: `Auto: ${subject.length > 80 ? subject.slice(0, 80) + ".." : subject} - ${why}`,
            decision: "allow",
            scope: "once",
            answeredAt: typeof ev.timestamp === "string" ? ev.timestamp : new Date().toISOString(),
            via: "auto",
            autoReason,
          };
          agentLog = [
            ...(agentLog ?? []),
            { id: `perm-auto-${toolCallId ?? requestId}`, type: "permission", permission },
          ];
        }
        return { ...m, permissionLedger: ledger, agentLog };
      });
    });

    // Turn ids whose transcript entry has been written. Recording dedupes
    // HERE, independent of the UI's once-per-turn guard - a stray event
    // that flips the loading flag early must never cost the chain its
    // entry ("Holochain holds everything" - a lost answer reads as "this
    // question never got an answer" on resume).

  /** The turn's answer when the model never spoke AFTER its last steps: the
   *  last SUBSTANTIAL spoken passage anywhere in the log (rail hints and
   *  trim markers are not speech). Returns [content, logWithoutIt] or null. */
  const promoteLastSpeech = (
    content: string,
    log: NonNullable<Message["agentLog"]>,
  ): { content: string; log: NonNullable<Message["agentLog"]> } | null => {
    if (content !== "") return null;
    for (let i = log.length - 1; i >= 0; i--) {
      const item = log[i];
      if (item.type !== "narration") continue;
      if (item.id.startsWith("hint-") || item.id === "log-trimmed") continue;
      if (item.text.trim().length < 40) continue;
      return { content: item.text, log: [...log.slice(0, i), ...log.slice(i + 1)] };
    }
    return null;
  };

    const recordedTurnIds = new Set<string>();

    const recordTurnOnce = (id: string | null) => {
      if (!id || recordedTurnIds.has(id)) return;
      // An early finish (or a late-arriving trailing chunk) can leave the
      // answer stuck in the log as narration - promote it first.
      mutateTurn((m) => {
        const promoted = promoteLastSpeech(m.content, m.agentLog ?? []);
        return promoted ? { ...m, content: promoted.content, agentLog: promoted.log } : m;
      });
      const bubble = props.chatState.messages.find((m) => m.id === id) ?? getTurn(id)?.assistant;
      if (!bubble || (!bubble.content && !(bubble.agentLog ?? []).length)) return;
      recordedTurnIds.add(id);
      recordAssistantTurn(bubble).catch((e) =>
        console.error("[Agent] Transcript record failed:", e),
      );
    };

    /** Checks after edits: the project's own check command ran on the
     *  agent's Stop hook; its last outcome for this folder goes on the
     *  turn as a notice (readable after the fold, kept in the record). */
    const stampChecks = async (id: string | null, folder: string | null) => {
      if (!id || !folder) return;
      try {
        const r = (await invokeTauri("project_checks_last", { folder })) as
          | { status: string; command: string; summary: string; at: number }
          | null;
        if (!r || r.status === "none" || r.status === "running" || Date.now() / 1000 - r.at > 600) return;
        const text =
          r.status === "passed"
            ? `Checks passed (${r.command}).`
            : r.status === "slow"
              ? `The check took longer than ${Math.round(Number(r.summary) / 60) || 1} minutes and was stopped (${r.command}).`
              : `Checks failed (${r.command}):\n${r.summary}`.trim();
        props.chatState.messages = props.chatState.messages.map((m) =>
          m.id === id && !(m.agentLog ?? []).some((i) => i.id === `checks-${r.at}`)
            ? { ...m, agentLog: [...(m.agentLog ?? []), { id: `checks-${r.at}`, type: "notice" as const, text }] }
            : m,
        );
      } catch {
        /* no checks line - the hook may not have run */
      }
    };

    /** A project turn that ran over 30 s and ended while the window was
     *  not in front: the desktop's own popup, name and summary, never the
     *  reply text. Off with the Settings switch. */
    const notifyIfAway = (id: string | null, failed: boolean) => {
      if (!id || state.mode !== "project") return;
      try {
        if (localStorage.getItem("agent-notify") === "off") return;
        if (document.hasFocus() && !document.hidden) return;
      } catch {
        return;
      }
      setTimeout(async () => {
        const m = props.chatState.messages.find((x) => x.id === id);
        if (!m) return;
        const log = m.agentLog ?? [];
        let first: number | undefined, last: number | undefined;
        for (const item of log) {
          const at = item.type === "action" ? item.action.startedAt : (item as any).at;
          const end = item.type === "action" ? item.action.endedAt : (item as any).endedAt;
          if (typeof at === "number" && (first === undefined || at < first)) first = at;
          if (typeof end === "number" && (last === undefined || end > last)) last = end;
        }
        const ms = first !== undefined ? (last ?? Date.now()) - first : 0;
        if (ms < 30_000) return;
        const ai = props.selectedAi.value.aiConfig?.name ?? "Your AI";
        const folder = (state.folderPath ?? "").split(/[\\/]/).filter(Boolean).pop();
        const mins = Math.round(ms / 60000);
        const took = mins >= 1 ? `${mins} min` : `${Math.round(ms / 1000)} s`;
        try {
          const n = await import("@tauri-apps/plugin-notification");
          let ok = await n.isPermissionGranted();
          if (!ok) ok = (await n.requestPermission()) === "granted";
          if (!ok) return;
          n.sendNotification({
            title: failed ? `${ai} stopped in ${folder ?? "the project"}` : `${ai} finished in ${folder ?? "the project"}`,
            body: `${summaryOf(log) || "Done"} · ${took}`,
          });
        } catch {
          /* no notifications here */
        }
      }, 0);
    };

    /** The way up, on the line above the composer (one door):
     *  which model on this computer does better (when the AI is pinned to
     *  a weaker one), and the plan's online models when the account has
     *  them. Said at the turn's end, or as soon as a second step fails. */
    const offerWayUp = (pending: { turnId: string; model: string; pinned: boolean; entitled: boolean }) => {
      const { turnId: offerTurn, model, pinned, entitled } = pending;
      const pretty = (f: string) => f.replace(/\.gguf$/i, "").replace(/-Q\d[^-]*$/i, "");
      const online = entitled
        ? " Your plan's online models do it in one go."
        : " Online models do it in one go. They are an optional paid service, and everything offline stays free.";
      const say = (bigger?: string) => {
        const lead = state.smallCoderText
          ? state.smallCoderText.replace(/\s*A larger model.*$/s, "")
          : "This model didn't manage the project's tools.";
        const text = bigger
          ? `${lead} ${pretty(bigger)} on this computer does better at project work.${online}`
          : `${lead} Project work goes better on a bigger model.${online}`;
        props.chatState.messages = props.chatState.messages.map((x) => (x.id === offerTurn ? { ...x, projectOffer: { text, bigger, plan: entitled } } : x));
      };
      if (pinned) {
        invokeTauri("agent_best_local")
          .then((best) => say(typeof best === "string" && best && best.toLowerCase() !== model.toLowerCase() ? best : undefined))
          .catch(() => say(undefined));
      } else {
        say(undefined);
      }
    };

    /** A second real red step while the turn still runs: say it now, not
     *  at the end (10-19: a 4B model failed twice by its second minute and
     *  then wrote one file for five more; the line came only after Stop).
     *  Red is a command that printed nothing, a refused tool, a timeout -
     *  never our own faults. Once per session. */
    const midTurnStruggle = () => {
      if (state.struggleShown || state.mode !== "project") return;
      const id = turnId.value;
      const m = id ? props.chatState.messages.find((x) => x.id === id) : undefined;
      if (!m) return;
      const ourFault = (e: string | undefined) =>
        !!e && /was not executed|did not answer|stopped answering|didn't start|not connected/i.test(e);
      const red = (m.agentLog ?? []).filter((i) => i.type === "action" && i.action.status === "failed" && !ourFault(i.action.error)).length;
      if (red < 2) return;
      const aiModel = props.selectedAi.value.aiConfig?.model || "";
      const offline = aiModel === "auto:offline" || aiModel === "auto:my-hardware" || aiModel.toLowerCase().endsWith(".gguf");
      if (!offline) return;
      try {
        if (localStorage.getItem(`project-offer-off:${props.selectedAi.value.id}`) === "1") return;
      } catch {
        /* preference only */
      }
      state.struggleShown = true;
      let entitled = false;
      try {
        entitled = lastKnownEntitled() === "yes";
      } catch {
        /* unknown = no plan */
      }
      uiLog(`[rail] struggle mid-turn: ${red} red step(s), ai ${aiModel}, entitled ${entitled}`);
      offerWayUp({ turnId: m.id, model: aiModel, pinned: aiModel.toLowerCase().endsWith(".gguf"), entitled });
    };

    const finishTurn = (errorText?: string, outcome: "done" | "stopped" | "error" = errorText ? "error" : "done") => {
      // Once per turn: turn_completed (with the informative error) and the
      // RPC response (with a generic "Internal error") both land here.
      const adopted = !!turnId.value && !!getTurn(turnId.value) && isLive(getTurn(turnId.value)!);
      if (!props.chatState.isLoading && !adopted) {
        uiLog("[rail] finishTurn skipped: loading already false");
        return;
      }
      void stampChecks(turnId.value, state.copy?.folder ?? state.folderPath);
      notifyIfAway(turnId.value, !!errorText);
      mutateTurn((m) => {
        for (const i of m.agentLog ?? []) {
          if (i.type === "action" && (i.action.status === "in_progress" || i.action.status === "pending")) {
            uiLog(`[rail] turn end: open ${i.action.toolCallId} task=${i.action.taskId ?? "-"} helper=${i.action.helperId ?? "-"}`);
          } else if (i.type === "thought" && i.endedAt == null) {
            uiLog(`[rail] turn end: open thought ${i.id}`);
          }
        }
        let log = closeThought([...(m.agentLog ?? [])]).map((i) => {
          if (i.type !== "action") return i;
          const open = i.action.status === "in_progress" || i.action.status === "pending";
          // A turn that died mid-command: its foreground steps are over,
          // whatever their logs were saying - the stub must not read
          // "still running" under the error. Backgrounded tasks keep
          // their line; the tailer clears it when the log goes quiet.
          const dropLive = !!errorText && !i.action.waitFor?.length && i.action.liveLine !== undefined;
          if (!open && !dropLive) return i;
          // What the harness has not ended outlives the turn: a backgrounded
          // task, a helper. Their rows keep running until its word comes
          // (or the turn died, when everything ends).
          const outlives =
            (!!i.action.taskId && !i.action.taskDone) ||
            (i.action.icon === "helper" && !!i.action.helperId && !i.action.helperDone);
          if (open && outlives && !errorText) {
            uiLog(`[rail] turn end: ${i.action.toolCallId} outlives the turn (${i.action.taskId ? "task" : "helper"})`);
            return i;
          }
          return {
            ...i,
            action: {
              ...i.action,
              status: open ? (errorText ? ("failed" as const) : ("completed" as const)) : i.action.status,
              ...(open ? { endUnknown: true } : {}),
              liveLine: dropLive ? undefined : i.action.liveLine,
            },
          };
        });
        // A small model struggling shows on the record: two or more steps
        // that ended red (our own faults excluded - a refusal, a server
        // away, a tool that never started), or a tools turn that never got
        // one tool call to work. Said once per session, in plain words,
        // with the way up (field, 2026-09-24). The pinned-smaller case is filled
        // in below, once the best local model is known.
        if (!state.struggleShown) {
          const ourFault = (e: string | undefined) =>
            !!e && /was not executed|did not answer|stopped answering|didn't start|not connected/i.test(e);
          let red = 0;
          let toolOk = false;
          let acted = false;
          for (const i of log) {
            if (i.type !== "action") continue;
            acted = true;
            if (i.action.status === "failed" && !ourFault(i.action.error)) red++;
            if (i.action.icon === "mcp" && i.action.status === "completed") toolOk = true;
          }
          const toolsTurn = state.mode === "tools" && !!state.sessionTools;
          // A tools turn that TRIED a tool and never got one to work is a
          // struggle; one that answered from what it already had (the
          // documents, the conversation) and never went red is not (09-25:
          // a clean summary from the library copies raised the dialog).
          // A turn that used no tool at all and SAID it had none, or could
          // not see the files, gave up without trying (10-19: a 4B model
          // answered "what files are in this folder" from its document
          // library and claimed it had no tools; four were up).
          const spoken = [m.content, ...log.map((i) => ("text" in i ? i.text : ""))].join(" ");
          const gaveUp = !acted && /\b(don'?t|do not|cannot|can'?t|unable to) (have )?(access to|use|see|list|read|run) (the |your |any |my )?(tools?|files?|folders?|director(y|ies)|workspace|file system)|\bno (access to|way to) (the |any )?(tools?|files?|folder)/i.test(spoken);
          const struggled = red >= 2 || (toolsTurn && !toolOk && red >= 1) || gaveUp || state.smallCoder;
          const aiModel = props.selectedAi.value.aiConfig?.model || "";
          const offline = aiModel === "auto:offline" || aiModel === "auto:my-hardware" || aiModel.toLowerCase().endsWith(".gguf");
          let offerOff = false;
          try {
            offerOff = localStorage.getItem(`project-offer-off:${props.selectedAi.value.id}`) === "1";
          } catch {
            /* preference only */
          }
          if (struggled && offline && !offerOff) {
            state.struggleShown = true;
            let entitled = false;
            try {
              entitled = lastKnownEntitled() === "yes";
            } catch {
              /* unknown = no plan */
            }
            // Told as a modal the person cannot miss (a line inside a folded
            // rail went unseen, 09-25). The pinned-smaller case waits for the
            // better model's name below; the rest is said now.
            strugglePending.value = { turnId: m.id, model: aiModel, pinned: aiModel.toLowerCase().endsWith(".gguf"), entitled };
            uiLog(`[rail] struggle: ${red} red step(s), tools turn ${toolsTurn} ok ${toolOk}, gave up ${gaveUp}, small coder ${state.smallCoder}, ai ${aiModel}, entitled ${entitled}`);
          }
        }
        // The turn's last words ARE the answer: promote the last spoken
        // passage into the bubble body (content goes "" -> answer exactly
        // once - it must never shrink). WHEREVER it sits: a turn that speaks
        // its conclusion mid-way and then finishes on silent tool steps used
        // to fold everything into the stub and show nothing until a click.
        let content = m.content;
        const promoted = promoteLastSpeech(content, log);
        if (promoted) {
          content = promoted.content;
          log = promoted.log;
        }
        // The pages the agent read, as sources (the Sources tab and the record).
        const sourcesFromLog = log.flatMap((i) =>
          i.type === "action" && i.action.kind === "fetch" && typeof i.action.detail === "string" && /^https?:\/\//.test(i.action.detail)
            ? [{ url: i.action.detail, title: i.action.labelDone?.replace(/^Read /, "") || i.action.label }]
            : [],
        );
        const sources = m.sources?.length ? m.sources : sourcesFromLog.length ? sourcesFromLog : m.sources;
        return { ...m, isLoading: false, error: errorText ?? m.error, content, agentLog: log, sources };
      });
      // A bubble that never got anything (cancelled before output) is noise.
      const id = turnId.value;
      const empty = !!id && props.chatState.messages.some(
        (m) => m.id === id && m.content === "" && !(m.agentLog ?? []).length && !m.error,
      );
      props.chatState.messages = props.chatState.messages.filter(
        (m) =>
          !(m.id === id && m.content === "" && !(m.agentLog ?? []).length && !m.error),
      );
      recordTurnOnce(id);
      props.chatState.isLoading = false;
      if (id) {
        if (empty) dropTurn(id);
        else endTurn(id, outcome);
      }
      // The engine refused the request for room after all (the window was
      // sized before the load and the card gave less): the same words as
      // a turn that was never sent, in place of the engine's error.
      if (id && state.mode === "project" && (refusedForRoom(errorText) || /API error/i.test(errorText ?? ""))) {
        const refused = refusedForRoom(errorText);
        invokeTauri("agent_room")
          .then(async (short) => {
            const s = short as NoRoom | null;
            if (s) sayNoRoom(props, id, s, s.bigger ? undefined : await projectDoor());
            else if (refused) uiLog("[rail] the engine refused a request for room, and the window reads large enough");
          })
          .catch(() => {});
      }
      // The way up, said once the turn is over on the line above the
      // composer (one door): which model on this computer does
      // better (when the AI is pinned to a weaker one), and the plan's
      // online models when the account has them.
      if (strugglePending.value) {
        const pending = strugglePending.value;
        strugglePending.value = null;
        offerWayUp(pending);
      }
      state.liveStatus = "";
      state.retryStatus = "";
      if (state.status === "working") state.status = "ready";
      if (!errorText) {
        state.lastFinishedAt = Date.now();
        sessionTurns.value++;
        sessionDigest.value = buildResumeDigest(props.chatState.messages);
        // Quit-proof: keep the digest on disk as we go. A cancel or app
        // quit never distills - the NEXT open of this project notices the
        // leftover and catches up.
        if (state.folderPath) {
          keepWaitingNotes(state.folderPath, props.selectedAi.value.aiConfig?.agentPubKey, sessionDigest.value);
        }
      }
      // A turn killed by an overloaded upstream model earns the explicit
      // switch offer - only for Auto AIs (routing owns the pick there; a
      // pinned AI's model is the user's own setting, not ours to swap).
      if (
        errorText &&
        OVERLOAD_RE.test(errorText) &&
        (props.selectedAi.value.aiConfig?.model || "").startsWith("auto:")
      ) {
        invokeTauri("alternate_online_agent")
          .then((r: any) => {
            if (r?.alt) {
              state.overloadOffer = {
                failedName: r.failed_name,
                alt: r.alt,
                altName: r.alt_name,
              };
            }
          })
          .catch(() => {});
      }
    };

    // The check after the work can take minutes, and the session is silent
    // while it runs: say what is going on.
    const checking = "Checking the work..";
    const watchCheck = setInterval(async () => {
      if (state.mode !== "project" || state.status !== "working" || !state.folderPath) return;
      if (state.liveStatus !== "Thinking.." && state.liveStatus !== checking) return;
      const r = (await invokeTauri("project_checks_last", { folder: state.copy?.folder ?? state.folderPath }).catch(() => null)) as { status: string; at: number } | null;
      const on = r?.status === "running" && Date.now() / 1000 - r.at < 700;
      if (on && state.liveStatus === "Thinking..") state.liveStatus = checking;
      else if (!on && state.liveStatus === checking) state.liveStatus = "Thinking..";
    }, 3000);
    cleanup(() => clearInterval(watchCheck));

    const unTurn = await listen<any>("agent-turn", async (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      const err = e.payload?.error;
      const stop = e.payload?.result?.stopReason;
      if (err) {
        // Terminal model errors arrive HERE (the RPC response), with the
        // real reason in message and/or data - billing/auth codes raise
        // the standard card instead of raw provider JSON in the bubble.
        const raw = [
          err.message ? String(err.message) : "",
          err.data ? JSON.stringify(err.data) : "",
        ]
          .filter(Boolean)
          .join(" ");
        const online = raw ? extractOnlineError(raw) : null;
        if (online) {
          props.chatState.error = JSON.stringify(online);
          finishTurn("The online model couldn't continue - details below.");
        } else {
          finishTurn(outOfRoomWords(raw) ?? (err.message ? String(err.message) : "The agent hit an error."));
        }
      } else if (stop === "refusal") {
        // The model itself declined. On an AI that routes automatically and
        // was answered online, the next capable model takes the session and
        // the same question, once for a question; an AI set to one model,
        // or one with nothing else to turn to, says so and stops.
        const auto = (props.selectedAi.value.aiConfig?.model || "") === "auto:online-offline";
        const online = !!state.waitingOn && state.waitingOn !== "your server";
        const again = lastPrompt.value;
        let took: string | null = null;
        if (auto && online && again && !queued.value && declinedPrompt.value !== again) {
          took = ((await invokeTauri("agent_stand_in_after_decline").catch(() => null)) as string | null) || null;
        }
        if (took) {
          declinedPrompt.value = again;
          uiLog(`[rail] the model declined: ${took}`);
          finishTurn(`${took}.`, "done");
          queued.value = again;
        } else {
          finishTurn("The agent declined to continue this task.");
        }
      } else {
        finishTurn(undefined, stop === "cancelled" ? "stopped" : "done");
      }
      // The net: even when finishTurn short-circuited (loading flag already
      // cleared by a stray event), turn end still records the turn.
      recordTurnOnce(turnId.value);
      const q = queued.value;
      if (q && state.status === "ready") {
        queued.value = null;
        // The queued prompt's bubble already exists (typed mid-turn) - but
        // if the interrupted turn streamed its tail into it, give the new
        // prompt a clean one.
        const id = turnId.value;
        const bubble = props.chatState.messages.find((m) => m.id === id);
        if (!bubble || bubble.content !== "" || (bubble.agentLog ?? []).length) {
          const newId = uuidv4();
          turnId.value = newId;
          props.chatState.messages = [
            ...props.chatState.messages,
            {
              id: newId,
              role: "assistant",
              content: "",
              model: props.selectedAi.value.id,
              aiLabel: props.selectedAi.value.label,
              aiImageUrl: props.selectedAi.value.imageUrl || undefined,
              isLoading: true,
              agentTurn: true,
              agentSurface: state.mode === "tools" ? "tools" : "project",
              agentLog: [],
            },
          ];
        } else {
          props.chatState.messages = props.chatState.messages.map((m) =>
            m.id === id ? { ...m, isLoading: true } : m,
          );
        }
        await dispatchPrompt(q);
      }
    });

    // Model-selection failure must be VISIBLE: quietly running the agent on
    // a different model than the AI's face is the one substitution the trust
    // story forbids.
    const unLog = await listen<string>("agent-log", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      if (
        typeof e.payload === "string" &&
        e.payload.startsWith("couldn't set model")
      ) {
        props.chatState.messages = [
          ...props.chatState.messages,
          {
            id: uuidv4(),
            role: "assistant",
            content: "",
            model: props.selectedAi.value.id,
            aiLabel: props.selectedAi.value.label,
            error: `This project's agent couldn't switch to ${props.selectedAi.value.label}'s model and is running on its default instead. (${e.payload})`,
          },
        ];
      }
    });

    // The helper would not open a session, or never answered: the page
    // stops waiting and says so, in the helper's words.
    const unStartFailed = await listen<{ reason: string }>("agent-start-failed", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      if (state.status !== "starting") return;
      const reason = e.payload?.reason || "The project helper would not open a session.";
      state.status = "stopped";
      state.statusNote = reason;
      // Said in the conversation: nothing else on the page shows it.
      props.chatState.messages = [
        ...props.chatState.messages,
        {
          id: uuidv4(),
          role: "assistant",
          content: "",
          model: props.selectedAi.value.id,
          aiLabel: props.selectedAi.value.label,
          error: `This project could not be opened for work. ${reason} Close the project and open it again to try once more.`,
        },
      ];
      uiLog(`[agent] the session did not start: ${String(e.payload?.reason || "").slice(0, 200)}`);
    });
    const unExit = await listen<{ code: number | null }>("agent-exit", (e) => {
      if (!ownsAgentSession(ownerId.value)) return;
      const wasOpen = state.folderPath !== null;
      const midTurn = props.chatState.isLoading || (!!turnId.value && !!getTurn(turnId.value) && isLive(getTurn(turnId.value)!));
      state.status = wasOpen ? "stopped" : "idle";
      state.statusNote = wasOpen
        ? `The agent stopped (code ${e.payload?.code ?? "?"}).`
        : "";
      queued.value = null;
      // A card must never sit there looking answerable after its agent died.
      if (state.pendingPermissionId !== null) {
        const requestId = state.pendingPermissionId;
        state.pendingPermissionId = null;
        props.chatState.messages = props.chatState.messages.map((m) =>
          m.agentLog?.some((i) => i.type === "permission" && i.permission.requestId === requestId)
            ? {
                ...m,
                agentLog: m.agentLog.map((i) =>
                  i.type === "permission" && i.permission.requestId === requestId
                    ? {
                        ...i,
                        permission: {
                          ...i.permission,
                          state: "expired" as const,
                          answeredAt: new Date().toISOString(),
                          via: "expired" as const,
                        },
                      }
                    : i,
                ),
              }
            : m,
        );
      }
      if (midTurn) {
        finishTurn(wasOpen ? "The agent stopped before finishing." : undefined);
      }
    });

    listening.value = true;
    void adoptLiveTurn$();

    const unlistenAll = () => {
      window.removeEventListener(PERMISSION_ANSWER_EVENT, onPermissionAnswer);
      unReady();
      unUpdate();
      unPermission();
      unPermissionAuto();
      unDecided();
      unHint();
      unRoute();
      unTiming();
      unProgress();
      unTurn();
      unLog();
      unExit();
      unStartFailed();
    };
    cleanup(() => {
      // The page's own hooks go with the page.
      window.removeEventListener("yoai-agent-interject", onInterject);
      window.removeEventListener("yoai-agent-stop-task", onStopTask);
      listening.value = false;
      // A turn this hook owns keeps its listeners until it ends or another
      // page takes it over - the turn's loop lives here (step 1b).
      const me = ownerId.value;
      const stillMine = () => {
        const id = turnId.value;
        return ownsAgentSession(me) && !!id && !!getTurn(id) && isLive(getTurn(id)!);
      };
      if (!stillMine()) {
        unlistenAll();
        return;
      }
      uiLog(`[turns] page left mid-turn ${turnId.value?.slice(0, 8)}: its listeners stay up`);
      const onTurns = () => {
        if (stillMine()) return;
        window.removeEventListener(TURNS_EVENT, onTurns);
        unlistenAll();
        uiLog(`[turns] listeners of the left page released`);
      };
      window.addEventListener(TURNS_EVENT, onTurns);
    });
  });

  /** Undo every file change of one finished agent turn (the agent's hunk
   *  tracker rejects the turn's hunks: edits reverted, created files
   *  removed, deleted files restored). Marks the turn and says so on its
   *  rail, in the record. */
  const undoTurn$ = $(async (messageId: string) => {
    const m = props.chatState.messages.find((x) => x.id === messageId);
    if (!m || m.undone) return;
    if (typeof m.promptIndex !== "number") {
      props.chatState.messages = props.chatState.messages.map((x) =>
        x.id === messageId
          ? { ...x, agentLog: [...(x.agentLog ?? []), { id: uuidv4(), type: "notice" as const, text: "Couldn't undo: this turn's changes are not tracked (the project session was started by an older agent)." }] }
          : x,
      );
      return;
    }
    try {
      const n = Number(await invokeTauri("agent_undo_turn", { promptIndex: m.promptIndex })) || 0;
      window.dispatchEvent(new Event(COPY_CHANGED_EVENT));
      // The project's changes say it was undone, also on another device.
      const agentKey = props.selectedAi.value.aiConfig?.agentPubKey;
      const conversation = props.chatState.conversationHash;
      // A message sent while the AI worked left the turn in more than one
      // reply, and Undo put back all of it.
      const parts = props.chatState.messages.filter((x) => x.role === "assistant" && x.promptIndex === m.promptIndex && x.transcriptHash);
      for (const part of agentKey && conversation ? parts : []) {
        void invokeTauri("record_undone", { agentKey, conversationHash: conversation, targetHash: part.transcriptHash }).catch((e) => uiLog(`[changes] the undo is not in the record: ${e}`));
      }
      const turnFiles = turnFilesOf(props.chatState.messages.filter((x) => x.role === "assistant" && x.promptIndex === m.promptIndex).map((x) => x.turnFiles));
      const after = turnFiles ? ((await invokeTauri("project_turn_undone", { ...turnFiles }).catch((e) => void uiLog(`[changes] the files were not looked at after the undo: ${e}`))) as AfterUndo | undefined) ?? null : null;
      const nothing = n === 0 && !!after && after.left.length + after.stays.length > 0;
      props.chatState.messages = props.chatState.messages.map((x) =>
        x.id === messageId ? { ...x, undone: !nothing, agentLog: [...(x.agentLog ?? []), { id: uuidv4(), type: "notice" as const, text: undoneWords(n, after) }] } : x,
      );
    } catch (e) {
      const text = typeof e === "string" ? e : "Couldn't undo this turn.";
      props.chatState.messages = props.chatState.messages.map((x) =>
        x.id === messageId ? { ...x, agentLog: [...(x.agentLog ?? []), { id: uuidv4(), type: "notice" as const, text }] } : x,
      );
    }
  });

  return {
    agentState: state,
    openToolsSession$,
    undoTurn$,
    openFolder$,
    discardCopy$,
    closeFolder$,
    sendPrompt$,
    prepareTurn$,
    discardPreparedTurn$,
    resendLast$,
    cancelTurn$,
    respondPermission$,
    answerPermissionByReply$,
    acceptOverloadOffer$,
    dismissOverloadOffer$,
    setPermissionMode$,
  };
}
