// The record of a deleted AI: once per AI, real keys only, newest 500.
import test from "node:test";
import assert from "node:assert/strict";
import { withDeletedAi } from "../src/utils/deletedAis.ts";

test("a delete is noted once, after what was there", () => {
  const a = withDeletedAi(undefined, "key-a", 1);
  assert.deepEqual(a, [{ founding: "key-a", at: 1 }]);
  const b = withDeletedAi(a, "key-b", 2);
  assert.deepEqual(b.map((d) => d.founding), ["key-a", "key-b"]);
  assert.deepEqual(withDeletedAi(b, "key-a", 9), b);
});

test("an AI with no key is not noted, and junk in the list is dropped", () => {
  assert.deepEqual(withDeletedAi([{ founding: "" }, null, "x", { founding: "key-a", at: 1 }], "", 5), [{ founding: "key-a", at: 1 }]);
});

test("the list keeps the newest 500", () => {
  let list = [];
  for (let i = 0; i < 520; i++) list = withDeletedAi(list, `key-${i}`, i);
  assert.equal(list.length, 500);
  assert.equal(list[0].founding, "key-20");
  assert.equal(list[499].founding, "key-519");
});
