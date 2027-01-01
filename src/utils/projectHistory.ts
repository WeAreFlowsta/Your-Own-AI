/** "Changes": what was changed in a project, file by file, and who did it,
 *  in the words of its page. Reading the records is in
 *  `src-tauri/src/project_changes.rs`. */
import { invoke } from "@tauri-apps/api/core";
import type { AgentAction, AgentLogItem, AgentPermission } from "../types";
import { singleCommands, type How, type TurnRecord } from "./projectChanges.ts";

export interface FileChanged {
  conversation: string;
  agentKey: string;
  reply: string;
  seq: number;
  /** Microseconds. */
  at: number;
  aiName: string;
  mine: boolean;
  how: How;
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

/** The line above a file's changes. That something changed the file later
 *  is known; who did is not. */
export function stateLine(f: FileHistory): string {
  const who = f.changes[0]?.aiName ?? "your AI";
  if (f.state === "since") return `This file was changed after ${who} last worked on it.`;
  if (f.state === "gone") return `This file was deleted after ${who} last worked on it.`;
  if (f.state === "deleted") return "This file is deleted.";
  if (f.state === "undone") return "The last change was undone. The file is as it was before.";
  return "";
}

/** Whose change it reads as. One that nothing ties to the AI is not its own. */
export const doneWhile = (c: Pick<FileChanged, "how" | "aiName">) => (c.how === "during" ? `While ${c.aiName} worked` : c.aiName);

/** What is known of how the change came about, when no lines say it. */
export function howLine(c: Pick<FileChanged, "how" | "aiName" | "now" | "fromBefore" | "copy">): string {
  const gone = !c.fromBefore && !c.now;
  const what = gone ? "Deleted" : "Changed";
  if (c.how === "command") return `${what}. A command ${c.aiName} ran names this file`;
  if (c.how === "during") return `${what} while ${c.aiName} worked, by a command or by ${c.copy ? "something" : "someone"} else`;
  return gone ? "The file was deleted" : "The file was written";
}

/** What the record leaves open, for its entry. */
export function gapLine(r: TurnRecord | null): string {
  if (!r) return "";
  if (r.start === false) return "How the files were before this work is not known, so more may have changed than is listed.";
  return r.complete === false ? "Not every file of the project could be looked at, so more may have changed than is listed." : "";
}

/** A file known by its size and samples of it: how large, in words. */
export function largeFile(print: string | null): string {
  const bytes = Number(print?.match(/^size:(\d+)/)?.[1] ?? 0);
  return bytes ? `${(bytes / 1e6).toLocaleString("en-US", { maximumFractionDigits: 0 })} MB, compared by its size and samples of it` : "";
}

const actions = (steps: AgentLogItem[]) => steps.flatMap((i) => (i.type === "action" ? [i.action] : []));
const permissions = (steps: AgentLogItem[]) => steps.flatMap((i) => (i.type === "permission" ? [i.permission] : []));

const plain = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "");

/** Is this named path, as a step has it, the file at `path` in the project?
 *  By the folder the paths start from where that is known; else by its end,
 *  unless another file of the turn fits it better. */
function isFile(named: string | undefined, path: string, record: TurnRecord | null): boolean {
  if (!named) return false;
  const [at, top] = [plain(named), plain(record?.top ?? "")];
  // Windows does not tell names apart by capitals.
  const drive = /^[a-z]:\//i.test(at);
  const same = (a: string, b: string) => (drive ? a.toLowerCase() === b.toLowerCase() : a === b);
  if (same(at, path) || (top && same(at, `${top}/${path}`))) return true;
  if (top && same(at.slice(0, top.length + 1), `${top}/`)) return false;
  const fits = (p: string) => at.length > p.length && same(at.slice(-p.length - 1), `/${p}`);
  return fits(path) && !(record?.files ?? []).some((f) => f.path.length > path.length && fits(f.path));
}
const names = (a: Pick<AgentAction, "diff" | "locations">, path: string, record: TurnRecord | null) =>
  isFile(a.diff?.path, path, record) || (a.locations ?? []).some((l) => isFile(l, path, record));

function how(p: AgentPermission, who: string): string {
  if (p.via === "auto") {
    if (p.autoReason === "always") return `${who}, by letting this project work without asking`;
    if (p.autoReason === "model") return "The project's permission level, judged ordinary work";
    return "The project's permission level, as routine work";
  }
  return p.scope === "always" ? `${who}, for this and from then on` : `${who}, for this change`;
}

/** Who let the AI change this file. Empty: the record does not say.
 *  `mine`: the person at this computer is the one it was done for. */
