// An AI's picture keeps its address while it is the same picture, and an
// address that was handed out goes on working after the picture changes
// (a message on screen still shows from it).
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { resolveObjectURL } from "node:buffer";

const src = stripTypeScriptTypes(readFileSync(new URL("../src/utils/aiPictures.ts", import.meta.url), "utf8"));
const m = await import(`data:text/javascript;base64,${Buffer.from(src).toString("base64")}`);

test("the same picture keeps its address", () => {
  const a = m.pictureAddress("ai-1", [1, 2, 3, 4]);
  assert.equal(m.pictureAddress("ai-1", new Uint8Array([1, 2, 3, 4])), a);
});

test("a changed picture gets a new address and the old one still shows", async () => {
  const a = m.pictureAddress("ai-2", [1, 2, 3, 4]);
  const b = m.pictureAddress("ai-2", [1, 2, 3, 5]);
  assert.notEqual(b, a);
  assert.equal((await resolveObjectURL(a)?.arrayBuffer())?.byteLength, 4);
  assert.equal((await resolveObjectURL(b)?.arrayBuffer())?.byteLength, 4);
});

test("two AIs with the same picture each have their own address", () => {
  assert.notEqual(m.pictureAddress("ai-3", [9, 9]), m.pictureAddress("ai-4", [9, 9]));
});
