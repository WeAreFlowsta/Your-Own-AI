// A read the helper turned away for size is told apart from a failure by
// the tool's own words, in both forms it uses (whole file, and a range).
import test from "node:test";
import assert from "node:assert/strict";
import { tooLargeToRead } from "../src/utils/actionLabels.ts";

test("the helper's two size refusals are recognized", () => {
  assert.equal(tooLargeToRead("File content (45995 tokens) exceeds maximum allowed tokens (25000 tokens).\nPlease use offset and limit parameters to read a shorter range"), true);
  assert.equal(tooLargeToRead("The requested line range (offset=1, limit=120) contains 25547 tokens, which exceeds the maximum allowed tokens (131072 tokens).\nAbout 96 lines fit in one read from offset=1: use `limit`=96 or less."), true);
});

test("other failures stay failures", () => {
  assert.equal(tooLargeToRead("File not found: notes.md"), false);
  assert.equal(tooLargeToRead("Tool `read_file` was not executed: permission denied"), false);
  assert.equal(tooLargeToRead(""), false);
  assert.equal(tooLargeToRead(undefined), false);
});
