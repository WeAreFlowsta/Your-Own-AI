// The two lists under a project's permission level, and "Next time" on a
// request card (src/utils/projectAsks.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { anythingListed, keptShown, nextTimeOptions, ownCommands, wantsTo, withCommand, withFamily, withoutCommand } from "../src/utils/projectAsks.ts";

test("a switch turned off leaves nothing behind, and a newer version's choices stay", () => {
  const on = withFamily({ later: true }, "publish", true);
  assert.deepEqual(on, { later: true, publish: true });
  assert.deepEqual(withFamily(on, "publish", false), { later: true });
  assert.equal(anythingListed({}), false);
  assert.equal(anythingListed(undefined), false);
  assert.equal(anythingListed(withFamily({}, "delete", true)), true);
});

test("a command added by hand is kept once, tidied; one a switch covers turns the switch on", () => {
  const a = withCommand(undefined, "  npm   run deploy ");
  assert.deepEqual(a, { commands: ["npm run deploy"] });
  assert.deepEqual(withCommand(a, "npm run deploy"), a);
  assert.deepEqual(withCommand(a, "git push"), { commands: ["npm run deploy"], publish: true });
  assert.deepEqual(withCommand(a, "   "), a);
  assert.deepEqual(ownCommands(withCommand(a, "make release")), ["make release", "npm run deploy"]);
  assert.deepEqual(withoutCommand(a, "npm run deploy"), {});
});

test("the card says what the command does when a switch is about it", () => {
  assert.equal(wantsTo("git push origin main"), "Your AI wants to publish code");
  assert.equal(wantsTo("cd web && npm install left-pad"), "Your AI wants to install software");
  assert.equal(wantsTo("rm -rf build"), "Your AI wants to delete files");
  assert.equal(wantsTo("sudo -u me git push", "git push"), "Your AI wants to publish code");
  assert.equal(wantsTo("npm test"), undefined);
  assert.equal(wantsTo("rmx"), undefined);
  assert.equal(wantsTo(undefined), undefined);
});

test("the next time: two choices, and none that is not on offer", () => {
  const labels = (p) => nextTimeOptions(p).options.map((o) => `${o.id}: ${o.label}`);
  const always = "Always allow this command in this project";
  assert.deepEqual(labels({ always, listed: false }), ["follow: Ask me again", `always: ${always}`]);
  assert.equal(nextTimeOptions({ always, listed: false }).now, "follow");
  // A script in a shape that cannot be read: nothing to allow for good, so nothing to choose.
  assert.deepEqual(labels({ always: undefined, listed: false }), ["follow: Ask me again"]);
  // On the list: it stays on it unless the person says otherwise, and there is no allowing it for good.
  assert.deepEqual(labels({ always, listed: true, everything: true }), ["ask: Always ask me", "follow: Stop asking about this"]);
  // Off the list, this project still asks.
  assert.deepEqual(labels({ always, listed: true }), ["ask: Always ask me", "follow: Ask me again"]);
  assert.equal(nextTimeOptions({ always, listed: true }).now, "ask");
});

test("what was allowed for good is named in plain words, a command by itself", () => {
  assert.deepEqual(keptShown({ kind: "command", value: "npm test" }), { what: "", tech: "npm test" });
  assert.deepEqual(keptShown({ kind: "command", value: "python3" }), { what: "All Python scripts", tech: "python3" });
  assert.deepEqual(keptShown({ kind: "command", value: "python3 -" }), { what: "All Python scripts", tech: "python3 -" });
  assert.deepEqual(keptShown({ kind: "command", value: "python3 a.py" }), { what: "", tech: "python3 a.py" });
  assert.equal(keptShown({ kind: "download", value: "example.org" }).what, "Downloads from example.org");
  assert.equal(keptShown({ kind: "tool", value: "my_notes__add_note" }).what, "my notes: add note");
  assert.equal(keptShown({ kind: "addon", value: "my_notes" }).what, "Everything my notes can do");
});
