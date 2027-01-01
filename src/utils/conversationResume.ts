/**
 * Conversations are places, not documents: every conversation can be
 * re-entered. Resume = load the transcript by conversation hash, rebuild
 * the message list, keep appending to the same hash - the Holochain store
 * as living navigation.
 */
import { v4 as uuidv4 } from "uuid";
import { keptReview } from "./review";
import { getConversations, getConversationsCached, getConversationTextPage, getCopyTranscript, readTranscript, tooLongFor, type ConversationText, type ConversationTextEntry } from "./holochainTranscripts";
import type {
  HolochainConversation,
  HolochainTranscriptEntry,
  Message,
  SelectedAiModel,
} from "../types";

export interface ConversationListItem {
  conversation: HolochainConversation;
  /** Display title: rename override, else the stored title, tag-stripped. */
  title: string;
  /** The local AI this conversation belongs to (matched by agent key). */
  aiId: string;
  aiLabel: string;
  aiImageUrl?: string | null;
  /** Workspace folder this conversation worked in (client map for now). */
  folderPath?: string;
}

/** What the list orders by: the last recorded turn, else when it started
 *  (conversations not continued since last-activity tracking began). */
/** The device id a `copy:<device>` source names: the conversation is held
 *  here only as the Vault's copy of that device's backup, read-only until
 *  its records arrive (the design notes §3.3). */
export function copiedFromDevice(c: Pick<HolochainConversation, "source">): string | null {
  return c.source?.startsWith("copy:") ? c.source.slice("copy:".length) : null;
}

export function lastActiveAt(c: HolochainConversation): number {
  return c.last_active_at ?? c.started_at;
}

/** Titles come from raw first messages - agent-formatted ones carry tags
 *  like <user_query>. Strip markup, collapse whitespace. */
