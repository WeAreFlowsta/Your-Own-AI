/**
 * A chat reply that reached its length limit goes on by itself: what is
 * whole of it is kept, the model is asked for the rest, and the two are put
 * together as one reply. Until 0.9.9 such a reply ended in the middle of a
 * line and looked finished.
 */
import { insideCodeBlock } from "./replyBoundary";

/** How often one reply is asked to go on. */
export const GO_ON_AT_MOST = 3;

/** The room a further part needs to be worth asking for, in tokens. */
export const ROOM_TO_GO_ON = 1_500;

/** What the model is asked, after its own unfinished reply. */
export const goOnWords = (kept: string): string =>
  insideCodeBlock(kept)
    ? "[Your reply reached its length limit inside a code block. Go on with the next line of that code, with the same indentation. Do not open a new code block, do not repeat a line, and do not comment on this note. When the code is finished, close the block and finish the reply.]"
    : "[Your reply reached its length limit. Go on right after its last words, in the same language and form. Do not repeat anything, do not start over, and do not comment on this note.]";

/** The reply up to its last whole line of code, or its last whole sentence. */
export function wholePart(text: string): string {
  const t = text.trimEnd();
  const lineAt = t.lastIndexOf("\n");
  if (insideCodeBlock(t)) {
    // The line that opens the block is whole only when a line follows it.
    return lineAt < 0 ? t : t.slice(0, lineAt);
  }
  // The text ended at a line's end: nothing was cut in the middle.
  if (/\n\s*$/.test(text)) return t;
  const last = t.slice(lineAt + 1);
  const ends = [...last.matchAll(/[.!?。！？]["')\]*_`]*(?=\s|$)/g)].pop();
  if (ends) return t.slice(0, lineAt + 1 + ends.index + ends[0].length);
  // One line with no sentence in it (a list row, a table row): it goes, when
  // there is something above it.
  return lineAt > 0 ? t.slice(0, lineAt).trimEnd() : t;
}

/** How many lines at the end of `kept` the next part says again. */
function saidAgain(kept: string[], next: string[]): number {
  for (let n = Math.min(kept.length, next.length, 40); n > 0; n--) {
    const same = next.slice(0, n).every((l, i) => l.trimEnd() === kept[kept.length - n + i].trimEnd());
    // One short line, such as "}", may well be the next line of the code.
    if (same && (n > 1 || next[0].trim().length > 12)) return n;
  }
  return 0;
}

const BLOCK_START = /^(?:#{1,6} |[-*+] |\d+[.)] |\||>|```|\n)/;

/** `kept` and the part that came after it, as one reply. */
export function joined(kept: string, next: string): string {
  const inCode = insideCodeBlock(kept);
  let n = next.replace(/^\s*\n/, "").trimEnd();
  if (!n.trim()) return kept;
  if (inCode) {
    // Many models open the block again all the same.
    n = n.replace(/^\s*```[^\n`]*\n/, "");
    const lines = n.split("\n");
    return `${kept}\n${lines.slice(saidAgain(kept.split("\n"), lines)).join("\n")}`.trimEnd();
  }
  // A row after a row stays in its list or table.
  const lastLine = kept.slice(kept.lastIndexOf("\n") + 1);
  const between = (part: string) => (BLOCK_START.test(lastLine) && BLOCK_START.test(part) && !/^(#|```)/.test(part) ? "\n" : "\n\n");
  const lines = n.split("\n");
  const again = saidAgain(kept.split("\n"), lines);
  if (again) {
    const rest = lines.slice(again).join("\n").replace(/^\n+/, "");
    return rest.trim() ? kept + between(rest) + rest : kept;
  }
  n = n.trimStart();
  if (BLOCK_START.test(n)) return kept + between(n) + n;
  return `${kept} ${n}`;
}

/** A reply that says the same thing over and over: asking for more brings
 *  more of it. Its last words stand three times or more near its end. */
export function goesInCircles(text: string): boolean {
  const tail = text.trimEnd().slice(-6_000);
  const end = tail.slice(-120);
  if (end.length < 120) return false;
  let count = 0;
  for (let at = tail.indexOf(end); at >= 0; at = tail.indexOf(end, at + 1)) count++;
  return count >= 3;
}
