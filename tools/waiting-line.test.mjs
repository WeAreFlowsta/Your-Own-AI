// The working line while a turn waits on a model that has sent nothing:
// what it says at each length of silence, for an online model, the
// person's own server, and a model on this computer.
import test from "node:test";
import assert from "node:assert/strict";
import { waitingLine } from "../src/utils/actionLabels.ts";

const LONG = "Still thinking. A large request can take a minute or two.";

test("an online model: the status, then no reply yet, then a long wait said as one", () => {
  assert.equal(waitingLine("Thinking", "gemini-4-neon", 0), "Thinking");
  assert.equal(waitingLine("Thinking", "gemini-4-neon", 14), "Thinking");
  assert.equal(waitingLine("Thinking", "gemini-4-neon", 15), "Waiting on gemini-4-neon - no reply yet");
  assert.equal(waitingLine("Thinking", "gemini-4-neon", 29), "Waiting on gemini-4-neon - no reply yet");
  assert.equal(waitingLine("Thinking", "gemini-4-neon", 30), LONG);
  assert.equal(waitingLine("Thinking", "gemini-4-neon", 280), LONG);
});

test("the person's own server keeps the earlier line however long it is", () => {
  assert.equal(waitingLine("Thinking", "your server", 20), "Waiting on your server - no reply yet");
  assert.equal(waitingLine("Thinking", "your server", 300), "Waiting on your server - no reply yet");
});

test("a model on this computer, and any other status, are left as they are", () => {
  assert.equal(waitingLine("Thinking", "", 120), "Thinking");
  assert.equal(waitingLine("Thinking", undefined, 120), "Thinking");
  assert.equal(waitingLine("Reading notes.md", "gemini-4-neon", 120), "Reading notes.md");
});