export function sanitizeTitle(raw?: string | null): string {
  const clean = (raw ?? "")
    .replace(/<[^>]*>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  return clean.length > 80 ? clean.slice(0, 80) + "..." : clean || "Conversation";
}

/** All conversations across every provisioned AI, most recently active first. */
export async function listAllConversations(
  ais: SelectedAiModel[],
  /** With the ones other programs held through the API: records, not places. */
  everyRecord = false,
): Promise<ConversationListItem[]> {
  const out: ConversationListItem[] = [];
  await Promise.all(
    ais
      .filter((ai) => ai.aiConfig?.agentPubKey)
      .map(async (ai) => {
        // One sick cell must never hold the whole list hostage - a zome
        // read that outlives 20s yields an empty slot for that AI this
        // pass (seen live: a cell timing out reads at 60s apiece kept
        // the drawer on "Loading" forever).
        const conversations = await Promise.race([
          getConversations(ai.aiConfig.agentPubKey!, undefined, "conversations drawer"),
          new Promise<never>((_, reject) =>
            setTimeout(() => reject(new Error("conversation read timed out")), 20000),
          ),
        ]).catch((e) => {
          console.warn(`[Conversations] ${ai.label}'s records are slow to answer:`, e);
          return [] as Awaited<ReturnType<typeof getConversations>>;
        });
        for (const conversation of conversations) {
          // External-API conversations (source set - e.g. the Build agent's
          // own model calls through the local server) are records, not
          // places - they live on the Memory page, not here. Imported
          // history is the exception: an adopted conversation IS a place -
          // the user can pick up where they left off with their old app.
          if (!everyRecord && conversation.source && !conversation.source.startsWith("import:") && !conversation.source.startsWith("copy:")) continue;
          out.push({
            conversation,
            title:
              getConversationTitleOverride(conversation.hash) ??
              sanitizeTitle(conversation.title),
            aiId: ai.id,
            aiLabel: ai.label,
            aiImageUrl: ai.imageUrl,
            folderPath: getConversationFolder(conversation.hash),
          });
        }
      }),
  );
  out.sort((a, b) => lastActiveAt(b.conversation) - lastActiveAt(a.conversation));
  return out;
}

/** The cached view of the same list - instant (local encrypted files),
 *  served while live reads are slow or the conductor is starting. */
export async function listAllConversationsCached(
  ais: SelectedAiModel[],
  everyRecord = false,
): Promise<ConversationListItem[]> {
  const out: ConversationListItem[] = [];
  await Promise.all(
    ais
      .filter((ai) => ai.aiConfig?.agentPubKey)
      .map(async (ai) => {
        const conversations = await getConversationsCached(ai.aiConfig.agentPubKey!);
        for (const conversation of conversations) {
          if (!everyRecord && conversation.source && !conversation.source.startsWith("import:") && !conversation.source.startsWith("copy:")) continue;
          out.push({
            conversation,
            title:
              getConversationTitleOverride(conversation.hash) ??
              sanitizeTitle(conversation.title),
            aiId: ai.id,
            aiLabel: ai.label,
            aiImageUrl: ai.imageUrl,
            folderPath: getConversationFolder(conversation.hash),
          });
        }
      }),
  );
  out.sort((a, b) => lastActiveAt(b.conversation) - lastActiveAt(a.conversation));
  return out;
}

/** Rebuild the chat's message list from a stored transcript. */
export async function loadConversationMessages(
  agentKey: string,
  conversationHash: string,
  ai: SelectedAiModel,
  source?: string | null,
): Promise<LoadedConversation> {
  const copiedFrom = copiedFromDevice({ source });
  // A read that failed is not an empty conversation: `failed` says why.
  let failed: string | undefined;
  let entries: HolochainTranscriptEntry[];
  if (copiedFrom) {
    entries = await getCopyTranscript(conversationHash, copiedFrom);
  } else {
    const read = await readTranscript(agentKey, conversationHash);
    entries = read.entries;
    failed = read.failed;
  }
  // Two devices that appended while apart can share a sequence number:
  // time, then the hash, settles the order the same way everywhere.
  entries.sort((a, b) => a.sequence - b.sequence || a.timestamp - b.timestamp || a.hash.localeCompare(b.hash));
  let folderPath: string | undefined;
  let messages = entries.map((e: HolochainTranscriptEntry): Message => {
    if (e.folder_path) folderPath = e.folder_path;
    if (e.role === "user") {
      return {
        id: uuidv4(),
        sequence: e.sequence,
        role: "user",
        content: e.content,
        model: "user",
      };
    }
    // A recorded agent turn whose model spoke its conclusion mid-way and
    // finished on silent tool steps has EMPTY content with the words inside
    // the log (turns recorded before the 0.5.0 promotion fix, and any log
    // shape that slips through) - promote the last substantial spoken
    // passage for display so history never shows a wordless fold.
    let content = e.content;
    let logItems = e.agent_log?.items?.length ? e.agent_log.items : undefined;
    if (content === "" && logItems) {
      for (let i = logItems.length - 1; i >= 0; i--) {
        const item = logItems[i] as { type?: string; id?: string; text?: string };
        if (item.type !== "narration") continue;
        if (item.id?.startsWith("hint-") || item.id === "log-trimmed") continue;
        if (!item.text || item.text.trim().length < 40) continue;
        content = item.text;
        logItems = [...logItems.slice(0, i), ...logItems.slice(i + 1)];
        break;
      }
    }
    return {
      id: uuidv4(),
      sequence: e.sequence,
      role: "assistant",
      content,
      model: ai.id,
      aiLabel: ai.label,
      aiImageUrl: ai.imageUrl || undefined,
      thinking: e.thinking || undefined,
      tokens: e.tokens
        ? {
            prompt_tokens: e.tokens.prompt_tokens,
            completion_tokens: e.tokens.completion_tokens,
            total_tokens: e.tokens.total_tokens,
            tokens_per_second: e.tokens.tokens_per_second ?? undefined,
          }
        : undefined,
      transcriptHash: e.hash,
      review: keptReview(e.review),
      // The routing receipt comes back too: the entry's model field IS the
      // served model, and the reason rides provenance - so the Model button
      // works on resumed conversations exactly as it did live.
      servedBy: e.model || undefined,
      routingReason: e.routing_reason || undefined,
      stopped: e.stopped || undefined,
      ranOut: e.ran_out || undefined,
      routingTask: e.routing_task || undefined,
      given: e.given || undefined,
      givenLine: e.given_line || undefined,
      // What the reply drew on comes back too. It was recorded all along and
      // never restored, so a reopened conversation had no Sources button:
      // web links, quotes tied to an attached file, and the AI's own
      // documents whose passages it was given.
      sources: e.sources?.length ? e.sources : undefined,
      grounded: e.grounded?.length
        ? e.grounded.map((g) => ({
            kind: g.kind,
            doc_sha256: g.doc_sha256,
            doc_name: g.doc_name ?? undefined,
            claim: g.claim ?? undefined,
            quote: g.quote ?? undefined,
            span: g.span ?? undefined,
          }))
        : undefined,
      library: e.library?.length ? e.library : undefined,
      // Agent turns come back whole: the rail's stub renders from the
      // stored working log, expandable to the full story (step outputs
      // are not persisted - those rows simply are not expandable).
      // Any agent record makes it an agent turn, steps or not; the surface
      // it ran on comes back with it (older records: the folder tells).
      agentTurn: e.agent_log ? true : undefined,
      agentSurface: e.agent_log?.surface ?? (typeof (e as any).folder_path === 'string' && /[\\/]tool-sessions[\\/]/.test((e as any).folder_path) ? 'tools' : e.agent_log ? 'project' : undefined),
      agentLog: logItems,
      inCopy: e.agent_log?.changes?.copy ? true : undefined,
      agentStats: e.agent_log?.stats ?? undefined,
    };
  });
  const nextSequence =
    entries.length > 0 ? Math.max(...entries.map((e) => e.sequence)) + 1 : 0;
  messages = collapseRepeatedQuestions(messages);
  // A conversation can honestly end on an unanswered question (the turn was
  // stopped, or died before producing anything - only what really happened
  // is recorded). Say so, or the resume looks broken.
  const last = messages[messages.length - 1];
  if (last?.role === "user") {
    messages.push({
      id: uuidv4(),
      role: "assistant",
      content: "",
      model: ai.id,
      aiLabel: ai.label,
      aiImageUrl: ai.imageUrl || undefined,
      error: UNANSWERED_PLACEHOLDER,
    });
  }
  return { messages, nextSequence, folderPath, copiedFrom: copiedFrom ?? undefined, failed, tooLong: tooLongFor(failed) };
}

/** A conversation as the chat page takes it. */
export interface LoadedConversation {
  messages: Message[];
  nextSequence: number;
  folderPath?: string;
  copiedFrom?: string;
  /** The read itself failed (so no messages does not mean an empty conversation). */
  failed?: string;
  /** It failed because the conversation is too long to read whole: how many messages it lists. */
  tooLong?: number;
  /** Opened from the words kept on this computer, a part at a time: the
   *  sequence of the first message here, with earlier ones still to show. */
  fromText?: { firstSeq: number; more: boolean };
  /** The rest of its words are still being read onto this computer:
   *  earlier messages can be shown once this settles (null: it failed). */
  earlierComing?: Promise<ConversationText | null>;
}

/** How many messages of a long conversation are put on the page at a time. */
export const TEXT_PAGE = 200;
/** The most messages put on the page to reach a search hit. */
export const TEXT_HIT_REACH = 1000;
/** A conversation with this many messages kept opens from them, its newest
 *  part first, in place of a read of every record. */
export const LONG_FROM_TEXT = 1000;

/** Messages for the chat page from the words this computer keeps. */
export function messagesFromText(entries: ConversationTextEntry[], ai: SelectedAiModel, servedBy?: string): Message[] {
  return entries.map((e): Message =>
    e.role === "user"
      ? { id: uuidv4(), sequence: e.sequence, role: "user", content: e.content, model: "user" }
      : {
          id: uuidv4(),
          sequence: e.sequence,
          role: "assistant",
          content: e.content,
          model: ai.id,
          aiLabel: ai.label,
          aiImageUrl: ai.imageUrl || undefined,
          servedBy,
          stopped: e.stopped || undefined,
        },
  );
}

/** A part of a long conversation, from the words kept on this computer:
 *  its newest messages, back to `aroundSeq` (a search hit) when given. The
 *  next message's sequence comes from the newest one kept. */
export async function loadConversationFromText(
  conversationHash: string,
  ai: SelectedAiModel,
  text: ConversationText,
  servedBy?: string,
  aroundSeq?: number,
): Promise<LoadedConversation> {
  // A search hit: from a little before it to the newest message, when that
  // is not too many to put on the page; a hit further back opens the newest
  // part, and the hit is reached by going up.
  const reach = typeof aroundSeq === "number" ? text.last_seq - aroundSeq + 60 : 0;
  const limit = reach > TEXT_PAGE && reach <= TEXT_HIT_REACH ? reach : TEXT_PAGE;
  const entries = await getConversationTextPage(conversationHash, null, limit);
  const messages = messagesFromText(entries, ai, servedBy);
  const firstSeq = entries.length > 0 ? entries[0].sequence : 0;
  return {
    messages,
    nextSequence: text.last_seq + 1,
    fromText: { firstSeq, more: entries.length > 0 && firstSeq > 0 },
  };
}

/** A resend from an offer or a retry (just this once, dig deeper, answer
 *  again with tools, online) REPLACES the earlier answer on screen, but the
 *  records are append-only and hold both. On a reopen the page shows what the
 *  person saw: the question once, with its latest answer. The shape of a
 *  resend is the same question again right after its reply; a short
 *  acknowledgement said twice ("ok", "yes") is not one and stays. */
export function collapseRepeatedQuestions<T extends { role: string; content: string }>(messages: T[]): T[] {
  const out: T[] = [];
  for (const m of messages) {
    if (m.role === "user" && m.content.trim().length >= 12) {
      let j = out.length - 1;
      while (j >= 0 && out[j].role === "assistant") j--;
      if (j >= 0 && j < out.length - 1 && out[j].role === "user" && out[j].content === m.content) out.splice(j);
    }
    out.push(m);
  }
  return out;
}

/** The bubble a resume adds under a question the records never answered.
 *  While that question's turn is still running at the root, the chat page
 *  drops it and shows the live reply instead. */
export const UNANSWERED_PLACEHOLDER =
  "This question never got an answer - the turn was stopped or failed. Ask again to continue.";

/** `messages` without the resume placeholder (and nothing else). */
export function withoutUnansweredPlaceholder<T extends { role: string; content: string; error?: string | null }>(messages: T[]): T[] {
  return messages.filter((m) => !(m.role === "assistant" && m.content === "" && m.error === UNANSWERED_PLACEHOLDER));
}

/* ---- client-side conversation metadata (until the DNA work lands) ---- */

const FOLDER_MAP_KEY = "conversation-folders";
const LAST_CONVERSATION_KEY = "last-conversation";
const TITLE_MAP_KEY = "conversation-titles";

/* The window's storage is one for every identity on this computer, so each
 * note below is kept under the open profile's name (one profile per
 * identity; it stays the same for a run, and an identity switch restarts the
 * app). Until the profile is known, notes read as absent and are not
 * written. Notes an older build kept for every identity at once: a rename or
 * a project folder is still read (it can only match its own identity's
 * conversations); the continue pointer is taken over only by the profile
 * whose AI it names. */
let scope: string | null = null;
let scoping: Promise<void> | null = null;

function scoped(base: string): string | null {
  return scope ? `${base}:${scope}` : null;
}

/* A project session's notes that wait to be written into memory (the
 * session ended by a cancel, a quit or a crash before its write-up). They
 * belong to the identity and the AI that made them: kept under the profile,
 * the AI's key and the folder, so opening the same folder as another
 * identity, or with another AI, never writes them into that one's memory.
 * An older build kept them under the folder alone; those cannot be given
 * back to their owner and are discarded when the profile is learned. */
const WAITING_NOTES_KEY = "project-notes-waiting";
const WAITING_NOTES_OLD_PREFIX = "project-pending-digest:";

function waitingNotesKey(folder: string, agentKey: string | undefined | null): string | null {
  return scope && agentKey ? `${WAITING_NOTES_KEY}:${scope}:${agentKey}:${folder}` : null;
}

/** Keep a session's notes until they are written into memory. */
export function keepWaitingNotes(folder: string, agentKey: string | undefined | null, digest: string): void {
  const key = waitingNotesKey(folder, agentKey);
  if (!key) return;
  try { localStorage.setItem(key, digest); } catch { /* a safety copy only */ }
}

/** The notes this identity's AI left waiting for a folder, if any. */
export async function waitingNotes(folder: string, agentKey: string | undefined | null): Promise<string | null> {
  await initConversationNotes();
  const key = waitingNotesKey(folder, agentKey);
  if (!key) return null;
  try { return localStorage.getItem(key); } catch { return null; }
}

/** The notes were written into memory (or there was nothing to write). */
export function clearWaitingNotes(folder: string, agentKey: string | undefined | null): void {
  const key = waitingNotesKey(folder, agentKey);
  if (!key) return;
  try { localStorage.removeItem(key); } catch { /* a safety copy only */ }
}

function discardUnownedWaitingNotes(): void {
  try {
    const old: string[] = [];
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (k && k.startsWith(WAITING_NOTES_OLD_PREFIX)) old.push(k);
    }
    for (const k of old) localStorage.removeItem(k);
  } catch { /* nothing to discard */ }
}