export function allowedBy(turn: Pick<TurnShown, "steps" | "record">, path: string, mine = true): string {
  const byCommand = turn.record?.files.find((f) => f.path === path)?.how === "command";
  const last = path.split("/").pop()!;
  const did = actions(turn.steps).filter(
    (a) =>
      a.status !== "failed" &&
      (a.icon ?? a.kind) !== "read" &&
      (names(a, path, turn.record) || (byCommand && a.kind === "execute" && !!a.detail && a.detail.replace(/\\/g, "/").split(/[\s'"`;|&<>()=,]+/).some((w) => w === last || w.endsWith(`/${last}`)))),
  );
  const calls = new Set(did.map((a) => a.toolCallId));
  const given = permissions(turn.steps).filter((p) => p.decision === "allow" && ((p.toolCallId && calls.has(p.toolCallId)) || names(p, path, turn.record)));
  if (!given.length) return did.length ? "No question was needed, as this project is set" : "";
  return [...new Set(given.map((p) => how(p, mine ? "You" : "The person it was done for")))].join(". ");
}

/** A command that looks the work over: tests, types, style, a build. */
const WORDS = "test|tests|check|lint|typecheck|type-check|build|verify|vet|clippy|nextest|analyze";
const CHECK = new RegExp(
  [
    `^(npm|pnpm|yarn|bun|deno|make|just|task|cargo|go|dotnet|swift|mix|flutter|dart|rake|composer|mvn|mvnw|gradle|gradlew)\\s+(-\\S+\\s+|run\\s+|run-script\\s+|exec\\s+)*(${WORDS})(:[\\w:-]+)?(\\s|$)`,
    "^((npx|pnpm exec|yarn|bunx|uv run|poetry run|python3? -m|bundle exec)\\s+)?(tsc|pytest|unittest|vitest|jest|mocha|eslint|biome|ruff|mypy|pyright|phpunit|rspec|rubocop|ctest|golangci-lint|shellcheck|stylelint)(\\s|$)",
    "^node\\s+--test(\\s|$)",
  ].join("|"),
  "i",
);

export interface Check {
  command: string;
  /** null: it ran, and how it ended is not known. */
  passed: boolean | null;
}

/** The last check that ran after the turn's last change. A command's exit
 *  is the check's own only when nothing came after it or read its output. */
export function checkAfter(turn: Pick<TurnShown, "steps" | "record">): Check | null {
  const own = turn.record?.check;
  if (own) return { command: own.command, passed: own.status === "slow" ? null : own.status === "passed" };
  const all = actions(turn.steps);
  // One the person did not allow never ran.
  const declined = new Set(permissions(turn.steps).filter((p) => p.decision === "reject").map((p) => p.toolCallId));
  const isCheck = (a: AgentAction) => a.kind === "execute" && !declined.has(a.toolCallId) && !/was not executed/i.test(a.error ?? "") && !!a.detail && singleCommands(a.detail).some((c) => CHECK.test(c.replace(/^\.\//, "")));
  const edit = all.map((a) => a.status !== "failed" && (!!a.diff || (a.icon ?? a.kind) === "edit")).lastIndexOf(true);
  // Files a command changed: any command that is not a check may be the one.
  const commands = (turn.record?.files ?? []).some((f) => f.how !== "edited");
  const other = commands ? all.map((a) => a.kind === "execute" && !isCheck(a)).lastIndexOf(true) : -1;
  const ran = all.slice(Math.max(edit, other) + 1).reverse().find(isCheck);
  if (!ran) return null;
  const line = ran.detail!.split("\n")[0];
  const single = singleCommands(ran.detail!).filter((c) => !/^cd\s/.test(c));
  const good = ran.status === "completed" && !ran.exitCode;
  // All of a chain of && went well, or its only command ended badly.
  const known = !ran.endUnknown && !/\|\||[;|]/.test(ran.detail!.trim().replace(/;$/, "")) && !ran.detail!.trim().includes("\n") && !(ran.taskId && !ran.taskDone) && (good || single.length === 1);
  return { command: line.slice(0, 120), passed: known ? good : null };
}

/** How a check ended, after its command. */
export const checkWords = (c: Check) => (c.passed === null ? "ran. How it ended is not known" : c.passed ? "passed" : "did not pass");

/** The instructions the turn was given, in few words. */
export function instructionsGivenLine(record: TurnRecord | null): string {
  if (!record) return "";
  if (!record.instructions?.length) return "None";
  return record.instructions.map((i) => `${i.name}, ${i.count} ${i.count === 1 ? "instruction" : "instructions"}`).join(". ");
}

/** A model and where it ran. */
function oneModel(model: string, nameOf: (file: string) => string): string {
  if (/\.gguf$/i.test(model)) return `${nameOf(model)}, offline`;
  const [, kind, name] = model.match(/^(online|external):(.*)$/i) ?? [];
  if (kind) return `${name}, ${kind.toLowerCase() === "online" ? "online" : "on your own server"}`;
  // An AI that picks its model, and no word of which it picked.
  return /^auto:|^agent$/i.test(model) || !model ? "Not known" : model;
}

/** The models that did the work and where they ran. */
export function workedBy(turn: Pick<TurnShown, "model" | "record">, nameOf: (file: string) => string): string {
  const all = turn.record?.models?.length ? turn.record.models : [turn.model];
  return [...new Set(all.map((m) => oneModel(m, nameOf)))].join(". ");
}

/** The same find as elsewhere: every word, in any place of the path. */
export function findFiles(all: FileHistory[], text: string): FileHistory[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  return words.length ? all.filter((f) => words.every((w) => f.path.toLowerCase().includes(w) || f.changes.some((c) => c.aiName.toLowerCase().includes(w)))) : all;
}
