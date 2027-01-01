// A draft of a project's instructions outlives the page (src/utils/instructionsDraft.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";

globalThis.__calls = [];
registerHooks({
  resolve: (name, context, next) =>
    name.startsWith("@tauri-apps/")
      ? { url: "data:text/javascript,export const invoke=(c,a)=>new Promise((ok,no)=>globalThis.__calls.push({c,a,ok,no}))", shortCircuit: true }
      : next(/^\.\.?\//.test(name) && !/\.[a-z]+$/.test(name) ? `${name}.ts` : name, context),
});
const { cancelDraft, draftOf, startDraft } = await import("../src/utils/instructionsDraft.ts");
const last = (c) => globalThis.__calls.filter((x) => x.c === c).at(-1);
const settle = () => new Promise((r) => setTimeout(r, 5));
const AI = { id: "a", name: "Reeves" };

test("what was written is there when the page is opened again", async () => {
  void startDraft("/p/one", AI);
  assert.equal(draftOf("/p/one").by, "Reeves");
  last("draft_project_instructions").ok({ open: {}, files: [] });
  await settle();
  assert.equal(draftOf("/p/one").kind, "ready");
});

test("a stopped one changes nothing when it ends, and the next one counts", async () => {
  void startDraft("/p/two", AI);
  const old = last("draft_project_instructions");
  void cancelDraft("/p/two");
  assert.equal(draftOf("/p/two"), null);
  void startDraft("/p/two", AI);
  old.no("stopped");
  await settle();
  assert.equal(draftOf("/p/two").kind, "writing", "the stopped one's end is not this one's");
  last("draft_project_instructions").no("It could not.");
  await settle();
  assert.deepEqual(draftOf("/p/two"), { kind: "trouble", words: "It could not." });
});

test("one is written at a time, and another project's page says so", async () => {
  void startDraft("/p/three", AI);
  const before = globalThis.__calls.length;
  void startDraft("/p/four", AI);
  assert.equal(globalThis.__calls.length, before);
  assert.match(draftOf("/p/four").words, /Another project/);
  assert.equal(draftOf("/p/three").kind, "writing");
});
