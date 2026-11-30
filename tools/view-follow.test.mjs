// Where the chat's view rests: the rule in src/utils/viewFollow.ts, run on
// the file itself (its type marks are taken off first).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { stripTypeScriptTypes } from "node:module";

const source = readFileSync(new URL("../src/utils/viewFollow.ts", import.meta.url), "utf8");
const file = join(mkdtempSync(join(tmpdir(), "view-follow-")), "viewFollow.mjs");
writeFileSync(file, stripTypeScriptTypes(source));
const { restingTop, anchorTop, atRest, END_MARGIN, FOLLOW_SLACK, TOP_GAP, REPLY_IN_VIEW } = await import(file);

const PAGE = 600;

test("a question is put just under the top of the page, never flush with it", () => {
  // The question is 2,000 down and 80 tall; the reply starts under it.
  assert.equal(anchorTop(2000, 2096, PAGE), 2000 - TOP_GAP);
});

test("a question taller than the page leaves the start of its reply in view", () => {
  // A paste 900 tall on a page of 600: the reply's picture and buttons
  // would be off the bottom with the question's top at the top.
  const replyTop = 2000 + 900 + 16;
  const at = anchorTop(2000, replyTop, PAGE);
  assert.equal(at, replyTop - (PAGE - REPLY_IN_VIEW));
  // What is in view: the end of the question and the start of the reply.
  assert.ok(at > 2000 && replyTop - at <= PAGE - REPLY_IN_VIEW);
});

test("a question that just fits is not moved further than its own top", () => {
  assert.equal(anchorTop(2000, 2000 + PAGE - REPLY_IN_VIEW - TOP_GAP, PAGE), 2000 - TOP_GAP);
});

test("a reply shorter than the page leaves the question at the top", () => {
  // The question is 2,000 down; the reply so far ends 150 under it. The
  // space kept under a new reply lets the page scroll that far.
  assert.equal(restingTop(2000, 2150, PAGE, 2100), 2000);
});

test("nothing moves while the reply grows inside the page", () => {
  for (const end of [2050, 2300, 2500, 2000 + PAGE - END_MARGIN]) {
    assert.equal(restingTop(2000, end, PAGE, 5000), 2000, `end at ${end}`);
  }
});

test("once the reply is longer than the page its end stays just above the bottom", () => {
  assert.equal(restingTop(2000, 2900, PAGE, 5000), 2900 - PAGE + END_MARGIN);
  assert.equal(restingTop(2000, 4000, PAGE, 5000), 4000 - PAGE + END_MARGIN);
});

test("a smaller page starts following sooner, a larger one later", () => {
  assert.equal(restingTop(2000, 2500, 400, 5000), 2500 - 400 + END_MARGIN);
  assert.equal(restingTop(2000, 2500, 900, 5000), 2000);
});

test("a conversation just opened rests on its end", () => {
  // No space is kept under an old reply: the page cannot scroll past the
  // end, so a short last reply shows with its end at the bottom.
  const scrollHeight = 2150 + END_MARGIN;
  assert.equal(restingTop(2000, 2150, PAGE, scrollHeight - PAGE), scrollHeight - PAGE);
  // A long last reply: its end just above the bottom.
  assert.equal(restingTop(2000, 4000, PAGE, 4016 - PAGE), 4016 - PAGE);
});

test("a conversation shorter than the page does not scroll", () => {
  assert.equal(restingTop(40, 300, PAGE, 0), 0);
});

test("steps folded away bring the view back with them", () => {
  // Detailed: the reply ends at 4,000. Simple: at 2,400, inside the page.
  assert.equal(restingTop(2000, 4000, PAGE, 5000), 3416);
  assert.equal(restingTop(2000, 2400, PAGE, 5000), 2000);
});

test("going up to read is not following, and coming back is", () => {
  const resting = 3416;
  assert.equal(atRest(resting, resting), true);
  assert.equal(atRest(resting - FOLLOW_SLACK, resting), true);
  assert.equal(atRest(resting - FOLLOW_SLACK - 1, resting), false);
  assert.equal(atRest(1000, resting), false);
  // Further down than the resting place (into the space kept under a new
  // reply) is still following.
  assert.equal(atRest(resting + 300, resting), true);
});
