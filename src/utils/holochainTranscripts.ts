/**
 * Holochain transcript operations.
 *
 * All operations use the agent pub key hex as the identifier.
 * The agent key is returned by provisionAllAgents() at startup
 * and stored in UserDefinedAI.agentPubKey.
 *
 * If the conductor is down or an agent isn't provisioned,
 * these functions fail silently — chat always works.
 */
import { invoke } from "@tauri-apps/api/core";
import { uiLog } from "./uiLog";
import type {
  HolochainConversation,
  HolochainTranscriptEntry,
} from "../types";

/**
 * Start a new conversation for an AI agent.
 * Returns the conversation hash, or null on failure.
 */
/**
 * A record that lands late beats one that never lands. The conductor can be
 * still starting (first minute after launch) or too busy to answer a zome
 * call in time (a heavy engine turn, Blender): both are transient - retry
 * with a pause, up to about 40 s. Anything else fails at once.
 */
const TRANSIENT = /still starting|not running|timeout|timed out|no answer|websocket|not ready|connection refused/i;
async function withTransientRetry<T>(label: string, run: () => Promise<T>): Promise<T | null> {
  for (let attempt = 1; ; attempt++) {
    try {
      return await run();
    } catch (e) {
      const text = String(e);
      if (!TRANSIENT.test(text) || attempt >= 8) {
        console.warn(`[Holochain] ${label} failed${attempt > 1 ? ` after ${attempt} attempts` : ""}:`, e);
        return null;
      }
      if (attempt === 1) console.log(`[Holochain] ${label}: records not answering yet - retrying (${text.slice(0, 80)})`);
      await new Promise((r) => setTimeout(r, 5000));
    }
  }
}

export async function startConversation(
  agentKey: string,
  aiName: string,
  model: string,
  title?: string,
  source?: string,
  /** The project the conversation is held in, by its identity. */
  project?: string,
): Promise<string | null> {
  return withTransientRetry("start conversation", () =>
    invoke<string>("start_conversation", {
      agentKey,
      aiName,
      model,
      title: title ?? null,
      source: source ?? null,
      project: project || null,
    }),
  );
}

/**
 * Record a message in a conversation.
 * Fire-and-forget — returns silently on failure.
 */
export async function recordMessage(
  agentKey: string,
  conversationHash: string,
  role: "user" | "assistant",
  content: string,
  sequence: number,
  model: string,
  thinking?: string,
  tokens?: { prompt_tokens: number; completion_tokens: number; total_tokens: number; tokens_per_second?: number },
  provenance?: {
    sources?: { url: string; title: string }[];
    system_prompt?: string;
    mode?: string;
    attachments?: { bytes: number; sha256: string; content?: string };
    images?: {
      filename: string;
      mime: string;
      bytes: number;
      sha256: string;
      content?: string;
    }[];
    /** Library documents given for this reply: names and counts, never passages. */
    library?: { doc_id: string; name: string; passages: number; best: number }[];
    grounded?: {
      kind: "document" | "image";
      doc_sha256: string;
      doc_name?: string;
      claim?: string;
      quote?: string;
      span?: [number, number] | null;
    }[];
    runtime?: { app_version: string; online: boolean; max_tokens?: number };
    routing_reason?: string;
    routing_task?: string;
    provider_fingerprint?: string;
    /** The user stopped the reply; content is as far as it got. */
    stopped?: boolean;
    /** The reply ran out of room before it was finished. */
    ran_out?: boolean;
    /** What memory gave the reply (the search's report, pointers). */
    given?: Record<string, unknown>;
  },
  /** Agent turn extras: the working log (sanitized) + workspace folder.
   *  Client-side schema, encrypted before the zome sees it - no DNA change. */
  agentExtras?: { agentLog?: unknown; folderPath?: string },
): Promise<string | null> {
  // Returns the entry's Holochain action hash (hex) — used as the
  // provenance anchor when memory extraction learns a fact from this turn.
  return withTransientRetry("record message", () =>
    invoke<string>("record_transcript_entry", {
      agentKey,
      conversationHash,
      role,
      content,
      sequence,
      model,
      thinking: thinking ?? null,
      tokens: tokens ? {
        prompt_tokens: tokens.prompt_tokens,
        completion_tokens: tokens.completion_tokens,
        total_tokens: tokens.total_tokens,
        tokens_per_second: tokens.tokens_per_second ?? null,
      } : null,
      provenance: provenance ?? null,
      agentLog: agentExtras?.agentLog ?? null,
      folderPath: agentExtras?.folderPath ?? null,
    }),
  );
}

/**
 * Wait for the conductor to come up (app launch takes a few seconds).
 * Reads during startup return empty, which looks exactly like "no
 * conversations" - callers wait here first so their spinner stays honest.
 */
