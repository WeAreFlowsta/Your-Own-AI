/**
 * The Map's data: what memory has kept, by subject, for the chosen AI and
 * project. The backend decides what is counted; the page only draws it.
 */
import { invoke } from "@tauri-apps/api/core";

export interface MapSubject {
  id: string;
  /** This subject's id and those merged into it: an item belongs here when its subject is one of these. */
  ids: string[];
  name: string;
  nameAccepted: boolean;
  kind: "about_you" | "project" | "conversation" | "by_hand";
  project: string | null;
  items: number;
  open: number;
  /** A project's subject: the conversations held in that project. */
  conversations?: number;
  /** What its circle says under its name, when that is not its kept items (a note in a folder's map). */
  words?: string;
  audience: "all" | "ai" | "project" | "local" | "mixed";
  lastKept: number;
  lastCameUp: number | null;
  /** A stretch of a conversation: its title now, and its first and last kept item (ms). */
  title: string | null;
  first: number | null;
  last: number | null;
}

export interface MapLink {
  a: string;
  b: string;
  times: number;
}

export interface MapProject {
  id: string;
  name: string;
  items: number;
  /** Which of the Map's project colors it has; null when all are taken. */
  color: number | null;
}

/** One circle that stands for many things and opens. */
export interface MapGroup {
  /** `conversations:<where from>`, `conversations:project:<id>`, `project:<id>`, `earlier`, or `conversation:<started at>` for one recent conversation shown by itself. */
  id: string;
  kind: "conversations" | "project" | "earlier" | "folder" | "skill" | "conversation" | "month";
  name: string;
  project: string | null;
  conversations: number;
  subjects: number;
  /** Kept items in the subjects it gathers. */
  kept: number;
  color: number | null;
  /** A folder: the documents read from it. */
  documents?: number;
  /** Not every AI has it (a folder or a skill given to some). */
  audience?: "all" | "ai";
  /** A line about it for the panel: a folder's place, a skill's description. */
  detail?: string;
  /** The AIs that have it, by name. */
  who?: string[];
  /** One conversation: when it began (microseconds), and the group it stands beside. */
  startedAt?: number;
  beside?: string;
}

export interface MemoryMapData {
  subjects: MapSubject[];
  links: MapLink[];
  projects: MapProject[];
  unplaced: number;
  groups?: MapGroup[];
}

export interface MapView {
  /** One AI, by its founding key. */
  ai?: string | null;
  /** One project, by its identity. */
  project?: string | null;
  /** The subjects gathered under "Earlier". */
  earlier?: boolean;
  /** One place conversations came from (`app`, `import:claude-code`), opened into its own map. */
  place?: string | null;
}

/** A place opens into its own map once it holds more conversations than the top of the Map shows beside it. */
export const PLACE_OPENS_PAST = 4;

/** One conversation of a group. */
export interface MapConversation {
  hash: string;
  agentKey: string;
  aiName: string;
  title: string | null;
  startedAt: number;
}

const many = (n: number, one: string, more: string) => `${n.toLocaleString("en-US")} ${n === 1 ? one : more}`;

/** What a subject's circle says under its name. */
export function subjectWords(s: MapSubject): string {
  if (s.words != null) return s.words;
  const kept = many(s.items, "item", "items");
  return s.conversations ? `${kept} · ${many(s.conversations, "conversation", "conversations")}` : kept;
}

/** What a group's circle says under its name. */
export function groupWords(g: MapGroup): string {
  if (g.kind === "earlier") return `${many(g.subjects, "subject", "subjects")} · ${many(g.kept, "item", "items")}`;
  if (g.kind === "folder") return many(g.documents ?? 0, "document", "documents");
  if (g.kind === "skill") return "Skill";
  if (g.kind === "conversation") return g.startedAt ? new Date(g.startedAt / 1000).toLocaleDateString("en-US", { month: "long", day: "numeric" }) : "A conversation";
  return many(g.conversations, "conversation", "conversations");
}

/** One note on the map inside a folder. */
export interface FolderNote {
  id: string;
  name: string;
  /** How many notes it is linked with, in the whole folder. */
  links: number;
  center: boolean;
}

/** The map inside a folder of notes: the notes shown and the links among them. */
export interface FolderMapData {
  notes: FolderNote[];
  links: { a: string; b: string }[];
  /** Notes in the folder, and how many are linked with another. */
  total: number;
  linked: number;
}

/** A note's circle is named by the note's id behind this. */
export const NOTE = "note:";

export function loadFolderMap(folderId: string, center: string | null): Promise<FolderMapData> {
  return invoke<FolderMapData>("corpus_folder_map", { folderId, center });
}

export function findFolderNotes(folderId: string, words: string): Promise<FolderNote[]> {
  return invoke<FolderNote[]>("corpus_folder_notes_find", { folderId, words });
}

/** "Linked with 3 notes", "No links". */
export function linkWords(n: number): string {
  return n === 0 ? "No links" : `Linked with ${many(n, "note", "notes")}`;
}

/** A folder's notes as the Map draws them: a circle each, sized by its links. */
export function noteSubjects(map: FolderMapData): { subjects: MapSubject[]; links: MapLink[] } {
  return {
    subjects: map.notes.map((n) => ({
      id: NOTE + n.id,
      ids: [NOTE + n.id],
      name: n.name,
      nameAccepted: true,
      kind: "by_hand" as const,
      project: null,
      items: n.links + 1,
      open: 0,
      audience: "all" as const,
      lastKept: 0,
      lastCameUp: null,
      title: null,
      first: null,
      last: null,
      words: linkWords(n.links),
    })),
    links: map.links.map((l) => ({ a: NOTE + l.a, b: NOTE + l.b, times: 1 })),
  };
}

