/** The change record of a project turn: what it changed, for whom and by
 *  which AI. Kept in the reply's signed record. The look at the files and
 *  the record's shape are in `src-tauri/src/project_turn.rs`. */
import { invoke } from "@tauri-apps/api/core";
import type { AgentLogItem } from "../types";

/** edited = a step named it as the one it edits; command = a command the AI
 *  ran names it; during = it changed while the AI worked, and nothing says
 *  by whom. */
export type How = "edited" | "command" | "during";

export interface FileChange {
  /** From the project's top folder on, with "/". */
  path: string;
  /** SHA-256 before and after; null: not there. One too large to read
   *  whole: "size:<bytes>:<samples>". */
  was: string | null;
  now: string | null;
  how: How;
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
  /** The folder the paths start from, as the computer it was done on has it. */
  top?: string;
  /** Every model that served the turn, as `Message.servedBy` names one. */
  models?: string[];
  files: FileChange[];
  /** The project's own check, run after the last change. */
  check?: { command: string; status: "passed" | "failed" | "slow" };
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

/** Commands that only read, by their first word. */
const ONLY_READS = /^(ls|dir|cat|bat|head|tail|less|more|grep|rg|ag|wc|du|df|stat|file|which|pwd|echo|printf|tree|diff|cmp|sort|uniq|cut|type|get-content|get-childitem|select-string|cd|sha256sum)$/i;
const GIT_READS = /^git\s+(status|log|diff|show|blame|branch|remote|rev-parse|ls-files|grep)\b/i;

/** One command line in its single commands, without what goes before one
 *  (settings like `CI=1`). */
export const singleCommands = (line: string) => line.split(/&&|\|\||[;|\n]/).map((c) => c.trim().replace(/^(\w+=\S*\s+)+/, "")).filter(Boolean);

/** The commands of the turn that can have changed a file, for finding the
 *  files they name. */
export function commandsIn(log: AgentLogItem[]): string[] {
  const out: string[] = [];
  for (const item of log) {
    if (item.type !== "action" || item.action.kind !== "execute" || item.action.status === "failed" || !item.action.detail) continue;
    for (const c of singleCommands(item.action.detail)) {
      const first = c.split(/\s+/)[0];
      const reads = ONLY_READS.test(first) || GIT_READS.test(c) || (/^sed$/.test(first) && !/\s(-i|--in-place)/.test(c)) || (/^find$/.test(first) && !/\s-(delete|exec|execdir|ok|fprint)/.test(c));
      if (!reads || c.replace(/\d?>\s*(&\d|\/dev\/null)/g, "").includes(">")) out.push(c);
    }
  }
  return out;
}

/** What the turn that just ended changed. Undefined: nothing to record, or
 *  it could not be looked at (the reply is recorded either way). */
export async function turnChanged(log: AgentLogItem[], ai: string | null, aiName: string): Promise<TurnRecord | undefined> {
  try {
    return (await invoke<TurnRecord | null>("project_turn_changed", { edited: editedIn(log), commands: commandsIn(log), ai, aiName })) ?? undefined;
  } catch (e) {
    console.warn("[changes] what this turn changed is not recorded:", e);
    return undefined;
  }
}
