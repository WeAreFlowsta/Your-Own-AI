/**
 * A project at a glance, for its menu in the header: recent conversations
 * and what was kept for it, read from what this computer holds
 * (`project_overview.rs`). The last answer per folder is kept for the
 * visit, so the menu opens filled and is brought up to date under it.
 */
import { invoke } from "@tauri-apps/api/core";

export interface OverviewConversation {
  hash: string;
  agentKey: string;
  aiName: string;
  title: string | null;
  lastAt: number;
}
export interface OverviewKept {
  id: string;
  text: string;
  asOf: number;
}
export interface ProjectOverview {
  id: string;
  conversations: OverviewConversation[];
  conversationCount: number;
  kept: OverviewKept[];
  keptCount: number;
}

const seen = new Map<string, ProjectOverview>();

export const overviewSeen = (folder: string): ProjectOverview | null => seen.get(folder) ?? null;

export async function loadOverview(folder: string): Promise<ProjectOverview | null> {
  const got = await invoke<ProjectOverview>("project_overview", { folder }).catch(() => null);
  if (got) seen.set(folder, got);
  return got;
}

/** When something was last touched, short enough for the end of a row. */
export function shortAgo(ms: number, now = Date.now()): string {
  const mins = Math.floor((now - ms) / 60_000);
  if (mins < 1) return "now";
  if (mins < 60) return `${mins} min ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours} h ago`;
  const days = Math.floor(hours / 24);
  if (days === 1) return "yesterday";
  if (days < 14) return `${days} days ago`;
  if (days < 60) return `${Math.floor(days / 7)} weeks ago`;
  if (days < 730) return `${Math.floor(days / 30)} months ago`;
  return `${Math.floor(days / 365)} years ago`;
}

/** The one line that leads to everything of the project: what is there, in words. */
export function memoryLine(o: ProjectOverview | null): string {
  if (!o) return "";
  const parts: string[] = [];
  if (o.conversationCount > 0) parts.push(`${o.conversationCount} conversation${o.conversationCount === 1 ? "" : "s"}`);
  if (o.keptCount > 0) parts.push(`${o.keptCount} kept`);
  return parts.join(", ");
}

/** Home-shortened path ("~/Projects/Website"). */
export function displayPath(p: string): string {
  return p.replace(/^\/(home|Users)\/[^/]+/, "~").replace(/^[A-Za-z]:\\Users\\[^\\]+/, "~");
}

/** The project's own name: its folder's ("Website"). */
export function leafName(p: string): string {
  return p.split(/[\\/]/).filter(Boolean).pop() ?? p;
}

/** What the system calls its file manager. */
export function fileManagerName(): string {
  const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;
  if (/Mac/i.test(ua)) return "Finder";
  if (/Windows/i.test(ua)) return "Explorer";
  return "Files";
}

export const RESUME_EVENT = "yoai-resume-conversation";
