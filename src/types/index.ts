// Core type definitions for Desktop app

export interface Archetype {
  id: string;
  name: string;
  description: string;
  systemPromptTemplate: string;
  starterMessages: string[];
  thumbnailPath: string;
  category: string;
  tags: string[];
  defaultThumbnailUrl: string | null;
}

export interface UserDefinedAI {
  id: string;
  name: string;
  description: string;
  baseArchetypeId: string;
  model: string;  // e.g., "phi-3-mini-q4.gguf" (local model filename)
  systemPrompt: string;
  emoji?: string;  // Emoji to represent the AI (e.g., "🤖")
  askBlurb?: string;  // Custom text shown after AI name in input (e.g., "about marketing strategies")
  status: 'active' | 'inactive' | 'archived';  // 'archived' = retired but its signed transcripts + agent are kept
  lengthDisposition?: LengthDisposition;  // resting length lean (soft, not a cap)
  defaultMode?: TurnMode;  // the turn mode this AI defaults to (chat unless e.g. a report/coding AI)
  useEmojis?: boolean;  // Whether to use emojis in responses
  skills?: string[];  // skills chosen for this AI (none unless chosen)
  mcp?: string[];  // MCP servers (Add-ons > Tools) this AI carries into project sessions
  mcpOff?: string[];  // carried tools switched off (the chip by the message field); still "used by" this AI
  skillsOff?: string[];  // carried skills switched off the same way
  /** Advanced generation settings for this AI (fields unset = model default). */
  sampling?: { temperature?: number; topP?: number; minP?: number; repeatPenalty?: number };
  /** May this AI reach the web (read pages on this computer; search on a plan with online models)?
   *  On unless turned off - "offline only" is about which models answer, not about the web. */
  webAccess?: boolean;
  /** "Share memory with this AI", for an AI that runs online: what memory finds for a question
   *  goes with the message unless this is turned off. On unless turned off. */
  memoryOnline?: boolean;
  /** The one line about memory and an online AI has been shown for this AI. */
  memoryOnlineLineSeen?: boolean;
  agentPubKey?: string;  // Holochain agent public key (set on first provisioning)
  /** The AI's address on the person's network: the first agent key it ever had. Every device of the
   *  person lists this AI's conversations at this key; each device's own agent (agentPubKey) writes
   *  there. Stamped once at first provisioning; carried across devices and restores; never edited. */
  foundingKey?: string;
  /** Set on a twin of another AI (two starters that are one AI to the
   *  person): the founding key of the AI it is folded into. Per device,
   *  computed by the config sync; such an AI is stored but never listed. */
  foldedInto?: string;
  /** The person's answer about an AI that looks like this one (config_sync.rs): the founding key
   *  of the AI it is one with, the founding keys of AIs it is NOT one with, and when that was
   *  said. Written by the backend on "Merge them" / "Keep both"; travels to the other devices. */
  mergedWith?: string;
  apartFrom?: string[];
  pairAnswerAt?: number;
  /** ms epoch of the person's last edit to this AI (never set by seeding or by key changes) - the
   *  newest edit wins when the same AI is edited on two devices. */
  updatedAt?: number;
  /** Which starter slot (1-3) this AI was seeded into on this install - stamped once, never edited.
   *  Names and personalities change (the Work set, the wizard), so this is the only stable way to
   *  fold one install's starters into another's when the person signs in on a second device. */
  seedSlot?: 1 | 2 | 3;
  /** ms epoch when this install seeded the starter - stamped once, never edited. Of two installs'
   *  starters that have never been talked to, the one seeded first is the identity's AI; the
   *  other gives way to it. Absent on starters seeded before the stamp existed (the earliest). */
  seededAt?: number;
  archivedAt?: number;  // ms epoch when the AI was archived (set on archive, cleared on restore)
}

export interface CreateUserAiData {
  name: string;
  baseArchetypeId: string;
  systemPrompt: string;
  description: string;
  lengthDisposition: LengthDisposition;
  defaultMode?: TurnMode;
  model: string;
  emoji?: string;
  askBlurb?: string;
  useEmojis?: boolean;
  skills?: string[];
  mcp?: string[];
  sampling?: { temperature?: number; topP?: number; minP?: number; repeatPenalty?: number };
}

