// What the instructions page decides by itself (src/utils/projectInstructions.ts);
// the file's own reading and writing is tested in the app's core.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";

// The file talks to the app's core; only its pure parts are wanted here.
const source = readFileSync(new URL("../src/utils/projectInstructions.ts", import.meta.url), "utf8").replace(/^import .*$/gm, "");
const { draftHome, groupsToShow, instructionCount } = await import(
  "data:text/javascript," + encodeURIComponent(ts.transpileModule(source, { compilerOptions: { module: "esnext", target: "es2022" } }).outputText)
);

const piece = (text, start) => ({ kind: "item", text, start, end: start + text.length });
const group = (heading, at, ...pieces) => ({ heading, at, pieces });

test("a title with nothing under it is not a group of its own", () => {
  const style = group("Style", 40, piece("Short files", 20));
  assert.deepEqual(groupsToShow([group("site", 8), style]), [style]);
  assert.equal(groupsToShow([group("site", 8)]).length, 1, "a file that is only a title can still be added to");
  assert.equal(groupsToShow([style, group("Empty", 60)]).length, 2, "an empty group further down keeps its heading");
});

test("words written while the file changed go back to the same instruction, wherever it is now", () => {
  const now = [group("New", 30, piece("From a pull", 10)), group("Style", 90, piece("Short files", 60))];
  assert.equal(draftHome(now, "Style", "Short files").editing.start, 60);
});

test("when that instruction is gone they become a new one in its group, or in the last one", () => {
  const now = [group("Style", 30), group("Other", 50)];
  assert.deepEqual(draftHome(now, "Style", "Short files"), { addAt: 30 });
  assert.deepEqual(draftHome(now, "Gone", "Short files"), { addAt: 50 });
  assert.deepEqual(draftHome([], "Style", null), { addAt: 0 });
});

test("the count reads as a person says it", () => {
  assert.equal(instructionCount(1), "1 instruction");
  assert.equal(instructionCount(9), "9 instructions");
});
