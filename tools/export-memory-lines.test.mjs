// The export's lines about memory for one reply: what it was given and
// what was kept from the exchange (src/utils/exportMemoryLines.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { memoryLines, keptFromConversation } from "../src/utils/exportMemoryLines.ts";

const C = 1_768_896_000_000_000; // 2026-01-20, in microseconds

test("no record: said so, in one line", () => {
  assert.deepEqual(memoryLines(null, [], [1, 2]), ["**Memory given:** no record (memory was not searched for this message)"]);
});

test("the search did not run: the reason is named", () => {
  assert.deepEqual(memoryLines({ search: { ran: false, why_not: "vault_locked" } }, [], [1]), ["**Memory given:** nothing, the search did not run (vault locked)"]);
});

test("searched and nothing given", () => {
  assert.deepEqual(memoryLines({ search: { ran: true, found: 0 }, exchanges: [] }, [], [1]), ["**Memory given:** 0 of 0 found past exchanges"]);
});

test("given exchanges: each by its conversation's day, message and score, never its text", () => {
  const lines = memoryLines(
    { search: { ran: true, found: 3, follow_up: true }, exchanges: [{ hit: { c: C, s: 4 }, score: 0.612, quoted: true }, { hit: { c: C, s: 9 }, score: 0.4 }], lines: ["a note"], note_items: ["it-1", "it-2"] },
    [],
    [1],
  );
  assert.deepEqual(lines, [
    "**Memory given:** 2 of 3 found past exchanges · searched together with the question before · 1 saved note or knowledge line · what is true now, from 2 kept items",
    "- conversation of 2026-01-20, message 4 · score 0.61 · quoted in the reply",
    "- conversation of 2026-01-20, message 9 · score 0.40",
  ]);
});

test("what was kept from the exchange follows, only for this reply's messages", () => {
  const items = [
    { text: "Free delivery starts at $60.", item: { state: "current", source: { ptr: { c: C, s: 6 } } } },
    { text: "Hire a Saturday helper.", item: { state: "done", source: { ptr: { c: C, s: 2 } } } },
    { text: "From another conversation.", item: { state: "current", source: { ptr: { c: C + 5_000_000, s: 6 } } } },
    { text: "A note with no place.", item: { state: "current", source: { ptr: null } } },
  ];
  // The conversation's start may arrive in milliseconds.
  const kept = keptFromConversation(items, C / 1000);
  assert.deepEqual(kept.map((k) => k.s), [2, 6]);
  assert.deepEqual(memoryLines(null, kept, [6, 7]).slice(1), ["", "**Kept in memory from this exchange:**", "- Free delivery starts at $60."]);
  assert.deepEqual(memoryLines(null, kept, [2, 3]).slice(1), ["", "**Kept in memory from this exchange:**", "- Hire a Saturday helper. (done)"]);
  assert.equal(memoryLines(null, kept, [10, 11]).length, 1);
});
