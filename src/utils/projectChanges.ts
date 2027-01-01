/** The change record of a project turn: what it changed, for whom and by
 *  which AI. Kept in the reply's signed record. The look at the files and
 *  the record's shape are in `src-tauri/src/project_turn.rs`. */
import { invoke } from "@tauri-apps/api/core";
import type { AgentLogItem } from "../types";

export interface FileChange {
  /** From the project's top folder on, with "/". */
  path: string;
  /** SHA-256 before and after; null: not there. */
  was: string | null;
  now: string | null;
  /** edited = a step named it; during = it changed while the AI worked. */
  how: "edited" | "during";
  lines?: [number, number];
}

export interface TurnRecord {
  v: number;
  person: string | null;
  ai: string | null;
  ai_name: string;
  copy?: string;
  start: boolean;
  complete: boolean;
  files: FileChange[];
  instructions: { name: string; print: string; count: number }[];
}

export interface Edited {
  path: string;
  added: number | null;
  removed: number | null;
}

/** The files the turn's steps named as the ones they edit. */
export function editedIn(log: AgentLogItem[]): Edited[] {
  const out: Edited[] = [];
  for (const item of log) {
    if (item.type !== "action" || item.action.status === "failed") continue;
    const a = item.action;
    if (a.diff?.path) out.push({ path: a.diff.path, added: a.diff.added, removed: a.diff.removed });
    else if ((a.icon ?? a.kind) === "edit") for (const path of a.locations ?? []) out.push({ path, added: null, removed: null });
  }
  return out;
}

/** What the turn that just ended changed. Undefined: nothing to record, or
 *  it could not be looked at (the reply is recorded either way). */
export async function turnChanged(log: AgentLogItem[], ai: string | null, aiName: string): Promise<TurnRecord | undefined> {
  try {
    return (await invoke<TurnRecord | null>("project_turn_changed", { edited: editedIn(log), ai, aiName })) ?? undefined;
  } catch (e) {
    console.warn("[changes] what this turn changed is not recorded:", e);
    return undefined;
  }
}
