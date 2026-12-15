/**
 * Conversations brought in from other AI tools on this computer: the shapes
 * the backend answers with (`tool_import_status`) and the words the Imports
 * page says about each tool.
 */

export interface ToolFolder {
  /** The folder's name in the tool's own store: what a choice names. */
  key: string;
  /** The folder on this computer its sessions were started in. */
  folder: string | null;
  name: string;
  sessions: number;
  on: boolean;
}

export interface ToolChoice {
  tool: string;
  mode: "off" | "once" | "realtime";
  aiId: string;
  aiName: string;
  onlyPerson: boolean;
  foldersOff: string[];
  /** Bring the tool's notes for each project into that project's memory too. */
  memory: boolean;
}

export interface ToolStatus {
  tool: string;
  found: boolean;
  sessions: number;
  folders: ToolFolder[];
  choice: ToolChoice;
  /** Sessions brought in so far, and their messages. */
  taken: number;
  messages: number;
  /** Sessions with something still to bring in. */
  behind: number;
  running: boolean;
  /** The notes the tool keeps for its projects; 0 for a tool that keeps none per project. */
  notes: number;
}

const NAMES: Record<string, string> = {
  "claude-code": "Claude Code",
  codex: "Codex",
  cursor: "Cursor",
  opencode: "OpenCode",
};

export function toolName(tool: string): string {
  return NAMES[tool] ?? tool;
}

/** The tool an item or a change came from, when it was brought in from
 *  a tool's notes (`import:<tool>`); otherwise "". */
export function broughtInFrom(by: string | null | undefined): string {
  const s = String(by ?? "");
  return s.startsWith("import:") ? toolName(s.slice(7)) : "";
}

const count = (n: number, one: string, many: string) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;

/** The one line a tool's row says: what is there, and what has been done. */
export function toolLine(t: ToolStatus): string {
  const there = `${count(t.sessions, "session", "sessions")} in ${count(t.folders.length, "project", "projects")}`;
  const brought = `${count(t.taken, "session", "sessions")} brought in`;
  if (t.choice.mode === "once" || (t.running && t.choice.mode !== "realtime")) {
    return `Importing: ${brought} of ${t.taken + t.behind}.`;
  }
  if (t.choice.mode === "realtime") {
    const to = t.choice.aiName ? ` to ${t.choice.aiName}` : "";
    return t.behind > 0
      ? `Realtime sync is on${to}. ${brought}, ${t.behind} still to come.`
      : `Realtime sync is on${to}. ${brought}.`;
  }
  if (t.taken > 0) {
    return t.behind > 0
      ? `${there}. ${brought}; ${t.behind} ${t.behind === 1 ? "has" : "have"} more since.`
      : `${there}. All brought in.`;
  }
  return `${there}. Nothing is read until you choose.`;
}

/** The folders left out after one is switched on or off. */
export function folderChange(off: string[], key: string, on: boolean): string[] {
  const rest = off.filter((k) => k !== key);
  return on ? rest : [...rest, key];
}
