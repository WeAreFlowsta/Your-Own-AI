import assert from "node:assert/strict";
import test from "node:test";
import { bothLine, bothWords, broughtLine, copyTrouble, goingTooLine, isFirstMessage, staysLine, togetherAsk, undoneLine, waitingLine } from "../src/utils/projectCopy.ts";

const asked = { role: "user", content: "Add a search box" };
const answer = (content, agentLog) => ({ role: "assistant", content, agentLog });

test("the first message is the one before the AI did anything", () => {
  assert.equal(isFirstMessage([]), true);
  assert.equal(isFirstMessage([asked, answer("")]), true);
  // A notice on the turn ("a tool did not start") is not work.
  assert.equal(isFirstMessage([asked, answer("", [{ type: "notice" }])]), true);
  assert.equal(isFirstMessage([asked, answer("Done.")]), false);
  // A turn that was stopped midway has worked in the folder.
  assert.equal(isFirstMessage([asked, answer("", [{ type: "action" }]), asked, answer("")]), false);
});

test("what goes with a deleted conversation is said in one sentence, or not at all", () => {
  const of = (project, changes) => ({ id: "a", conversation: "c", project, changes });
  assert.equal(goingTooLine([]), "");
  assert.equal(goingTooLine([of("recipes", 1)]), "1 changed file for recipes was not brought in yet and will be deleted too. ");
  assert.equal(goingTooLine([of("recipes", 2), of("garden", 1)]), "3 changed files for 2 projects were not brought in yet and will be deleted too. ");
});

test("the card's sentences read right for one and for several", () => {
  assert.equal(waitingLine(1), "1 file changed here. Your own file is as it was.");
  assert.equal(waitingLine(3), "3 files changed here. Your own files are as they were.");
  assert.equal(bothLine(1, 2), "2 files can come in as they are. This one was changed here and in your project:");
  assert.equal(bothLine(2, 1), "One file can come in as it is. These were changed here and in your project:");
  assert.equal(bothLine(1, 0), "This one was changed here and in your project:");
  assert.equal(broughtLine(1), "1 file brought into your project.");
  assert.equal(undoneLine(2, []), "2 files in your project are as before.");
  assert.equal(undoneLine(1, ["a.txt"]), "1 file in your project is as before. Left alone, because you changed it since: a.txt.");
  assert.match(togetherAsk(["a.txt", "b.txt"]), /these files in my project .*a\.txt, b\.txt\. Both versions are in each file/);
});

test("a file deleted on one side is said to be, and so is what choosing means", () => {
  assert.deepEqual(bothWords({ kind: "changed", gone: true }), { says: "You deleted it, and it was changed here", mine: "Keep it deleted", here: "Use this one" });
  assert.deepEqual(bothWords({ kind: "deleted", gone: false }), { says: "You changed it, and it was deleted here", mine: "Keep mine", here: "Delete it" });
  assert.equal(bothWords({ kind: "changed", gone: false }).says, "Changed in both");
});

test("what git says comes after plain words, and ours stays as it is", () => {
  assert.equal(copyTrouble("git worktree: fatal: could not lock\nmore"), "That did not work. Git said: could not lock");
  assert.equal(copyTrouble("a.txt could not be written (x), so nothing was brought in."), "a.txt could not be written (x), so nothing was brought in.");
});

test("work that could not be counted is still said to go", () => {
  const w = (changes, project = "site") => ({ changes, project });
  assert.equal(goingTooLine([w(null), w(2)]), "Work for site that was not brought in yet will be deleted too. ");
  assert.equal(goingTooLine([]), "");
});

test("what stays in the copy is named, and why", () => {
  assert.equal(staysLine([]), "");
  assert.equal(staysLine([".env"]), "Only in the copy, because git ignores it: .env. It is not brought in.");
  assert.equal(staysLine(["a", "b/", "c", "d", "e", "f"]), "Only in the copy, because git ignores them: a, b/, c, d, e and 1 more. They are not brought in.");
});
