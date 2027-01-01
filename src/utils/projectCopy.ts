/** "Work on a copy": where a conversation works. The keeping is in
 *  `src-tauri/src/project_copies.rs`. */
import { invoke } from "@tauri-apps/api/core";

export interface WorkCopy {
  id: string;
  /** The folder the AI works in. */
  folder: string;
}

export interface CopyPlace {
  copy: WorkCopy | null;
  /** The project asks for a copy and none could be made: why. */
  whyNot: string | null;
}

/** opening = nothing is made; first / later = that message is being sent,
 *  and a project that asks for copies makes one when it is owed. */
export type CopyMoment = "opening" | "first" | "later";

/** The conversation's own copy, if it has or gets one. `workedInOne`: its
 *  records say it worked in one, here or on another computer. */
export const copyPlace = (folder: string, conversation: string | null, moment: CopyMoment, workedInOne = false) =>
  invoke<CopyPlace>("project_copy_place", { folder, conversation, moment, workedInOne });

/** The conversation has its record: the copy is this one's. */
export const copyBelongs = (copy: WorkCopy, conversation: string) =>
  invoke("project_copy_belongs", { id: copy.id, conversation }).catch((e) => console.warn("[Copy] not tied to its conversation:", e));

/** Nothing of the AI's is in this conversation yet. */
export const isFirstMessage = (messages: { role: string; content: string; agentLog?: { type: string }[] }[]) =>
  !messages.some((m) => m.role === "assistant" && (!!m.content || (m.agentLog ?? []).some((i) => i.type !== "notice")));

/** A copy with something in it that was not brought in. */
export interface CopyWaiting {
  id: string;
  conversation: string | null;
  /** The project's folder name. */
  project: string;
  /** How many files; null: that could not be read. */
  changes: number | null;
  /** Its conversation, where this computer knows it. */
  title: string | null;
  aiName: string | null;
  agentKey: string | null;
}

/** The copies of a project that wait for the person. */
export const copiesLeft = (folder: string) => invoke<CopyWaiting[]>("project_copies", { folder });
export const discardCopy = (id: string) => invoke("project_copy_discard", { id });

/** What goes with these conversations when they are deleted, as one
 *  sentence with a space after it, or nothing. */
export async function copiesGoingToo(conversations: string[]): Promise<string> {
  try {
    return goingTooLine(await invoke<CopyWaiting[]>("project_copies_of", { conversations }));
  } catch (e) {
    console.warn("[Copy] what goes with a deleted conversation could not be read:", e);
    return "Changes of theirs that were not brought into a project yet could not be looked for, and are deleted too. ";
  }
}

/** All conversations of these AIs, for what goes with them. */
export async function conversationsOf(agentKeys: string[]): Promise<string[]> {
  const all = await Promise.all(agentKeys.map((agentKey) => invoke<{ hash: string }[]>("get_conversations_cached", { agentKey }).catch(() => [])));
  return all.flat().map((c) => c.hash);
}

export function goingTooLine(waiting: CopyWaiting[]): string {
  if (!waiting.length) return "";
  const files = waiting.reduce((n, w) => n + (w.changes ?? 0), 0);
  const names = [...new Set(waiting.map((w) => w.project))];
  const where = names.length === 1 ? names[0] : `${names.length} projects`;
  if (waiting.some((w) => w.changes === null)) return `Work for ${where} that was not brought in yet will be deleted too. `;
  return `${files} changed ${files === 1 ? "file" : "files"} for ${where} ${files === 1 ? "was" : "were"} not brought in yet and will be deleted too. `;
}

/** The conversation is deleted: its copies go with it. */
export const copiesDeleted = (conversation: string) =>
  invoke("project_copy_conversation_deleted", { conversation }).catch((e) => console.warn("[Copy] a deleted conversation's copy stays:", e));

export interface CopyChange {
  path: string;
  kind: "new" | "changed" | "deleted";
  /** Lines added and taken out; null for what is not text. */
  lines: [number, number] | null;
  /** The person changed this file in the project too. */
  both: boolean;
  /** And what they did was delete it. */
  gone: boolean;
}

