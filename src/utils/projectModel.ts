/** "Best model for this project": the model that does best at a project's
 *  work on this computer, and what there is to do about it. */
import { invoke } from "@tauri-apps/api/core";
import type { ProjectDoor } from "./actionLabels";

export interface ProjectAi {
  id: string;
  name: string;
  model: string;
}

export interface BestModel {
  says: string;
  /** The model, and where it is. */
  tech: string;
  act?: { kind: "use"; label: string; ai: ProjectAi; file: string } | { kind: "get"; label: string; file: string; name: string };
}

const GOOD = "Good at project work, and fits this computer.";
const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** The row, or null where there is nothing to say: an AI the person set to
 *  an online model or to their own server is theirs to keep. */
export function bestModelRow(ai: ProjectAi | null, best: string | null, door: ProjectDoor, nameOf: (file: string) => string): BestModel | null {
  if (!ai || ai.model.startsWith("online:") || ai.model.startsWith("external:")) return null;
  if (best && /\.gguf$/i.test(ai.model) && !same(best, ai.model)) {
    return { says: GOOD, tech: `${nameOf(best)} · on this computer`, act: { kind: "use", label: `Use with ${ai.name}`, ai, file: best } };
  }
  switch (door.kind) {
    case "get":
      return { says: GOOD, tech: `${door.label} · ${door.sizeGb.toFixed(1)} GB to download`, act: { kind: "get", label: "Download", file: door.filename, name: door.label } };
    case "getting":
      return { says: "It is downloading. Your AIs can use it here when it is ready.", tech: door.label };
    case "no-space":
      return { says: `Its download needs ${door.needGb} GB free on the drive your models are on.`, tech: door.label };
  }
  if (!best) return null;
  const online = ai.model.startsWith("auto:online");
  return { says: online ? `${ai.name} uses it here when working offline.` : `${ai.name} uses it here.`, tech: `${nameOf(best)} · on this computer` };
}

export async function readBestModel(): Promise<BestModel | null> {
  const [{ draftingAi }, { projectDoor }, { formatModelDisplayName }] = await Promise.all([import("./projectInstructions"), import("./projectDoor"), import("./modelNameFormatter")]);
  const [ai, best] = await Promise.all([draftingAi(), invoke<string | null>("agent_best_local").catch(() => null)]);
  return bestModelRow(ai, best, await projectDoor(best ?? undefined), formatModelDisplayName);
}