export async function waitForHolochainReady(timeoutMs = 20000): Promise<boolean> {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    try {
      if (await invoke<boolean>("holochain_ready")) return true;
    } catch {
      /* command missing (old build) - fall through to the timeout */
    }
    if (Date.now() >= deadline) return false;
    await new Promise((r) => setTimeout(r, 500));
  }
}

/**
 * Get all conversations for an AI agent.
 */
/** The last-known-good cached list - instant, works even while the
 *  conductor starts. Empty when nothing has been cached yet. */
export async function getConversationsCached(
  agentKey: string,
): Promise<HolochainConversation[]> {
  try {
    return await invoke<HolochainConversation[]>("get_conversations_cached", {
      agentKey,
    });
  } catch {
    return [];
  }
}

export async function getConversations(
  agentKey: string,
  /** Serve the cached list when it was written within this many seconds
   *  (the cache is write-through); omit for a live read. */
  maxAgeSecs?: number,
  /** Who asks - named in the log line a live read writes. */
  caller?: string,
): Promise<HolochainConversation[]> {
  try {
    return await invoke<HolochainConversation[]>("get_conversations", {
      agentKey,
      maxAgeSecs: maxAgeSecs ?? null,
      caller: caller ?? null,
    });
  } catch (e) {
    console.warn("[Holochain] Failed to get conversations:", e);
    return [];
  }
}

/**
 * Persist an on-demand grounding result, linked to the message it annotates.
 * Recorded as its own encrypted conversation entry (no zome change), so the
 * grounding survives a reload — same as auto-grounding. Best-effort.
 */
export async function recordGroundingAnnotation(
  agentKey: string,
  conversationHash: string,
  targetHash: string,
  grounded: {
    kind: "document" | "image";
    doc_sha256: string;
    doc_name?: string;
    claim?: string;
    quote?: string;
    span?: [number, number] | null;
  }[],
): Promise<string | null> {
  try {
    return await invoke<string>("record_grounding_annotation", {
      agentKey,
      conversationHash,
      targetHash,
      grounded,
    });
  } catch (e) {
    console.warn("[Holochain] Failed to record grounding annotation:", e);
    return null;
  }
}

/**
 * Delete a conversation (tombstone) from an AI's chain. The deletion is a
 * signed chain action - the record of deleting remains, the content leaves
 * every query. Returns the number of records tombstoned.
 */
export async function deleteConversation(
  agentKey: string,
  conversationHash: string,
): Promise<number> {
  return await invoke<number>("delete_conversation", {
    agentKey,
    conversationHash,
  });
}

/**
 * Get all messages in a conversation.
 */
export async function getTranscript(
  agentKey: string,
  conversationHash: string,
): Promise<HolochainTranscriptEntry[]> {
  return (await readTranscript(agentKey, conversationHash)).entries;
}

/** What a whole read answers for a conversation too long to read in one go,
 *  followed by the number of messages it lists. */
const TOO_LONG = "too long to read whole: ";

/** How many messages a failed read says the conversation lists, when it
 *  failed because the conversation is too long to read whole. */
export function tooLongFor(failed: string | undefined): number | undefined {
  if (!failed?.startsWith(TOO_LONG)) return undefined;
  const n = Number(failed.slice(TOO_LONG.length).trim());
  return Number.isFinite(n) && n > 0 ? n : undefined;
}

/** A conversation's messages, and why there are none when the read itself
 *  failed: a failed read is not an empty conversation. */
export async function readTranscript(
  agentKey: string,
  conversationHash: string,
): Promise<{ entries: HolochainTranscriptEntry[]; failed?: string }> {
  try {
    return {
      entries: await invoke<HolochainTranscriptEntry[]>(
        "get_conversation_transcript",
        { agentKey, conversationHash },
      ),
    };
  } catch (e) {
    console.warn("[Holochain] Failed to get transcript:", e);
    uiLog(`transcript ${agentKey.slice(0, 8)}../${conversationHash.slice(0, 12)}.. read threw: ${String(e).slice(0, 200)}`, "warn");
    return { entries: [], failed: String(e) };
  }
}

/** How much of a conversation's words this computer keeps (for search):
 *  messages `held`, whether that is the `whole` conversation, how many the
 *  conversation `listed` at the last read, and the highest sequence held. */
export interface ConversationText {
  held: number;
  whole: boolean;
  listed: number;
  last_seq: number;
}

/** One message as this computer keeps its words. */
export interface ConversationTextEntry {
  sequence: number;
  role: string;
  content: string;
  timestamp: number;
  stopped: boolean;
}

export async function getConversationText(conversationHash: string): Promise<ConversationText | null> {
  try {
    return await invoke<ConversationText>("conversation_text_state", { conversationHash });
  } catch {
    return null;
  }
}

