// What the page says of a review (src/utils/review.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";

registerHooks({
  resolve: (name, context, next) =>
    name.startsWith("@tauri-apps/") ? { url: "data:text/javascript,export const invoke=()=>{}", shortCircuit: true } : next(name, context),
});
const { allClear, askedOnline, fixWords, keptReview, placeWords, reviewBy, reviewLines, reviewTitle, runningLine, toFix, waitWords } = await import("../src/utils/review.ts");

const c = (text, verdict, why = "", place = null) => ({ text, verdict, why, place });
const review = (over = {}) => ({
  at: 0,
  by: { model: "Big.gguf", name: null },
  same: false,
  files: 2,
  instructions: [c("Add a test for every function.", "notFollowed", "addCoupon has no test.", { file: "src/basket.ts", line: 48 }), c("Work on old phones.", "unclear"), c("Use TypeScript.", "followed")],
  mistakes: [{ what: "The total is rounded twice.", place: { file: "src/basket.ts", line: null } }],
  unread: [],
  ...over,
});
const name = (m) => m.replace(".gguf", "");

test("the title counts what was followed, and never says proven", () => {
  assert.equal(reviewTitle(review()), "1 of 3 instructions followed, 1 could not be judged");
  assert.equal(reviewTitle(review({ instructions: [c("x", "unclear"), c("y", "unclear")] })), "2 instructions could not be judged");
  assert.equal(reviewTitle(review({ instructions: [c("x", "followed")] })), "1 of 1 instruction followed");
  assert.equal(reviewTitle(review({ instructions: [] })), "1 mistake found");
  assert.equal(reviewTitle(review({ instructions: [], mistakes: [] })), "No mistakes found");
});

test("both models are named, and the same one is said to be the same", () => {
  assert.equal(reviewBy(review(), "Small.gguf", name), "Checked by Big. The work was done by Small.");
  assert.equal(reviewBy(review({ same: true }), "Big.gguf", name), "Checked by the same model, Big, in a fresh session.");
  assert.equal(reviewBy(review({ against: "AGENTS.md", by: { model: "online:sol-4", name: "Sol 4" }, did: { model: "online:grok-5", name: "Grok 5" } }), "online:grok-5", name), "Checked against AGENTS.md by Sol 4. The work was done by Grok 5.");
  assert.equal(reviewBy(review({ small: true }), "", name), "Checked by Big. It is a small model, so it can miss things.");
  assert.equal(reviewBy(review(), "", name), "Checked by Big.", "a reply that never said who wrote it");
  assert.match(reviewBy(review({ by: { model: "online:x", name: "Sol" } }), "Small.gguf", name), /^Checked by Sol\./);
});

test("the wait says who, what and how far", () => {
  assert.equal(runningLine(null, name), "Reading what changed");
  assert.equal(runningLine({ files: 1, instructions: 9, by: { model: "Big.gguf", name: null }, done: 0, of: 1 }, name), "Big is checking 1 changed file against 9 instructions");
  assert.equal(runningLine({ files: 4, instructions: 0, by: { model: "Big.gguf", name: null }, done: 1, of: 3 }, name), "Big is checking 4 changed files, part 2 of 3");
});

test("what to fix is what was not followed and the mistakes, each with its place", () => {
  assert.equal(toFix(review()), 2);
  const w = fixWords(review());
  assert.match(w, /"Add a test for every function\." addCoupon has no test\. \(src\/basket\.ts line 48\)/);
  assert.match(w, /- The total is rounded twice\. \(src\/basket\.ts\)/);
  assert.doesNotMatch(w, /old phones|TypeScript/);
  assert.equal(placeWords(null), "");
});

test("what comes back from the records is shown when it can be read, and left out when not", () => {
  const kept = { review: review(), did: "Small.gguf" };
  assert.deepEqual(keptReview(JSON.parse(JSON.stringify(kept))), kept);
  for (const odd of [null, undefined, 1, {}, { review: null }, { review: { by: { model: "x" } } }, { review: { ...review(), mistakes: "none" } }]) assert.equal(keptReview(odd), undefined);
  assert.equal(keptReview({ review: review() }).did, "");
});

test("an export holds the whole result", () => {
  const said = reviewLines({ review: review({ unread: ["big.json"] }), did: "online:sol" }).join("\n");
  assert.match(said, /1 of 3 instructions followed, 1 could not be judged\. Checked by Big\. The work was done by sol\./);
  assert.match(said, /- Not followed: Add a test for every function\. addCoupon has no test\. \(src\/basket\.ts line 48\)/);
  assert.match(said, /- Followed: Use TypeScript\.\n- Mistake: The total is rounded twice\. \(src\/basket\.ts\)\n- Not read: big\.json/);
});

test("the wait speaks of this computer only when the reader runs on it", () => {
  const step = (model) => ({ files: 1, instructions: 1, by: { model, name: null }, done: 0, of: 1 });
  assert.match(waitWords(step("Big.gguf"), "Small.gguf"), /may have to load first/);
  assert.doesNotMatch(waitWords(step("Big.gguf"), "Big.gguf"), /load first/);
  for (const w of [waitWords(step("online:sol"), "Small.gguf"), waitWords(null, "Small.gguf")]) assert.equal(w, "Nothing is changed by this.");
});

test("one line when everything was followed and nothing found", () => {
  const fine = { instructions: [c("x", "followed")], mistakes: [] };
  assert.equal(allClear(review(fine)), true);
  assert.equal(allClear(review({ instructions: [], mistakes: [] })), true);
  for (const not of [{}, { ...fine, unread: ["a"] }, { ...fine, instructions: [c("x", "unclear")] }, { instructions: [], mistakes: [{ what: "m", place: null }] }]) assert.equal(allClear(review(not)), false);
});

test("the app's question about going online is told apart from a failure", () => {
  assert.equal(askedOnline("ask-online:GPT-6.3 Astra"), "GPT-6.3 Astra");
  assert.equal(askedOnline("No model on this computer can check these changes."), null);
  assert.equal(askedOnline("stopped"), null);
});