/** Learn the open profile (once per run); every note helper waits for it. */
export function initConversationNotes(): Promise<void> {
  if (!scoping) {
    scoping = (async () => {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        const path = await invoke<string>("profile_store_path", { name: "ai-data.json" });
        const parts = path.split(/[\\/]/);
        scope = parts[parts.length - 2] || "default";
      } catch {
        scope = "default";
      }
      discardUnownedWaitingNotes();
      try {
        const raw = localStorage.getItem(LAST_CONVERSATION_KEY);
        const p = raw ? JSON.parse(raw) : null;
        if (p && typeof p.hash === "string") {
          const { getStoredCustomAis } = await import("./localAiStorage");
          const mine = (await getStoredCustomAis()).some((ai) => ai.agentPubKey === p.agentKey);
          if (mine) {
            localStorage.setItem(scoped(LAST_CONVERSATION_KEY)!, raw!);
            localStorage.removeItem(LAST_CONVERSATION_KEY);
          }
        }
      } catch {
        /* convenience metadata */
      }
    })();
  }
  return scoping;
}

function readMap(key: string | null): Record<string, string> {
  if (!key) return {};
  try {
    const map = JSON.parse(localStorage.getItem(key) || "{}");
    return map && typeof map === "object" ? map : {};
  } catch {
    return {};
  }
}

