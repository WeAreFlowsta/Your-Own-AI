/**
 * The export's lines about memory, for one reply: what memory gave it
 * (pointers and scores from the record kept with the reply, never the text
 * of another conversation) and what was kept in memory from the exchange
 * afterward. Nothing here is shown in the app: it is for reading an export
 * when a reply used memory it should not have, or missed memory it needed.
 */

/** A kept item with the message it came from. */
export interface KeptFrom {
  text: string;
  state: string;
  /** The conversation's start and the message's sequence. */
  c: number;
  s: number;
}

type Ptr = { c?: number; s?: number };
type Given = {
  search?: { ran?: boolean; why_not?: string | null; found?: number; given?: number; follow_up?: boolean; withheld?: number };
  exchanges?: { hit?: Ptr; score?: number; quoted?: boolean }[];
  lines?: string[];
  note_items?: string[];
  left_out?: unknown[];
};

/** Microseconds or milliseconds, as milliseconds. */
const ms = (t: number) => (t > 1e15 ? t / 1000 : t);
const day = (t: number) => new Date(ms(t)).toISOString().slice(0, 10);
const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** The items kept from one conversation, from all the items held. */
export function keptFromConversation(items: unknown[], startedAt: number): KeptFrom[] {
  const out: KeptFrom[] = [];
  for (const raw of items) {
    const i = raw as { text?: string; item?: { state?: string; source?: { ptr?: Ptr | null } } };
    const p = i?.item?.source?.ptr;
    if (!p || typeof p.c !== "number" || typeof p.s !== "number" || !i.text) continue;
    if (Math.abs(ms(p.c) - ms(startedAt)) > 1) continue;
    out.push({ text: i.text, state: i.item?.state ?? "", c: p.c, s: p.s });
  }
  return out.sort((a, b) => a.s - b.s || a.text.localeCompare(b.text));
}

/**
 * The lines for one reply. `given` is the record kept with the reply (null
 * when memory was not searched for the message, or the reply is from
 * before records were kept); `sequences` are the reply's own sequence and
 * its question's, which a kept item points at.
 */
export function memoryLines(given: unknown, kept: KeptFrom[], sequences: number[]): string[] {
  const out: string[] = [];
  const g = given as Given | null | undefined;
  if (!g || !g.search) {
    out.push("**Memory given:** no record (memory was not searched for this message)");
  } else if (!g.search.ran) {
    out.push(`**Memory given:** nothing, the search did not run (${String(g.search.why_not ?? "unknown").replace(/_/g, " ")})`);
  } else {
    const exchanges = g.exchanges ?? [];
    const extra: string[] = [];
    if (g.search.follow_up) extra.push("searched together with the question before");
    if (g.lines?.length) extra.push(count(g.lines.length, "saved note or knowledge line", "saved notes or knowledge lines"));
    if (g.note_items?.length) extra.push(`what is true now, from ${count(g.note_items.length, "kept item", "kept items")}`);
    if (g.left_out?.length) extra.push(`${g.left_out.length} left out as replaced`);
    if (g.search.withheld) extra.push(`${count(g.search.withheld, "conversation", "conversations")} this AI may not use`);
    const tail = extra.length ? ` · ${extra.join(" · ")}` : "";
    out.push(`**Memory given:** ${exchanges.length} of ${g.search.found ?? exchanges.length} found past ${exchanges.length === 1 ? "exchange" : "exchanges"}${tail}`);
    for (const e of exchanges) {
      const where = typeof e.hit?.c === "number" ? `conversation of ${day(e.hit.c)}, message ${e.hit?.s ?? "?"}` : "an exchange";
      out.push(`- ${where} · score ${(e.score ?? 0).toFixed(2)}${e.quoted ? " · quoted in the reply" : ""}`);
    }
  }
  const mine = kept.filter((k) => sequences.includes(k.s));
  if (mine.length) {
    out.push("");
    out.push("**Kept in memory from this exchange:**");
    for (const k of mine) out.push(`- ${k.text.replace(/\s+/g, " ").trim()}${k.state && k.state !== "current" ? ` (${k.state.replace(/_/g, " ")})` : ""}`);
  }
  return out;
}
