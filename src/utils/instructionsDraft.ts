/** A first version of a project's instructions, written by one of the
 *  person's AIs. Kept by folder while the app runs, so leaving the page
 *  loses neither the writing nor the result. In no file until it is saved. */
import { draftInstructions, stopDraft, type Instructions } from "./projectInstructions";

export type Draft =
  | { kind: "writing"; by: string; since: number }
  | { kind: "ready"; now: Instructions }
  | { kind: "trouble"; words: string };

export const DRAFT_EVENT = "yoai-instructions-draft";

const drafts = new Map<string, Draft>();
/** Which was asked for last, by folder: a stopped one changes nothing when it ends. */
const asked = new Map<string, number>();

export const draftOf = (folder: string): Draft | null => drafts.get(folder) ?? null;

export function keepDraft(folder: string, draft: Draft | null): void {
  if (draft) drafts.set(folder, draft);
  else drafts.delete(folder);
  if (typeof window !== "undefined") window.dispatchEvent(new CustomEvent(DRAFT_EVENT, { detail: folder }));
}

export async function startDraft(folder: string, ai: { id: string; name: string }): Promise<void> {
  // One at a time: the core writes one, and another folder's page says so.
  if ([...drafts.values()].some((d) => d.kind === "writing")) {
    if (drafts.get(folder)?.kind !== "writing") keepDraft(folder, { kind: "trouble", words: "Another project's instructions are being written just now. Try again when they are done." });
    return;
  }
  const mine = (asked.get(folder) ?? 0) + 1;
  asked.set(folder, mine);
  keepDraft(folder, { kind: "writing", by: ai.name, since: Date.now() });
  try {
    const now = await draftInstructions(folder, ai.id);
    if (asked.get(folder) === mine) keepDraft(folder, { kind: "ready", now });
  } catch (e) {
    if (asked.get(folder) === mine) keepDraft(folder, { kind: "trouble", words: String(e) });
  }
}

export async function cancelDraft(folder: string): Promise<void> {
  asked.set(folder, (asked.get(folder) ?? 0) + 1);
  keepDraft(folder, null);
  await stopDraft().catch(() => {});
}
