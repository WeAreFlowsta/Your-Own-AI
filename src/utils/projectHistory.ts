/** "Changes": what was changed in a project, file by file, and who did it,
 *  in the words of its page. Reading the records is in
 *  `src-tauri/src/project_changes.rs`. */
import { invoke } from "@tauri-apps/api/core";
import type { AgentAction, AgentLogItem, AgentPermission } from "../types";
import type { TurnRecord } from "./projectChanges.ts";

export interface FileChanged {
  conversation: string;
  agentKey: string;
  reply: string;
  seq: number;
  /** Microseconds. */
  at: number;
  aiName: string;
  mine: boolean;
  how: "edited" | "during";
  was: string | null;
  now: string | null;
  lines: [number, number] | null;
  fromBefore: boolean;
  copy: boolean;
  newer: boolean;
  undone: boolean;
}

export type FileState = "same" | "since" | "deleted" | "gone" | "undone" | "unknown";

export interface FileHistory {
  path: string;
  state: FileState;
  /** Newest first. */
  changes: FileChanged[];
}

export interface TurnShown {
  asked: string;
  model: string;
  modelHash: string | null;
  record: TurnRecord | null;
  steps: AgentLogItem[];
  review: unknown;
}

const seen = new Map<string, FileHistory[]>();
/** The last answer, so going to a file and back shows the list at once. */
export const changesSeen = (folder: string): FileHistory[] | null => seen.get(folder) ?? null;

/** What this computer knows now. */
export async function readChanges(folder: string): Promise<FileHistory[]> {
  const all = await invoke<FileHistory[]>("project_changes", { folder });
  seen.set(folder, all);
  return all;
}

/** Read what is not held yet: older turns, another computer's. How many
 *  conversations could not be read. */
export async function readRestOfChanges(folder: string): Promise<number> {
  const { getLocalCustomAis } = await import("./localAiStorage");
  const agents = (await getLocalCustomAis()).map((a) => a.agentPubKey).filter((k): k is string => !!k);
  return (await invoke<{ read: number; failed: number }>("project_changes_fill", { folder, agents })).failed;
}

export const readTurn = (c: FileChanged) => invoke<TurnShown | null>("project_change", { conversation: c.conversation, reply: c.reply });

/** The page of one file, and which one it is about. The pages are built
 *  ahead, so an address has no place for it. */
export const FILE_PAGE = "/project-changes/file/";
export const chooseFile = (path: string) => sessionStorage.setItem("changes-file", path);
export const chosenFile = () => sessionStorage.getItem("changes-file") ?? "";

const dayOf = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** A day in few words, and the time. `row`: short, for the end of a row. */
export function whenDone(micros: number, row = false, now = new Date()): string {
  const d = new Date(micros / 1000);
  const time = d.toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
  const days = Math.round((dayOf(now) - dayOf(d)) / 86_400_000);
  const date = d.toLocaleDateString("en-US", { month: "short", day: "numeric", ...(d.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }) });
  if (row) return days <= 0 ? `Today, ${time}` : days === 1 ? "Yesterday" : date;
  return `${days <= 0 ? "today" : days === 1 ? "yesterday" : date} at ${time}`;
}

/** What a row says in place of the AI's name, when there is more to say. */
export function stateWord(state: FileState): string {
  return { since: "Changed since", deleted: "Deleted", gone: "Deleted since", undone: "Undone", same: "", unknown: "" }[state];
}

/** The line above a file's changes. */
export function stateLine(f: FileHistory): string {
  const who = f.changes[0]?.aiName ?? "your AI";
  if (f.state === "since") return `This file was changed after ${who} last worked on it, not by your AIs here.`;
  if (f.state === "gone") return `This file was deleted after ${who} last worked on it, not by your AIs here.`;
  if (f.state === "undone") return "The last change was undone. The file is as it was before.";
  return "";
}

const actions = (steps: AgentLogItem[]) => steps.flatMap((i) => (i.type === "action" ? [i.action] : []));
const permissions = (steps: AgentLogItem[]) => steps.flatMap((i) => (i.type === "permission" ? [i.permission] : []));

/** Is this named path, as a step has it, the file at `path` in the project? */
const isFile = (named: string | undefined, path: string) => {
  const plain = (named ?? "").replace(/\\/g, "/");
  return plain === path || plain.endsWith(`/${path}`);
};
const names = (a: Pick<AgentAction, "diff" | "locations">, path: string) => isFile(a.diff?.path, path) || (a.locations ?? []).some((l) => isFile(l, path));

function how(p: AgentPermission): string {
  if (p.via === "auto") {
    if (p.autoReason === "always") return "You, by letting this project work without asking";
    if (p.autoReason === "model") return "The project's permission level, judged ordinary work";
    return "The project's permission level, as routine work";
  }
  return p.scope === "always" ? "You, for this and from then on" : "You, for this change";
}

/** Who let the AI change this file. Empty: the record does not say. */
export function allowedBy(turn: Pick<TurnShown, "steps" | "record">, path: string): string {
  const mine = actions(turn.steps).filter((a) => a.status !== "failed" && (a.icon ?? a.kind) !== "read" && names(a, path));
  const calls = new Set(mine.map((a) => a.toolCallId));
  const given = permissions(turn.steps).filter((p) => p.decision === "allow" && ((p.toolCallId && calls.has(p.toolCallId)) || names(p, path)));
  if (!given.length) return mine.length ? "No question was needed, as this project is set" : "";
  return [...new Set(given.map(how))].join(". ");
}

/** A command that looks the work over: tests, types, a build. */
const CHECKS = /\b(test|tests|check|lint|typecheck|tsc|pytest|vitest|jest|clippy|build|verify)\b/i;

/** The last check that ran after the turn's last edit. */
export function checkAfter(steps: AgentLogItem[]): { command: string; passed: boolean } | null {
  const all = actions(steps);
  const edit = all.map((a) => a.status !== "failed" && (!!a.diff || (a.icon ?? a.kind) === "edit")).lastIndexOf(true);
  const ran = all.slice(edit + 1).reverse().find((a) => a.kind === "execute" && !!a.detail && CHECKS.test(a.detail));
  if (!ran) return null;
  return { command: ran.detail!.split("\n")[0].slice(0, 120), passed: ran.status === "completed" && !ran.exitCode };
}

/** The instructions the turn was given, in few words. */
export function instructionsGivenLine(record: TurnRecord | null): string {
  if (!record) return "";
  if (!record.instructions?.length) return "None";
  return record.instructions.map((i) => `${i.name}, ${i.count} ${i.count === 1 ? "instruction" : "instructions"}`).join(". ");
}

/** The model that did the work and where it ran. */
export function workedBy(model: string, nameOf: (file: string) => string): string {
  if (/\.gguf$/i.test(model)) return `${nameOf(model)}, offline`;
  const [, kind, name] = model.match(/^(online|external):(.*)$/i) ?? [];
  return kind ? `${name}, ${kind.toLowerCase() === "online" ? "online" : "on your own server"}` : model;
}

/** The same find as elsewhere: every word, in any place of the path. */
export function findFiles(all: FileHistory[], text: string): FileHistory[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  return words.length ? all.filter((f) => words.every((w) => f.path.toLowerCase().includes(w) || f.changes.some((c) => c.aiName.toLowerCase().includes(w)))) : all;
}