/** An AI as the Map needs it for what it was given. */
export interface MapAi {
  id: string;
  name: string;
  skills: string[];
}

/** The folders of documents and the skills a view's AIs were given, as
 *  circles: on one AI's map only what that AI has; on the map of all the
 *  AIs everything, marked when not every AI has it. A skill no AI has is
 *  not on the map. */
export function givenGroups(
  folders: { folder_id: string; documents: number; meta: { path: string; ai_ids: string[]; label?: string | null } }[],
  skills: { name: string; description: string }[],
  ais: MapAi[],
  viewAi: string | null,
): MapGroup[] {
  const base = { project: null, conversations: 0, subjects: 0, kept: 0, color: null };
  const names = (ids: string[]) => ais.filter((a) => ids.includes(a.id)).map((a) => a.name);
  const reach = (ids: string[]): "all" | "ai" => (ais.length > 0 && ais.every((a) => ids.includes(a.id)) ? "all" : "ai");
  const out: MapGroup[] = [];
  for (const f of folders) {
    if (viewAi && !f.meta.ai_ids.includes(viewAi)) continue;
    const name = f.meta.label || f.meta.path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || f.meta.path;
    out.push({ ...base, id: `folder:${f.folder_id}`, kind: "folder", name, documents: f.documents, audience: reach(f.meta.ai_ids), detail: f.meta.path, who: names(f.meta.ai_ids) });
  }
  for (const s of skills) {
    const has = ais.filter((a) => a.skills.includes(s.name)).map((a) => a.id);
    if (has.length === 0 || (viewAi && !has.includes(viewAi))) continue;
    out.push({ ...base, id: `skill:${s.name}`, kind: "skill", name: s.name, audience: reach(has), detail: s.description, who: names(has) });
  }
  return out;
}

/** The conversations a group stands for in this view, newest first. */
export function loadGroupConversations(view: MapView, group: string): Promise<MapConversation[]> {
  return invoke<MapConversation[]>("memory_map_conversations", { view: { ai: view.ai || null, project: view.project || null, earlier: false }, group });
}

const MONTH_DAY: Intl.DateTimeFormatOptions = { month: "long", day: "numeric" };

/** "March 2", "March 2 to 9", "February 27 to March 3", with the year when it is not this one or the two differ. */
export function stretchDates(first: number, last: number, now = Date.now()): string {
  const [a, b] = [new Date(first), new Date(last)];
  const year = (d: Date) => d.getFullYear();
  const fmt = (d: Date, withYear: boolean) => d.toLocaleDateString("en-US", withYear ? { ...MONTH_DAY, year: "numeric" } : MONTH_DAY);
  const years = year(a) !== year(b) || year(b) !== year(new Date(now));
  if (a.toDateString() === b.toDateString()) return fmt(a, years);
  if (!years && a.getMonth() === b.getMonth()) return `${fmt(a, false)} to ${b.getDate()}`;
  return `${fmt(a, years)} to ${fmt(b, years)}`;
}

/** A conversation's title, cut at a word when it is long. */
export function shortTitle(title: string, most = 40): string {
  const t = title.trim().replace(/\s+/g, " ");
  if (t.length <= most) return t;
  const cut = t.slice(0, most + 1);
  const at = cut.lastIndexOf(" ");
  return `${(at > most / 2 ? cut.slice(0, at) : t.slice(0, most)).replace(/[\s,;:.\-]+$/, "")}…`;
}

/** The name a subject is shown by: the person's once they named it; else,
 *  for a stretch of a conversation, the conversation's title as it is now
 *  with the dates its items span, on the person's own clock. */
export function shownName(s: MapSubject): string {
  if (s.nameAccepted || s.kind !== "conversation" || s.first == null || s.last == null) return s.name;
  return `${shortTitle(s.title ?? "") || "A conversation"}, ${stretchDates(s.first, s.last)}`;
}

/** The most characters of a conversation's title under its own circle. */
export const CONVERSATION_NAME_MOST = 26;

export async function loadMap(view: MapView): Promise<MemoryMapData> {
  const map = await invoke<MemoryMapData>("memory_map", { view: { ai: view.ai || null, project: view.project || null, earlier: !!view.earlier, place: view.place || null } });
  // A recent conversation shown by itself: its title cut as a subject's is.
  // Shorter than a subject's: these circles are small and stand close to their place's.
  const groups = map.groups?.map((g) => (g.kind === "conversation" ? { ...g, name: shortTitle(g.name, CONVERSATION_NAME_MOST) || "A conversation" } : g));
  return { ...map, groups, subjects: map.subjects.map((s) => ({ ...s, name: shownName(s) })) };
}

export function renameSubject(id: string, name: string): Promise<void> {
  return invoke("memory_subject_rename", { id, name });
}

/** Who a subject's items are for, in the page's words. */
export function audienceWords(a: MapSubject["audience"]): string {
  switch (a) {
    case "ai":
      return "Only for one AI";
    case "project":
      return "For one project";
    case "local":
      return "For AIs on your own devices";
    case "mixed":
      return "Some for all your AIs, some not";
    default:
      return "For all your AIs";
  }
}

/** "today", "3 days ago", "5 months ago". */
export function ago(ms: number, now = Date.now()): string {
  const days = Math.floor((now - ms) / 86_400_000);
  if (days <= 0) return "today";
  if (days === 1) return "yesterday";
  if (days < 14) return `${days} days ago`;
  if (days < 60) return `${Math.floor(days / 7)} weeks ago`;
  if (days < 730) return `${Math.floor(days / 30)} months ago`;
  return `${Math.floor(days / 365)} years ago`;
}

export const countWords = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
