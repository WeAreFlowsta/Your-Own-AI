import assert from "node:assert/strict";
import test from "node:test";
import { turnFilesOf, undoneWords } from "../src/utils/turnUndo.ts";

test("what an undo says names the files that are not as they were", () => {
  assert.equal(undoneWords(2, null), "Undone: 2 changes from this turn put back the way they were.");
  assert.equal(undoneWords(0, { left: [], stays: [] }), "Undone: nothing was left to put back (the files already matched).");
  assert.equal(
    undoneWords(1, { left: ["a.txt"], stays: ["b.txt", "c.txt"] }),
    "Undone: 1 change from this turn put back the way they were. Left alone, because you changed it since: a.txt. Not put back, because a command or another program changed them: b.txt, c.txt.",
  );
  assert.match(undoneWords(0, { left: ["a.txt"], stays: [] }), /^Nothing was put back\. Left alone/);
  assert.match(undoneWords(0, { left: [], stays: ["1", "2", "3", "4", "5", "6", "7"] }), /1, 2, 3, 4, 5 and 2 more\.$/);
});

test("a turn in more than one reply is looked at from before the first to after the last", () => {
  const part = (...files) => ({ top: "/p", files: files.map(([path, was, now]) => ({ path, was, now })) });
  assert.equal(turnFilesOf([undefined]), null);
  assert.deepEqual(turnFilesOf([part(["a", "1", "2"], ["b", null, "1"]), undefined, part(["a", "2", "3"], ["b", "1", null])]), part(["a", "1", "3"]));
});
