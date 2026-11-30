// How full a project session's context is, and whether the session shrinks
// it by itself. The figures are the project program's own count
// (`agent_context_info`); the choice is kept in this browser's storage and
// told to the session when it opens.

/** How full the open session's context is. */
export interface ProjectContext {
  used: number;
  total: number;
  /** Percent of the window in use, 0 to 100. */
  percent: number;
  /** The percent at which the session compacts by itself (100: it does not). */
  compacts_at: number;
  /** Times this session has compacted. */
  compactions: number;
}

/** What the ring says about the room left: plenty, getting close, nearly full. */
export type ContextLevel = "room" | "close" | "full";

/** From this percent the ring warns. */
export const CLOSE_FROM = 75;
/** From this percent it says the context is nearly full. */
export const FULL_FROM = 90;
/** A session that has compacted this many times is better split. */
export const MANY_COMPACTIONS = 3;

export function contextLevel(percent: number): ContextLevel {
  if (percent >= FULL_FROM) return "full";
  if (percent >= CLOSE_FROM) return "close";
  return "room";
}

/** One line for the ring's tooltip and its panel. */
export function contextLine(c: ProjectContext | null): string {
  if (!c) return "Context: not known yet";
  return `Context ${c.percent}% full: ${c.used.toLocaleString()} of ${c.total.toLocaleString()} tokens`;
}

/** What happens next, under that line. */
export function compactLine(c: ProjectContext | null, auto: boolean): string {
  if (!auto) return "It is not compacted by itself. Compact it when you choose.";
  const at = c && c.compacts_at < 100 ? c.compacts_at : 85;
  return `Compacts by itself at ${at}%: the earlier work is summed up and kept on file.`;
}

const AUTO_KEY = "project-auto-compact";

/** Does a project session compact by itself? On unless turned off. */
export function autoCompactOn(): boolean {
  try {
    return localStorage.getItem(AUTO_KEY) !== "off";
  } catch {
    return true;
  }
}

export function setAutoCompact(on: boolean) {
  try {
    if (on) localStorage.removeItem(AUTO_KEY);
    else localStorage.setItem(AUTO_KEY, "off");
  } catch {
    /* storage is off: the choice lasts for this run */
  }
}

/** What a person sends to compact the context now. */
export const COMPACT_COMMAND = "/compact";

/** Is this text a command for the project program itself (not words for the
 *  AI)? It goes to the program alone, with nothing put in front of it. */
export function isProgramCommand(text: string): boolean {
  return text.trim() === COMPACT_COMMAND;
}

/** What each permission choice means, in one line. */
export const PERMISSION_HINTS: Record<"ask" | "auto" | "all", string> = {
  ask: "Your AI asks before every command and file change.",
  auto: "Ordinary work in this folder runs without asking; risky, irreversible, or outside-the-folder actions ask.",
  all: "Nothing asks. Every action is still written to your records.",
};
export const PERMISSION_NAMES: Record<"ask" | "auto" | "all", string> = { ask: "Ask", auto: "Auto", all: "Everything" };
