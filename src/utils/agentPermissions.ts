/**
 * Agent permissions - one three-level choice, per project:
 *
 *   "ask"  - every action asks (the default).
 *   "auto" - ordinary work inside the project folder runs without asking;
 *            risky, irreversible, or outside-the-folder actions ask. Grey
 *            commands are judged by the AI itself (it proposed them - the
 *            judge call sends nothing it hasn't already seen).
 *   "all"  - nothing asks. Every action still lands in your records.
 *
 * Off by default, everywhere. Settings holds the default for new projects;
 * each project's own choice wins. That choice stays on this computer, in a
 * sealed file the app's core keeps (`src-tauri/src/project_setup.rs`).
 */
import { invoke } from "@tauri-apps/api/core";

export type AgentPermissionMode = "ask" | "auto" | "all";

const KEY_DEFAULT = "agentPermissionsDefault";
/** Where versions before 0.9.9 kept each folder's choice. */
const KEY_BY_FOLDER = "agentPermissionsByFolder";

function read(key: string): string | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string | null): void {
  try {
    if (typeof localStorage === "undefined") return;
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    /* settings are a convenience; never throw into a click */
  }
}

function asMode(v: string | null | undefined): AgentPermissionMode | null {
  return v === "ask" || v === "auto" || v === "all" ? v : null;
}

/** Default mode for projects without their own choice. Ask unless set. */
export function defaultPermissionMode(): AgentPermissionMode {
  return asMode(read(KEY_DEFAULT)) ?? "ask";
}

export function setDefaultPermissionMode(mode: AgentPermissionMode): void {
  write(KEY_DEFAULT, mode === "ask" ? null : mode);
}

function byFolder(): Record<string, AgentPermissionMode> {
  try {
    const raw = read(KEY_BY_FOLDER);
    const parsed = raw ? (JSON.parse(raw) as unknown) : null;
    return parsed && typeof parsed === "object" ? (parsed as Record<string, AgentPermissionMode>) : {};
  } catch {
    return {};
  }
}

/** Move the choices an earlier version kept in the page into the sealed
 *  file. They leave the page only once they are there. */
async function carryFolderModes(): Promise<void> {
  const levels = byFolder();
  if (Object.keys(levels).length) await invoke("carry_project_levels", { levels });
  write(KEY_BY_FOLDER, null);
}

/** The mode a folder opens with: its own choice if it made one, else the default. */
export async function permissionModeForFolder(path: string): Promise<AgentPermissionMode> {
  try {
    await carryFolderModes();
    return asMode(await invoke<string | null>("project_level", { folder: path })) ?? defaultPermissionMode();
  } catch (e) {
    console.warn("[Agent] this folder's permission choice could not be read:", e);
    return asMode(byFolder()[path]) ?? defaultPermissionMode();
  }
}

/** Remember a folder's own choice. */
export async function setPermissionModeForFolder(path: string, mode: AgentPermissionMode): Promise<void> {
  await carryFolderModes();
  await invoke("set_project_level", { folder: path, level: mode });
}

const KEY_BY_TOOLS_AI = "agentPermissionsByToolsAi";

function byToolsAi(): Record<string, AgentPermissionMode> {
  try {
    const raw = read(KEY_BY_TOOLS_AI);
    const parsed = raw ? (JSON.parse(raw) as unknown) : null;
    return parsed && typeof parsed === "object" ? (parsed as Record<string, AgentPermissionMode>) : {};
  } catch {
    return {};
  }
}

/** The mode an AI's tools-in-chat session opens with: its own choice, else the default. */
export function permissionModeForTools(aiId: string | undefined | null): AgentPermissionMode {
  return (aiId ? asMode(byToolsAi()[aiId]) : null) ?? defaultPermissionMode();
}

/** Remember an AI's choice for its tools-in-chat sessions. */
export function setPermissionModeForTools(aiId: string, mode: AgentPermissionMode): void {
  const map = byToolsAi();
  map[aiId] = mode;
  write(KEY_BY_TOOLS_AI, JSON.stringify(map));
}

const CAUTION: AgentPermissionMode[] = ["ask", "auto", "all"];

/** Pure: the tools-in-chat choices after twins folded. For each (twin, leader)
 *  the leader keeps the level the person chose for either; when both had one
 *  and they differ, the more cautious. The twin's own entry goes, so a later
 *  change to the leader is never pulled back by it. */
export function foldedToolsModes(
  map: Record<string, AgentPermissionMode>,
  pairs: { twinId: string; leaderId: string }[],
): Record<string, AgentPermissionMode> {
  const out = { ...map };
  for (const { twinId, leaderId } of pairs) {
    const twin = asMode(out[twinId]);
    if (!twin || twinId === leaderId) continue;
    const leader = asMode(out[leaderId]);
    out[leaderId] = leader ? CAUTION[Math.min(CAUTION.indexOf(leader), CAUTION.indexOf(twin))] : twin;
    delete out[twinId];
  }
  return out;
}

/** Carry the tools-in-chat choices of folded twins to the AIs they are folded
 *  into (`config_sync.rs` `fold_twins`): to the person there was only ever
 *  one AI to choose a level for. `stored`: every stored AI. */
export function carryToolsModesOfFoldedTwins(stored: { id: string; foundingKey?: string; agentPubKey?: string; foldedInto?: string }[]): void {
  const pairs = stored
    .filter((ai) => ai.foldedInto)
    .map((twin) => ({ twinId: twin.id, leaderId: stored.find((ai) => !ai.foldedInto && (ai.foundingKey ?? ai.agentPubKey) === twin.foldedInto)?.id ?? "" }))
    .filter((p) => p.leaderId);
  if (!pairs.length) return;
  const before = byToolsAi();
  const after = foldedToolsModes(before, pairs);
  if (JSON.stringify(before) !== JSON.stringify(after)) {
    write(KEY_BY_TOOLS_AI, Object.keys(after).length ? JSON.stringify(after) : null);
  }
}

/** One-line description per mode - the same words everywhere. */
export const PERMISSION_MODE_COPY: Record<AgentPermissionMode, { label: string; hint: string }> = {
  ask: { label: "Ask every time", hint: "Your AI asks before every command and file change." },
  auto: {
    label: "Auto",
    hint: "Ordinary work in the project folder runs without asking; risky, irreversible, or outside-the-folder actions ask.",
  },
  all: {
    label: "Approve everything",
    hint: "Nothing asks, except what a project always asks about. Every action is still written to your records.",
  },
};

/** Auto/all need harness v0.2.0+ (folder boundary, decision records). Dev
 *  builds (a manually set binary path with no install record) count as
 *  current. */
export const AUTO_PERMISSIONS_MIN_BUILD = "0.2.0";

export function buildSupportsAutoPermissions(installedVersion: string | null | undefined): boolean {
  if (!installedVersion) return true; // dev override path: no install record
  const parse = (v: string) => v.split(".").map((n) => parseInt(n, 10) || 0);
  const [a, b, c] = parse(installedVersion);
  const [x, y, z] = parse(AUTO_PERMISSIONS_MIN_BUILD);
  return a !== x ? a > x : b !== y ? b > y : c >= z;
}
