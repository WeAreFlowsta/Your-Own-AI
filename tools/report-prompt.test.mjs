// Report mode for a model that thinks by itself names no thinking tag: a
// tag named in the instructions is a tag the model writes out in its
// thinking, and the engine ends the thinking at the first closing tag.
import { test } from "node:test";
import assert from "node:assert/strict";
import { getModePrompt } from "../src/utils/responseLengthPrompts.ts";

test("the report instructions for a model that thinks by itself name no thinking tag", () => {
  const native = getModePrompt("report", true);
  assert.ok(native.includes("Report Mode"));
  assert.ok(!/<\/?think>/.test(native), native);
});

test("a model with no thinking of its own is still asked to write its thinking in tags", () => {
  const tags = getModePrompt("report", false);
  assert.ok(tags.includes("<think>") && tags.includes("</think>"));
});