export interface UpdateUserAiData {
  name?: string;
  baseArchetypeId?: string;
  systemPrompt?: string;
  description?: string;
  lengthDisposition?: LengthDisposition;
  defaultMode?: TurnMode;
  model?: string;
  emoji?: string;
  askBlurb?: string;
  useEmojis?: boolean;
  skills?: string[];
  mcp?: string[];
  mcpOff?: string[];
  skillsOff?: string[];
  webAccess?: boolean;
  sampling?: { temperature?: number; topP?: number; minP?: number; repeatPenalty?: number };
}

/** The AI's Response Length. Shown as Auto, Short and Detailed. Auto is
 *  stored as 'balanced'; 'conversational' (the default until 0.9.8, when it
 *  was shown as Short) is read as Auto too, so nothing stored is rewritten
 *  and a device on an earlier release still reads every value. A Short
 *  chosen from 0.9.8 on is 'short'. See `lengthSetting`. */
export type LengthDisposition = 'conversational' | 'balanced' | 'short' | 'thorough';

/** What kind of answer this one turn is. Drives the thinking/structure ceremony.
 *  Set by the sparkle action (explicit) → classifier (optional) → 'chat'. */
export type TurnMode = 'chat' | 'report' | 'code';

/** A selectable disposition in the Edit-AI dropdown. */
export interface ResponseLengthOption {
  id: LengthDisposition;
  name: string;
  description: string;
  maxTokens: number;  // generous ceiling so nothing truncates; length is shaped by prompt, not this
}

export interface LocalModel {
  name: string;
  size: string;
  modified_at: string;
  size_bytes: number;
  parameter_size: string;  // e.g., "3B", "7B"
  quantization: string;    // e.g., "Q4_0"
  /** Set when the file does not read as a model (incomplete or corrupted
   *  download): the reason. Listed so it can be deleted, never offered. */
  damaged?: string;
  /** A sharded model: how many files make it up (`name` is the first). */
  shard_count?: number;
  /** The registered speed-up (speculative-decoding) file beside this model. */
  draft?: string;
  /** sha256 of the file once the app has hashed it; compared with the catalog's pin. */
  sha256?: string;
}

export type AppMode = 'local' | 'cloud';

/** An OpenAI multimodal content part — text or an image (as a data URL). */
export type ContentPart =
  | { type: 'text'; text: string }
  | { type: 'image_url'; image_url: { url: string } };

export interface ChatMessage {
  role: 'user' | 'assistant';
  /** Plain string for text turns; a content-part array for image (vision) turns. */
  content: string | ContentPart[];
}

/** An image attached to a chat turn, read as a base64 data URL for vision. */
export interface AttachedImage {
  filename: string;
  dataUrl: string;
  sizeBytes: number;
}

/** What a turn changed: each file with its fingerprint before and after. */
export interface TurnFiles {
  top: string;
  files: { path: string; was: string | null; now: string | null }[];
}

