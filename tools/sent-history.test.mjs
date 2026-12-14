// Up and Down in the message field: the rules in src/utils/sentHistory.ts,
// run on the file itself (its type marks are taken off first).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { stripTypeScriptTypes } from "node:module";

const source = readFileSync(new URL("../src/utils/sentHistory.ts", import.meta.url), "utf8");
const file = join(mkdtempSync(join(tmpdir(), "sent-history-")), "sentHistory.mjs");
writeFileSync(file, stripTypeScriptTypes(source));
const { sentTexts, stepSent } = await import(file);

const SENT = ["first question", "second question", "third\nwith two lines"];
/** Press keys one after another from a field holding `start`; the texts the field shows. */
const press = (keys, start = "", sent = SENT) => {
  let text = start;
  let recall = null;
  const shown = [];
  for (const key of keys) {
    const step = stepSent(sent, text, recall, key, false);
    if (step) ({ text, recall } = step);
    shown.push(step ? text : "(caret)");
  }
  return shown;
};

test("the list is the person's own messages, oldest first", () => {
  const messages = [
    { role: "user", content: "hello" },
    { role: "assistant", content: "hi" },
    { role: "user", content: "  again " },
    { role: "user", content: "again" },
    { role: "user", content: "" },
    { role: "assistant", content: "ok" },
    { role: "user", content: "hello" },
  ];
  assert.deepEqual(sentTexts(messages), ["hello", "again", "hello"]);
});

test("Up steps back through what was sent, and stops at the oldest", () => {
  assert.deepEqual(press(["up", "up", "up", "up"]), ["third\nwith two lines", "second question", "first question", "first question"]);
});

test("Down steps forward, and past the newest the field is empty again", () => {
  assert.deepEqual(press(["up", "up", "down", "down"]), [SENT[2], SENT[1], SENT[2], ""]);
  // An Up pressed by accident: one Down undoes it.
  assert.deepEqual(press(["up", "down"]), [SENT[2], ""]);
});

test("a one-line draft is kept and comes back after the newest", () => {
  assert.deepEqual(press(["up", "up", "down", "down"], "half a thought"), [SENT[2], SENT[1], SENT[2], "half a thought"]);
});

test("Down in a field that is not stepping moves the caret", () => {
  assert.equal(stepSent(SENT, "", null, "down", false), null);
  assert.equal(stepSent(SENT, "typing", null, "down", false), null);
});

test("in a draft of several lines the arrows belong to the caret", () => {
  assert.equal(stepSent(SENT, "line one\nline two", null, "up", false), null);
  // One long line that wraps on screen counts as several.
  assert.equal(stepSent(SENT, "a very long line", null, "up", true), null);
  // An empty field never wraps, whatever the layout says.
  assert.ok(stepSent(SENT, "", null, "up", true));
});

test("a recalled message that was edited is a draft, not a step", () => {
  const first = stepSent(SENT, "", null, "up", false);
  const second = stepSent(SENT, SENT[1], stepSent(SENT, first.text, first.recall, "up", false).recall, "down", false);
  assert.equal(second.text, SENT[2]);
  // Edited: Down is the caret's; Up starts again from the newest, keeping the edit as the draft.
  const edited = "second question, reworded";
  const standing = { at: 1, shown: SENT[1], draft: "" };
  assert.equal(stepSent(SENT, edited, standing, "down", false), null);
  assert.deepEqual(stepSent(SENT, edited, standing, "up", false), { text: SENT[2], recall: { at: 2, shown: SENT[2], draft: edited } });
});

test("a standing from another conversation is not used", () => {
  const standing = { at: 2, shown: SENT[2], draft: "" };
  const other = ["only message here"];
  assert.equal(stepSent(other, SENT[2], standing, "down", false), null);
  assert.equal(stepSent([], "", null, "up", false), null);
});

test("the field's trailing line break does not end the stepping", () => {
  const standing = { at: 1, shown: SENT[1], draft: "" };
  assert.equal(stepSent(SENT, SENT[1] + "\n", standing, "up", false).text, SENT[0]);
});
