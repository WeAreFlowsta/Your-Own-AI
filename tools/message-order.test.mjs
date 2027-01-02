// The order of a conversation's messages, and the places a turn takes.
import test from "node:test";
import assert from "node:assert/strict";
const { inOrder, placesFrom, withTurn } = await import("../src/utils/messageOrder.ts");

const m = (sequence, role, timestamp, hash = `h${timestamp}`) => ({ sequence, role, timestamp, hash });
const said = (list) => [...list].sort(inOrder).map((x) => `${x.role[0]}${x.timestamp}`).join(" ");

test("a turn takes both its places at once, and the next one starts after them", () => {
  const first = placesFrom(0);
  const second = placesFrom(first.next);
  assert.deepEqual([first.question, first.reply, second.question, second.reply], [0, 1, 2, 3]);
});

test("an answer that shares its number with the next question goes before it", () => {
  // Recorded before 0.9.9: the second question was sent before the first answer was recorded.
  assert.equal(said([m(0, "user", 10), m(1, "user", 20), m(1, "assistant", 21), m(2, "assistant", 30)]), "u10 a21 u20 a30");
});

test("two devices that wrote while apart: by time, as before", () => {
  assert.equal(said([m(4, "user", 50), m(4, "user", 40), m(5, "assistant", 51), m(5, "assistant", 41)]), "u40 u50 a41 a51");
});

test("numbers with a gap between them are in order", () => {
  assert.equal(said([m(7, "assistant", 3), m(2, "user", 2), m(0, "user", 1)]), "u1 u2 a3");
});

const say = (role, content) => ({ role, content });
const words = (list) => list.map((x) => x.content).join(" ");

test("an answer not recorded yet goes under its own question, not at the end", () => {
  const recorded = [say("user", "q1"), say("user", "q2"), say("assistant", "a2")];
  assert.equal(words(withTurn(recorded, say("user", "q1"), say("assistant", "a1"))), "q1 a1 q2 a2");
});

test("a turn of which nothing is recorded goes at the end, its question first", () => {
  assert.equal(words(withTurn([say("user", "q1"), say("assistant", "a1")], say("user", "q2"), say("assistant", "a2"))), "q1 a1 q2 a2");
  assert.equal(words(withTurn([], say("user", "q"), null)), "q");
  assert.equal(words(withTurn([say("user", "q")], say("user", "q"), null)), "q");
});

test("the same question asked twice: the answer goes to the one without", () => {
  const recorded = [say("user", "q"), say("assistant", "a1"), say("user", "q")];
  assert.equal(words(withTurn(recorded, say("user", "q"), say("assistant", "a2"))), "q a1 q a2");
});
