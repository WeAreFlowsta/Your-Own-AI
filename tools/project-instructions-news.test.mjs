// What the notice above a project's instructions says.
import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";

// The page's core call is not there in this test.
registerHooks({
  resolve: (name, context, next) => {
    if (name.startsWith("@tauri-apps/")) return { url: "data:text/javascript,export const invoke=()=>{}", shortCircuit: true };
    return next(name.startsWith("./") && !/\.\w+$/.test(name) ? `${name}.ts` : name, context);
  },
});
const { draftToSave, givenLine, instructionsLine, newsWords } = await import("../src/utils/projectInstructions.ts");

const now = new Date(2027, 0, 1, 15, 0).getTime();
const one = [{ added: true, code: false, text: "one" }];

test("a change here says when, and offers the newer text first", () => {
  const w = newsWords({ from: "here", at: new Date(2027, 0, 1, 9, 12).getTime(), different: one }, now);
  assert.match(w.says, /^Today at .*12.*\. This is what is different\.$/);
  assert.deepEqual([w.title, w.keep, w.other], ["Changed since you last saw it", "Keep the changes", "Put the old version back"]);
});

test("yesterday, an older day, and a year that is not this one", () => {
  const says = (...d) => newsWords({ from: "here", at: new Date(...d).getTime(), different: one }, now).says;
  assert.match(says(2026, 11, 31, 23, 50), /^Yesterday at /);
  assert.match(says(2026, 11, 2, 8, 0), /^On .*2026/);
});

test("only the order: said so; no time: none made up", () => {
  assert.equal(newsWords({ from: "here", at: null, different: [] }, now).says, "Only the order or the spacing is different.");
});

test("another device is named as such, and never says it was changed here", () => {
  const w = newsWords({ from: "device", at: now, different: one }, now);
  assert.match(w.title, /your devices/);
  assert.match(w.says, /^Written there today at .*would change here\.$/);
});

test("the settings row and the work log say that there is something to see", () => {
  const files = [{ name: "AGENTS.md", main: true, count: 2 }];
  assert.equal(instructionsLine({ files, open: files[0], news: null }), "AGENTS.md · 2 instructions");
  assert.match(instructionsLine({ files, open: files[0], news: { from: "here", at: null, different: [] } }), /changed since you last saw it$/);
  assert.equal(givenLine({ name: "AGENTS.md", count: 2, news: true }), "AGENTS.md · 2 instructions · changed");
});

test("a draft is saved without a heading that has nothing under it any more", () => {
  const draft = "# site\n\n## About\n\n## How\n\n- one\n\n## Before\n\n";
  assert.equal(draftToSave(draft), "# site\n\n## How\n\n- one\n");
  const whole = "# site\n\n## How\n\n- one\n\n## Before\n\n- two\n";
  assert.equal(draftToSave(whole), whole);
});