export interface Message {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  /** The records sequence of a resumed turn - a search hit scrolls to it. */
  sequence?: number;
  /** Data-URL images attached to a user turn — shown in the bubble and kept in
   *  the conversation so follow-up questions can still reference them. */
  images?: string[];
  /** Names of documents attached to a user turn (PDF, spreadsheet, text).
   *  Their extracted text goes to the model as context, NEVER into the
   *  bubble - the bubble shows a file chip per name instead. */
  attachedFiles?: string[];
  model: string; // AI id (e.g. 'veebo', 'local-123') or 'user' for user messages
  thinking?: string;
  isLoading?: boolean;
  /** The user stopped this reply - shown and recorded as far as it got. */
  stopped?: boolean;
  /** The reply ran out of room before it was finished, also after it was asked to go on. */
  ranOut?: boolean;
  /** Why Verify sources could not run, or that it matched nothing. */
  groundingNote?: string;
  error?: string | null;
  aiLabel?: string;
  aiImageUrl?: string | null;
  statusText?: string; // Custom status text like "Model loading, please wait..."
  /** Waiting its place in line: another AI's local reply is written first. */
  queued?: boolean;
  /** The question needed the web (a page it named, or current information) while this AI's
   *  web access is off - the reply carries the one-line offer to turn it on. */
  needsWeb?: 'page' | 'live';
  /** The question needed live information and this AI could not look it up (Offline Only,
   *  or no plan): true = the offer above the composer; false = offered once, then dismissed. */
  liveOffer?: boolean;
  /** Project work on a model this computer runs gave up (steps went red, or it answered a question
   *  about the folder without reading it): the one line above the composer with the way up. */
  projectOffer?: { text: string; bigger?: string; plan: boolean; get?: { filename: string; label: string; sizeGb: number } };
  /** An AI pinned to an online model that failed before its first word: the
   *  error line offers this model, from another provider, one tap away. */
  altModel?: { model: string; name: string };
  /** What the research step did for this reply ("That page had little to read, so I looked at 2 more pages on the site."). */
  webNote?: string;
  /** One page was not enough and the Build helper is not installed: the reply carries the one-line offer. */
  buildOffer?: boolean;
  /** Pages were read by the chat itself and the Build helper is installed: "Dig deeper" hands the question to the agent. */
  digDeeper?: boolean;
  /** Memory gave this reply only the closest of what it found and the
   *  reply used none of it: "Look further" asks the question (kept here)
   *  again with everything found. */
  lookFurther?: { question: string };
  /** This reply answers a press of "More detail" (the button is not offered on it again). */
  moreDetail?: boolean;
  turnMode?: TurnMode; // the mode this message was generated under — drives thinking-window presentation + live-thinking gate
  turnModeAuto?: boolean; // true when turnMode was chosen by the classifier (not a sparkle/default) — for the auto badge
  /** True when this turn routed to a web-search model: it researches for a
   *  long stretch (often 30-60s) before any text, so the status line says
   *  "Searching the web" instead of a generic "thinking". */
  searchingWeb?: boolean;
  // OwnServer-only properties (unused in Desktop, but needed for TypeScript compatibility)
  tokens?: { prompt_tokens?: number; completion_tokens?: number; total_tokens?: number; tokens_per_second?: number; prompt_per_second?: number; engine?: string };
  sources?: any[];
  /** Documents from the AI's own library whose passages were GIVEN to the
   *  model for this reply (not proof it used them). `texts` = the passages
   *  themselves, kept in memory for this session only; the record keeps
   *  names and counts. */
  library?: LibraryDocGiven[];
  /** The AI's document listing (names, one-line descriptions) rode with the
   *  prompt, whether or not any passage text did. Live only. */
  docsGiven?: boolean;
  /** Source-grounding: an answer's claims anchored to document quotes/spans (+
   *  image links), computed after the reply and shown in this message's Sources
   *  panel. Same shape recorded in the transcript provenance. */
  grounded?: {
    kind: "document" | "image";
    doc_sha256: string;
    doc_name?: string;
    claim?: string;
    quote?: string;
    span?: [number, number] | null;
  }[];
  /** True while the background source-grounding pass runs (a full local
   *  inference — can take many seconds), so the UI can show "verifying sources…"
   *  instead of an unexplained gap before the Sources button appears. */
  groundingPending?: boolean;
  /** Context stashed when auto-grounding is OFF, so the on-demand "Verify
   *  sources" button can run the pass for this answer. In-memory (this session)
   *  only — not recorded. */
  groundingSource?: { documentText: string; docSha256: string; docName?: string };
  /** This message's transcript action-hash hex (once recorded), so on-demand
   *  grounding can be persisted as an annotation linked to it. */
  transcriptHash?: string;
  /** What another model said about the changes this reply made, as kept
   *  with it (utils/review.ts). */
  review?: import("../utils/review").KeptReview;
  /** Routing receipt: the model that actually served this assistant turn
   *  (gguf filename, "online:<id>", or "external:<id>"). Drives the hover
   *  strip under the reply. */
  servedBy?: string;
  /** Every model that served a project turn, when more than one did. */
  servedByAll?: string[];
  /** It was done in a copy of the project (read back from its record). */
  inCopy?: boolean;
  /** Why the router picked servedBy (Auto modes only; undefined = the user
   *  picked the model). */
  routingReason?: string;
  /** What memory the AI was given for this turn ("Memory: 3 rules, 12 facts"). */
  memoryLine?: string;
  /** What memory gave this reply, as recorded with it. */
  given?: Record<string, unknown>;
  /** The line this reply gets under it (see `ReplyLine` in utils/memory). */
  givenLine?: import("../utils/memory").ReplyLine;
  /** The passages given, as text. In memory only, never recorded. */
  givenLive?: string[];
  /** Quotations in the reply that are in nothing it was given. */
  quotesNotGiven?: string[];
  /** The classified routing task at send time — reused when the user retries
   *  this turn online or on device. */
  routingTask?: string;
  originalUserMessageContent?: string;
  /** The reply bubble of a folder-agent turn (ONE per turn). Skips
   *  ChatMessage's per-bubble min-height reservation - the agent turn
   *  reserves scroll space with one turn-scoped spacer instead. */
  agentTurn?: boolean;
  /** Which surface the turn ran on: a project folder, or a tools session in chat. */
  agentSurface?: 'project' | 'tools';
  /** The agent turn's working log, rendered as the work rail inside the
   *  reply bubble (steps + narration + thoughts + permissions, in true
   *  order). `content` holds only the text the AI is currently saying -
   *  which, at turn end, IS the final answer. */
  agentLog?: AgentLogItem[];
  /** Agent turns: the prompt number the agent gave this turn (from 0) -
   *  the key for undoing its file changes. */
  promptIndex?: number;
  /** Agent turns: this turn's file changes were undone. */
  undone?: boolean;
  /** The files it changed, as its record has them: what "Undo" looks at
   *  after. Only while the page is open. */
  turnFiles?: TurnFiles;
  /** Skills whose instructions rode with this chat turn (proof on the turn). */
  skills?: string[];
  /** Turn-level stats from the agent's turn_completed usage - drives the
   *  collapsed stub ("6 steps - 5 files - 40s") and the Tokens panel. */
  agentStats?: { durationMs?: number; modelCalls?: number };
  /** Every permission decision of the turn, compactly (see PermissionLedger). */
  permissionLedger?: PermissionLedger;
  /** An agent permission request (folder open). Renders as an inline card;
   *  once answered it collapses to a one-line receipt. */
  agentPermission?: AgentPermission;
}

