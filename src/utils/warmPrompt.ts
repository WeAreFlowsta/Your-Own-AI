/**
 * Warm the loaded model with the selected AI's instructions so the first
 * real question pays only for its own words. The system prompt is built
 * exactly as a chat turn builds it (persona + the memory block), so the
 * server's prompt cache matches the turn's prefix; on a fresh install the
 * two are identical. One warm per (model, AI, memory) - never repeated.
 */
import { lengthSetting } from "../data/response-lengths";
import { invoke } from "@tauri-apps/api/core";
import type { SelectedAiModel } from "../types";

const warmed = new Set<string>();

export async function warmSystemPrompt(ai: SelectedAiModel, model: string | null): Promise<void> {
  if (!model || model.startsWith("online:") || model.startsWith("external:")) return;
  try {
    const [{ buildSystemPrompt }, { memoryForTurn }] = await Promise.all([
      import("../hooks/useChat"),
      import("../utils/memory"),
    ]);
    const memory = await memoryForTurn("", { aiId: ai.id, foundingKey: ai.aiConfig.foundingKey ?? ai.aiConfig.agentPubKey ?? null, conversationHash: null, queryVec: Promise.resolve(null) }).then((m) => m.systemPart).catch(() => "");
    const disposition = lengthSetting(ai.aiConfig.lengthDisposition);
    const system = buildSystemPrompt(ai, disposition, ai.aiConfig.defaultMode || "chat", memory, false);
    const key = `${model}|${ai.id}|${system.length}`;
    if (warmed.has(key)) return;
    warmed.add(key);
    const tokens = await invoke<number>("warm_chat_prompt", { system });
    console.log(`[warm] ${ai.label}: ${tokens} tokens of instructions ready on ${model}`);
  } catch (e) {
    console.warn("[warm] skipped", e);
  }
}