/** This profile's note for `hash`, else what an older build kept for every
 *  identity (it names this identity's conversations only). */
function readNote(base: string, hash: string): string | undefined {
  if (!scope) return undefined;
  const v = readMap(scoped(base))[hash] ?? readMap(base)[hash];
  return typeof v === "string" ? v : undefined;
}

function writeNote(base: string, hash: string, value: string) {
  const key = scoped(base);
  if (!key) return;
  try {
    const map = readMap(key);
    map[hash] = value;
    localStorage.setItem(key, JSON.stringify(map));
  } catch {
    /* convenience metadata */
  }
}

/** Rename is a client-side override for now: on-chain rename needs a small
 *  zome addition (conversation titles are zome-side metadata, unlike the
 *  encrypted entries) - queued for the next DNA window. */
export function setConversationTitleOverride(hash: string, title: string) {
  writeNote(TITLE_MAP_KEY, hash, title);
}

export function getConversationTitleOverride(hash: string): string | undefined {
  const t = readNote(TITLE_MAP_KEY, hash);
  return t && t.trim() ? t : undefined;
}

export function rememberConversationFolder(hash: string, folderPath: string) {
  writeNote(FOLDER_MAP_KEY, hash, folderPath);
}

export function getConversationFolder(hash: string): string | undefined {
  return readNote(FOLDER_MAP_KEY, hash);
}

/* A conversation whose project folder is on another of the person's
 * computers, which they chose to read here without a folder: not asked
 * again on this computer. */
const READ_WITHOUT_FOLDER_KEY = "conversation-read-without-folder";

export function rememberReadWithoutFolder(hash: string) {
  writeNote(READ_WITHOUT_FOLDER_KEY, hash, "1");
}

export function readsWithoutFolder(hash: string): boolean {
  return readNote(READ_WITHOUT_FOLDER_KEY, hash) === "1";
}

export interface LastConversationPointer {
  hash: string;
  agentKey: string;
  aiId: string;
  title: string;
}

export function rememberLastConversation(p: LastConversationPointer) {
  const key = scoped(LAST_CONVERSATION_KEY);
  if (!key) return;
  try {
    localStorage.setItem(key, JSON.stringify(p));
  } catch {
    /* convenience metadata */
  }
}

export function readLastConversation(): LastConversationPointer | null {
  const key = scoped(LAST_CONVERSATION_KEY);
  if (!key) return null;
  try {
    const raw = JSON.parse(localStorage.getItem(key) || "null");
    return raw && typeof raw.hash === "string" ? raw : null;
  } catch {
    return null;
  }
}
