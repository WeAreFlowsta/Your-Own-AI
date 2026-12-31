// The words for a project turn that is not sent because the offline model's
// window cannot hold it (src/utils/actionLabels.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { noRoomWords, doorWords, offerOnceDownloading, outOfRoomWords, refusedForRoom, modelLabel } from "../src/utils/actionLabels.ts";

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

test("with no such model and none in the catalog that fits, it says so; a plan is said as theirs", () => {
  const { offer } = noRoomWords({ window: 4096, model: "a.gguf" }, true);
  assert.match(offer, /^No offline model that runs projects fits this computer\./);
  assert.match(offer, /Your plan's online models can too\./);
  assert.doesNotMatch(offer, /paid|Offline Models page/);
});

test("a model in the catalog that can run the project is named; its download is the button, not a sentence", () => {
  const { offer } = noRoomWords({ window: 8192, model: "a.gguf" }, false, { kind: "get", filename: "o.gguf", label: "Ornith 1.5 9B", sizeGb: 5.6 });
  assert.match(offer, /^Ornith 1\.5 9B can run this project on this computer\./);
  assert.doesNotMatch(offer, /Download|GB/);
});

test("one already downloading is said as on its way; one the drive cannot take says the room it needs", () => {
  assert.match(doorWords({ kind: "getting", label: "Ornith 1.5 9B" }), /is downloading and can run this project\. Ask again when it is ready\.$/);
  assert.match(doorWords({ kind: "no-space", label: "Ornith 1.5 9B", needGb: 11 }), /needs 11 GB free/);
});

test("an installed model that can run it outranks the catalog", () => {
  const { offer } = noRoomWords({ window: 8192, model: "a.gguf", bigger: "b.gguf" }, false, { kind: "get", filename: "o.gguf", label: "Ornith 1.5 9B", sizeGb: 5.6 });
  assert.match(offer, /^b on this computer can run this project\./);
});

test("the engine's refusal for room is recognized, other errors are not", () => {
  assert.equal(refusedForRoom("API error (status 400): request (8658 tokens) exceeds the available context size (8192 tokens), try increasing it"), true);
  assert.equal(refusedForRoom("API error (status 500): overloaded"), false);
  assert.equal(refusedForRoom(undefined), false);
  assert.equal(modelLabel("Qwen3.5-4B-Opus-Distilled-Q4_K_M.gguf"), "Qwen3.5-4B-Opus-Distilled");
});

test("pressing Download turns the line into 'is downloading' and takes the button away", () => {
  const get = { filename: "o.gguf", label: "Ornith 1.5 9B", sizeGb: 5.6 };
  const { offer } = noRoomWords({ window: 8192, model: "a.gguf" }, false, { kind: "get", ...get });
  const after = offerOnceDownloading({ text: offer, plan: false, get });
  assert.equal(after.get, undefined);
  assert.match(after.text, /^Ornith 1\.5 9B is downloading and can run this project\. Ask again when it is ready\. Online models can too\./);
});

test("a reply that never fits is said in plain words, other errors are left as they are", () => {
  const words = outOfRoomWords("Response truncated by max_tokens");
  assert.match(words, /too long for this model's context/);
  assert.match(words, /Performance settings/);
  assert.doesNotMatch(words, /max_tokens|truncated/);
  assert.equal(outOfRoomWords("API error (status 500): overloaded"), null);
  assert.equal(outOfRoomWords(undefined), null);
});
