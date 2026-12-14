// The words of a project's menu: times at the end of a row, the line that
// leads to its memory, the name and the shortened path.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";

const src = stripTypeScriptTypes(readFileSync(new URL("../src/utils/projectOverview.ts", import.meta.url), "utf8"))
  .replace(/^import .*@tauri-apps.*$/m, "const invoke = async () => null;");
const m = await import(`data:text/javascript;base64,${Buffer.from(src).toString("base64")}`);

test("a time reads short, from now to years", () => {
  const now = 1_800_000_000_000;
  const at = (mins) => m.shortAgo(now - mins * 60_000, now);
  assert.equal(at(0), "now");
  assert.equal(at(5), "5 min ago");
  assert.equal(at(120), "2 h ago");
  assert.equal(at(60 * 30), "yesterday");
  assert.equal(at(60 * 24 * 3), "3 days ago");
  assert.equal(at(60 * 24 * 21), "3 weeks ago");
  assert.equal(at(60 * 24 * 90), "3 months ago");
  assert.equal(at(60 * 24 * 800), "2 years ago");
});

test("the memory line says what is there, and nothing when nothing is", () => {
  const o = (conversationCount, keptCount) => ({ id: "p", conversations: [], kept: [], conversationCount, keptCount });
  assert.equal(m.memoryLine(o(12, 5)), "12 conversations, 5 kept");
  assert.equal(m.memoryLine(o(1, 0)), "1 conversation");
  assert.equal(m.memoryLine(o(0, 2)), "2 kept");
  assert.equal(m.memoryLine(o(0, 0)), "");
  assert.equal(m.memoryLine(null), "");
});

test("a project is called by its folder's name, and its path is shortened to the home", () => {
  assert.equal(m.leafName("/home/eric/Projects/Website"), "Website");
  assert.equal(m.leafName("/home/eric/Projects/Website/"), "Website");
  assert.equal(m.leafName("C:\\Users\\Eric\\Projects\\Website"), "Website");
  assert.equal(m.displayPath("/home/eric/Projects/Website"), "~/Projects/Website");
  assert.equal(m.displayPath("/Users/eric/Projects/Website"), "~/Projects/Website");
  assert.equal(m.displayPath("C:\\Users\\Eric\\Projects\\Website"), "~\\Projects\\Website");
  assert.equal(m.displayPath("/srv/site"), "/srv/site");
});
