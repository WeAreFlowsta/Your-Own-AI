/** "Undo this turn's changes": what is said about the files that are not as
 *  they were after it. Who looks at them: `project_turn_undone` in
 *  `src-tauri/src/project_turn.rs`. */
import type { TurnFiles } from "../types";

/** left = changed by somebody after the turn, and left alone.
 *  stays = still as the turn left it. */
export interface AfterUndo {
  left: string[];
  stays: string[];
}

/** A turn can stand in more than one reply: each file as it was before the
 *  first of them, and as the last left it. */
export function turnFilesOf(parts: (TurnFiles | undefined)[]): TurnFiles | null {
  const known = parts.filter((p): p is TurnFiles => !!p);
  if (!known.length) return null;
  const files = new Map<string, TurnFiles["files"][number]>();
  for (const f of known.flatMap((p) => p.files)) files.set(f.path, { ...f, was: files.has(f.path) ? files.get(f.path)!.was : f.was });
  return { top: known[0].top, files: [...files.values()].filter((f) => f.was !== f.now) };
}

const NAMED = 5;
const named = (paths: string[]) => (paths.length > NAMED ? `${paths.slice(0, NAMED).join(", ")} and ${paths.length - NAMED} more` : paths.join(", "));

export function undoneWords(n: number, after: AfterUndo | null): string {
  const { left, stays } = after ?? { left: [], stays: [] };
  const said: string[] = [];
  if (n > 0) said.push(`Undone: ${n} change${n === 1 ? "" : "s"} from this turn put back the way they were.`);
  else said.push(left.length || stays.length ? "Nothing was put back." : "Undone: nothing was left to put back (the files already matched).");
  if (left.length) said.push(`Left alone, because you changed ${left.length === 1 ? "it" : "them"} since: ${named(left)}.`);
  if (stays.length) said.push(`Not put back, because a command or another program changed ${stays.length === 1 ? "it" : "them"}: ${named(stays)}.`);
  return said.join(" ");
}