/** What is said of a file changed in both, and of the two to choose from. */
export function bothWords(c: Pick<CopyChange, "kind" | "gone">): { says: string; mine: string; here: string } {
  if (c.gone) return { says: "You deleted it, and it was changed here", mine: "Keep it deleted", here: "Use this one" };
  if (c.kind === "deleted") return { says: "You changed it, and it was deleted here", mine: "Keep mine", here: "Delete it" };
  return { says: "Changed in both", mine: "Keep mine", here: "Use this one" };
}

/** What went wrong, in plain words first. What git itself said comes after
 *  it: it can name the file or the reason. */
export function copyTrouble(e: unknown): string {
  const text = String(e);
  const git = text.match(/^git [\w-]+: (?:fatal: |error: )?([\s\S]*)$/);
  return git ? `That did not work. Git said: ${git[1].split("\n")[0]}` : text;
}

export interface CopyNow {
  changes: CopyChange[];
  /** The copy's top folder, which every path here starts from. */
  top: string;
  /** In the copy, and never brought in: git ignores these. */
  staysBehind: string[];
  /** How many files came into the project last, while it can be undone. */
  cameIn: number | null;
}

/** What came into the project, for the record: each file with its
 *  fingerprint there. `undone`: what came in last was taken back out, but
 *  for these files, which the person had changed since. */
export interface BroughtNote {
  copy: string;
  files: [string, string | null][];
  undone?: boolean;
}

export type Brought = { is: "done"; files: number; prints: [string, string | null][] } | { is: "both"; files: string[]; ready: number } | { is: "unfinished"; files: string[] };

export const copyNow = (id: string) => invoke<CopyNow>("project_copy_now", { id });
export const bringIn = (id: string) => invoke<Brought>("project_copy_bring_in", { id });
export const undoBringIn = (id: string) => invoke<{ files: number; left: string[] }>("project_copy_undo", { id });
export const putTogether = (id: string) => invoke<{ marked: string[]; choose: string[] }>("project_copy_put_together", { id });
export const chooseVersion = (id: string, path: string, theProjects: boolean) => invoke("project_copy_choose", { id, path, theProjects });

/** Something other than a turn changed the copy: the card looks again. */
export const COPY_CHANGED_EVENT = "yoai-copy-changed";

const files = (n: number) => `${n} ${n === 1 ? "file" : "files"}`;

/** What the card says while changes wait. */
export const waitingLine = (n: number) => `${files(n)} changed here. Your own ${n === 1 ? "file is" : "files are"} as ${n === 1 ? "it was" : "they were"}.`;

/** What it says when the person changed some of the files too. */
export function bothLine(both: number, ready: number): string {
  const one = both === 1;
  const these = `${one ? "This one was" : "These were"} changed here and in your project:`;
  if (!ready) return these;
  return `${ready === 1 ? "One file" : `${ready} files`} can come in as ${ready === 1 ? "it is" : "they are"}. ${these}`;
}

/** What is only in the copy, or nothing. Folders end with "/". */
export function staysLine(names: string[]): string {
  if (!names.length) return "";
  const some = names.length > 5 ? `${names.slice(0, 5).join(", ")} and ${names.length - 5} more` : names.join(", ");
  return `Only in the copy, because git ignores ${names.length === 1 ? "it" : "them"}: ${some}. ${names.length === 1 ? "It is" : "They are"} not brought in.`;
}

export const broughtLine = (n: number) => `${files(n)} brought into your project.`;

/** What was undone, and what was left because the person changed it since. */
export function undoneLine(n: number, left: string[]): string {
  const back = `${files(n)} in your project ${n === 1 ? "is" : "are"} as before.`;
  return left.length ? `${back} Left alone, because you changed ${left.length === 1 ? "it" : "them"} since: ${left.join(", ")}.` : back;
}

/** What the AI is asked when both versions are in its files. */
export const togetherAsk = (marked: string[]) =>
  `I changed ${marked.length === 1 ? "this file" : "these files"} in my project while you worked on ${marked.length === 1 ? "it" : "them"} here: ${marked.join(", ")}. ` +
  `Both versions are in ${marked.length === 1 ? "the file" : "each file"} now, between lines that start with <<<<<<<, ||||||| or ======= and >>>>>>>. ` +
  `Make one version that keeps what each of us changed, and take all of those marker lines out. Change nothing else.`;