/** One entry in an agent turn's working log.
 *  `id` is assigned ONCE at creation and preserved through every update -
 *  it is the render key. Index keys made Qwik re-match elements across
 *  item types during the turn's rapid inserts, mis-nesting rows into each
 *  other's flex buttons (labels wrapping word-by-word, text over text). */
export type AgentLogItem = { id: string } & (
  | { type: 'action'; action: AgentAction }
  /** Text the AI said mid-work, superseded by later activity - shown muted
   *  inside the box, without bubble chrome. */
  | { type: 'narration'; text: string; at?: number }
  /** An app-side note about the work that must stay readable after the
   *  rail folds (e.g. a picture the model could not look at, and why).
   *  Shown in the flow and under the collapsed stub; kept in the record. */
  | { type: 'notice'; text: string }
  /** Model reasoning (agent_thought_chunk). Shown only when the user turns
   *  on the thinking view. */
  | { type: 'thought'; text: string; at?: number; endedAt?: number }
  /** A permission ask at its true position in the work. Pending = the full
   *  card; answered = its receipt line. */
  | { type: 'permission'; permission: AgentPermission }
  /** The agent's live task plan (ACP plan updates). Each update replaces
   *  the entries wholesale; the item keeps its place in the log. */
  | { type: 'plan'; entries: AgentPlanEntry[] }
);

/** One task in the agent's plan checklist. */
export interface AgentPlanEntry {
  content: string;
  priority?: 'high' | 'medium' | 'low';
  status: 'pending' | 'in_progress' | 'completed';
}

