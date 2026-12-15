// The words for a project turn that is not sent because the offline model's
// window cannot hold it (src/utils/actionLabels.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { noRoomWords, refusedForRoom, modelLabel } from "../src/utils/actionLabels.ts";

test("the reason names the model and its room, and is not an error line", () => {
  const { reason } = noRoomWords({ window: 8192, model: "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf", bigger: null }, false);
  assert.match(reason, /^This was not sent\. Ministral-3-3B-Instruct-2512 holds about 8k tokens/);
  assert.doesNotMatch(reason, /API error|exceeds|gguf/i);
});

test("the way up names a model on this computer when one can run the project", () => {
  const { offer } = noRoomWords({ window: 8192, model: "a.gguf", bigger: "Qwen3.5-4B-Opus-Distilled-Q4_K_M.gguf" }, false);
  assert.match(offer, /^Qwen3\.5-4B-Opus-Distilled on this computer can run this project\./);
  assert.match(offer, /optional paid service, and everything offline stays free/);
});

test("with no such model, the Offline Models page is the door; a plan is said as theirs", () => {
  const { offer } = noRoomWords({ window: 4096, model: "a.gguf" }, true);
  assert.match(offer, /marked "Agentic" on the Offline Models page/);
  assert.match(offer, /Your plan's online models can too\./);
  assert.doesNotMatch(offer, /paid/);
});

test("the engine's refusal for room is recognized, other errors are not", () => {
  assert.equal(refusedForRoom("API error (status 400): request (8658 tokens) exceeds the available context size (8192 tokens), try increasing it"), true);
  assert.equal(refusedForRoom("API error (status 500): overloaded"), false);
  assert.equal(refusedForRoom(undefined), false);
  assert.equal(modelLabel("Qwen3.5-4B-Opus-Distilled-Q4_K_M.gguf"), "Qwen3.5-4B-Opus-Distilled");
});