/** The `limit` messages before sequence `before` (null: the newest), oldest first. */
export async function getConversationTextPage(
  conversationHash: string,
  before: number | null,
  limit: number,
): Promise<ConversationTextEntry[]> {
  try {
    return await invoke<ConversationTextEntry[]>("conversation_text_page", { conversationHash, before, limit });
  } catch (e) {
    uiLog(`conversation ${conversationHash.slice(0, 12)}..: its kept words could not be read: ${String(e).slice(0, 160)}`, "warn");
    return [];
  }
}

/** The newest messages of a long conversation, read from the records
 *  without reading the rest (a few hundred at most, oldest first). Empty
 *  when they could not be found. */
export async function getConversationNewest(agentKey: string, conversationHash: string): Promise<ConversationTextEntry[]> {
  try {
    return await invoke<ConversationTextEntry[]>("conversation_newest", { agentKey, conversationHash });
  } catch (e) {
    uiLog(`conversation ${conversationHash.slice(0, 12)}..: its newest messages were not found first: ${String(e).slice(0, 160)}`, "warn");
    return [];
  }
}

/** Read a conversation's words onto this computer now, from where the last
 *  read stopped to its end. Resolves when it is whole, null when it failed. */
export async function fillConversationText(agentKey: string, conversationHash: string): Promise<ConversationText | null> {
  try {
    return await invoke<ConversationText>("conversation_text_fill", { agentKey, conversationHash });
  } catch (e) {
    uiLog(`conversation ${conversationHash.slice(0, 12)}..: reading its words stopped: ${String(e).slice(0, 160)}`, "warn");
    return null;
  }
}

/** How much of a conversation is on this computer. `elsewhere`: another of
 *  the person's devices wrote it (a conversation whose messages have not
 *  arrived lists none, so this is what marks it as arriving). `copy_*`: the
 *  Vault holds that device's copy, for a read-only view meanwhile. */
export interface ConversationArrival {
  listed: number;
  not_here: number;
  device: string | null;
  elsewhere: boolean;
  copy_label: string | null;
  copy_device: string | null;
}

/** How much of a conversation is on this device, as its last read counted:
 *  the messages it `listed`, how many of those are `not_here` yet (on another
 *  of the person's devices), and that device's name when there is exactly
 *  one. */
export async function getConversationArrival(
  agentKey: string,
  conversationHash: string,
): Promise<ConversationArrival> {
  try {
    return await invoke<ConversationArrival>("conversation_arrival", { agentKey, conversationHash });
  } catch {
    return { listed: 0, not_here: 0, device: null, elsewhere: false, copy_label: null, copy_device: null };
  }
}

/** Conversations listed here whose records are still on another of the
 *  person's devices, as of each AI's last live list. */
export async function getHistoryArrival(): Promise<{ not_here: number; device: string | null }> {
  try {
    return await invoke<{ not_here: number; device: string | null }>("history_arrival");
  } catch {
    return { not_here: 0, device: null };
  }
}

/** A conversation another of the person's devices holds, read from the
 *  Vault's copy of that device's backup object - read-only until its records
 *  arrive here. `label` is the drawer item's hash (`conv-…`), `device` the
 *  id after `copy:` in its source. */
export async function getCopyTranscript(
  label: string,
  device: string,
): Promise<HolochainTranscriptEntry[]> {
  try {
    return await invoke<HolochainTranscriptEntry[]>("get_copy_transcript", { label, device });
  } catch (e) {
    console.warn("[Holochain] Failed to read a copy transcript:", e);
    uiLog(`copy transcript ${label} from ${device.slice(0, 8)}.. read threw: ${String(e).slice(0, 200)}`, "warn");
    return [];
  }
}

/**
 * Provision a single AI agent. Returns the agent pub key hex.
 * `aiId` is the stable local AI ID used as the lair seed tag.
 */
export async function provisionAgent(aiId: string): Promise<string | null> {
  try {
    return await invoke<string>("provision_ai_agent", { aiId });
  } catch (e) {
    console.warn("[Holochain] Failed to provision agent:", e);
    return null;
  }
}

/**
 * Provision agents for all AIs at once.
 * `aiIds` are the stable local AI IDs used as lair seed tags.
 * Returns a map of AI ID → agent pub key hex.
 */
export async function provisionAllAgents(
  aiIds: string[],
): Promise<Record<string, string>> {
  // Unlike the rest of this module this one THROWS: the caller's retry
  // logic needs to tell "conductor still starting" (retry shortly) apart
  // from a hard install failure (retrying repeats the same error - stop
  // and tell the user). See provision_all_agents in commands_holochain.rs.
  return await invoke<Record<string, string>>("provision_all_agents", {
    aiIds,
  });
}

/**
 * Check if an AI has been provisioned on Holochain.
 */
export async function isAiProvisioned(aiId: string): Promise<boolean> {
  try {
    return await invoke<boolean>("get_ai_holochain_status", { aiId });
  } catch {
    return false;
  }
}