/** One tool action inside an agent turn's working log. */
export interface AgentAction {
  toolCallId: string;
  /** Humanized: "Reading package.json", "Running npm test". */
  label: string;
  /** ACP/x.ai tool kind: read | edit | list | search | execute | fetch... */
  kind?: string;
  status: 'pending' | 'in_progress' | 'completed' | 'failed';
  /** A command's non-zero exit when it still printed output (the last
   *  command of a chain failing, `git status` outside a repo): shown on
   *  the row, not a failed step. */
  exitCode?: number;
  /** The turn ended while it ran: how it ended itself is not known. */
  endUnknown?: boolean;
  /** A read the tool turned away for size, in the tool's own words (how
   *  much there was, how much fits): the AI was told to read a smaller
   *  part and carries on, so the row says so and is not a failed step. */
  tooLarge?: string;
  /** A remember step: whose memory it went into, and for "ai" which AI. */
  memoryScope?: 'person' | 'ai' | 'project';
  memoryOwner?: string;
  /** File paths this action touched (feeds the changed-files viewer). */
  locations?: string[];
  /** The full input (path, command...) for the expanded view. */
  detail?: string;
  /** Result preview (directory tree, file text, command output). */
  output?: string;
  /** Total line count of the result, for the "· 84 lines" hint. */
  outputLines?: number;
  /** Edit result as a real diff (ACP diff content). `lines` render the
   *  colored view live; only the counts survive into the transcript. */
  diff?: AgentActionDiff;
  /** The latest line of a background task's live log (tailed from the
   *  agent's terminal logs while the turn runs). Display-only - never
   *  persisted. */
  liveLine?: string;
  /** For a wait step: the tool-call ids of the backgrounded tasks it is
   *  blocked on - the terminal logs the tailer should read for it. */
  waitFor?: string[];
  /** The label once the step is done: "Read package.json". */
  labelDone?: string;
  /** The rail's icon kind (actionLabels.ts). */
  icon?: string;
  /** The tool's wire name, kept so the icon table works on reopen. */
  name?: string;
  /** The MCP server behind a `use_tool` call. */
  server?: string;
  /** Wall-clock start and end, ms since the epoch. */
  startedAt?: number;
  endedAt?: number;
  /** The last line a background task printed - kept in the record (200
   *  chars) so a reopened turn still says what the task last did. */
  lastLine?: string;
  /** Why a failed step failed, from what the agent returned (500 chars). */
  error?: string;
  /** The helper (subagent) this step ran inside, when it did. */
  parent?: string;
  /** For a helper step: the harness's id for the helper it started, once
   *  the helper's session is known, and whether that helper has finished. */
  helperId?: string;
  helperDone?: boolean;
  /** For a backgrounded command: the harness reported the task ended. */
  taskDone?: boolean;
  /** A named glyph for the icon (a skill's own), when the step has one. */
  glyph?: string;
  /** For a backgrounded command: the task id the harness printed in its
   *  result; waits and kills name the task by this id. */
  taskId?: string;
  /** How specific the label is (actionLabels.ts); live only, never saved. */
  specificity?: number;
}

export interface AgentActionDiff {
  path: string;
  added: number;
  removed: number;
  /** The text is the whole file, not a part of it. */
  whole?: boolean;
  lines?: import('../utils/lineDiff').DiffLine[];
}

/** The exact thing the agent asked to do, straight from the ACP toolCall -
 *  rendered verbatim on the card, never paraphrased. */
export interface AgentPermission {
  requestId: number;
  /** The tool call this ask belongs to - on Allow, the rail grows the
   *  step immediately (the agent stays silent while executing). */
  toolCallId?: string;
  title: string;
  /** ACP tool kind (drives the verb header + icon). */
  kind?: string;
  /** The exact command for execute asks - shown whole, never truncated. */
  command?: string;
  /** The AI's own words for why it wants to run the command. */
  why?: string;
  /** The address of a page the app's own reader would open. */
  page?: string;
  /** The exact payload for tool asks with no command - e.g. the NOTE the
   *  agent wants to remember. Shown verbatim on the card. */
  detail?: string;
  /** The edit shown as a real diff (collapsed preview + "show all"). */
  diff?: AgentActionDiff;
  locations?: string[];
  /** The command is nothing but a download from this one site (the app
   *  read it, strictly): the card can offer to stop asking for the site. */
  downloadHost?: string;
  options: { optionId: string; name: string; kind?: string }[];
  state: 'pending' | 'answered' | 'expired';
  /** One-line receipt after answering, e.g. "Allowed: npm install - once". */
  receipt?: string;
  /** Structured outcome, recorded with the turn so a grant can be audited
   *  as data, not parsed out of the receipt line. */
  decision?: 'allow' | 'reject';
  /** once = this ask only; always = the agent persists the grant for this
   *  folder (its own store, outside the record). */
  scope?: 'once' | 'always';
  /** The ACP option kind that was selected (allow_once, allow_always, ..). */
  optionKind?: string;
  /** ISO time the ask was answered or expired. */
  answeredAt?: string;
  /** How it was answered: a card button, a typed reply (= decline once),
   *  the app's own policy (auto), or never (expired with the turn). */
  via?: 'button' | 'reply' | 'auto' | 'expired';
  /** For via "auto": which judge allowed it - the harness's routine
   *  fast path, its rule-based classifier, a model, or the app's own policy. */
  autoReason?: 'fast_path' | 'heuristic' | 'model' | 'app_policy' | 'always';
  /** Why an ask reached the user while Auto was on (from the harness's
   *  prompt trigger on the request) - shown on the card. */
  promptReason?: string;
  /** The entry of the project's "Always ask me before" list that made it ask. */
  askedFirst?: string;
  /** Allowing this command for good also covers it with more after it. */
  coversMore?: boolean;
  /** Asked in a project, which has such a list (an AI's tools in chat have none). */
  inProject?: boolean;
  /** The project was on Everything when this was asked. */
  everything?: boolean;
}

