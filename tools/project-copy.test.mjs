import assert from "node:assert/strict";
import test from "node:test";
import { bothLine, broughtLine, goingTooLine, isFirstMessage, togetherAsk, undoneLine, waitingLine } from "../src/utils/projectCopy.ts";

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