/** Compact per-turn ledger of EVERY permission decision the harness made -
 *  including the ones no card ever showed (reads allowed by policy, grants
 *  the user made earlier). Recorded with the turn; not rendered row by row. */
export interface PermissionLedger {
  /** Decisions by reason, e.g. { static_allowlist: 40, auto_fast_path: 12 }. */
  byReason: Record<string, number>;
  /** Total decisions this turn. */
  total: number;
  /** How many were auto-approved (fast path or classifier) vs prompted. */
  autoApproved: number;
  prompted: number;
  /** The permission mode the harness reported for the turn. */
  mode?: string;
}

export type ChatAction = 'Write a report...' | 'Write code...' | null;

export interface AttachedFile {
  filename: string;
  path: string;
  sizeBytes: number;
  content: string;
  truncated: boolean;
  estimatedTokens: number;
}

export interface SelectedAiModel {
  id: string;
  label: string;
  imageUrl?: string | null;
  aiConfig: UserDefinedAI;
}

// Holochain transcript types
export interface HolochainConversation {
  hash: string;
  ai_personality_id: string;
  ai_personality_name: string;
  model_used: string;
  started_at: number;
  /** When a turn was last recorded (micros); absent for conversations not
   *  continued since this existed - order by it, falling back to started_at. */
  last_active_at?: number | null;
  title: string | null;
  /** External app that drove this conversation over the API (null = in-app). */
  source?: string | null;
  /** Agent (generation) whose chain holds this conversation — pass this
   *  to getTranscript, not the AI's current agent key. */
  agent_key: string;
}

export interface HolochainTokenUsage {
  prompt_tokens: number;
  completion_tokens: number;
  total_tokens: number;
  tokens_per_second: number | null;
}

export interface HolochainTranscriptEntry {
  hash: string;
  role: string;
  content: string;
  sequence: number;
  timestamp: number;
  model: string;
  thinking: string | null;
  tokens: HolochainTokenUsage | null;
  // Provenance (recorded from Phase A+; null on older entries)
  /** Reply stopped by the user - recorded as far as it got. */
  stopped?: boolean | null;
  /** The reply ran out of room before it was finished. */
  ran_out?: boolean | null;
  sources?: { url: string; title: string }[] | null;
  /** Library documents given for this reply (names and counts). */
  library?: LibraryDocGiven[] | null;
  system_prompt?: string | null;
  mode?: string | null;
  attachments?: { bytes: number; sha256: string; content?: string | null } | null;
  images?: {
    filename: string;
    mime: string;
    bytes: number;
    sha256: string;
    content?: string | null;
  }[] | null;
  grounded?: {
    kind: "document" | "image";
    doc_sha256: string;
    doc_name?: string | null;
    claim?: string | null;
    quote?: string | null;
    span?: [number, number] | null;
  }[] | null;
  /** The result of "Review changes" on this reply (utils/review.ts). */
  review?: unknown;
  runtime?: { app_version: string; online: boolean; max_tokens?: number | null } | null;
  routing_reason?: string | null;
  routing_task?: string | null;
  /** What memory gave the reply: the search's report and pointers to the
   *  exchanges (never their text). Null on replies from before it was kept. */
  given?: Record<string, unknown> | null;
  /** The line the reply gets under it, worked out from that record. */
  given_line?: import("../utils/memory").ReplyLine | null;
  /** Agent turn: the working log ({ items, stats }) - restores the rail on
   *  resume. Client-side schema; old entries read back null. */
  agent_log?: { items?: AgentLogItem[]; stats?: Message['agentStats']; surface?: 'project' | 'tools'; changes?: { copy?: string } } | null;
  /** Workspace folder the turn worked in. */
  folder_path?: string | null;
}

/** One library document given to the model for a reply. */
export interface LibraryDocGiven {
  doc_id: string;
  name: string;
  passages: number;
  best: number;
  /** In memory only (never recorded): the passages as the model saw them. */
  texts?: string[];
  /** Which passages of the document were given, by their number in it. */
  idx?: number[];
  /** The day the document's file last changed (seconds). */
  asOf?: number;
}
