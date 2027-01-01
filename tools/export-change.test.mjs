import assert from "node:assert/strict";
import test from "node:test";
import { changeToMarkdown } from "../src/utils/exportChange.ts";

const change = { conversation: "c1", reply: "r1", seq: 2, at: Date.UTC(2027, 0, 1, 10, 42) * 1000, aiName: "Sage", agentKey: "k", mine: true };
const record = {
  v: 1, person: "uhPerson", ai: "uhSage", ai_name: "Sage", start: true, complete: true,
  files: [{ path: "src/a.css", was: null, now: "aa11", how: "edited", lines: [6, 0] }, { path: "old.jpg", was: "bb22", now: null, how: "during" }],
  instructions: [{ name: "AGENTS.md", print: "cc33", count: 9 }],
};
const steps = [
  { id: "1", type: "action", action: { toolCallId: "t", label: "", kind: "edit", status: "completed", diff: { path: "/home/someone/private/site/src/a.css", added: 6, removed: 0 } } },
  { id: "2", type: "permission", permission: { requestId: 1, toolCallId: "t", title: "", options: [], state: "answered", decision: "allow", via: "button", scope: "once" } },
  { id: "3", type: "action", action: { toolCallId: "u", label: "", kind: "execute", status: "completed", detail: "cd /home/someone/site && npm test" } },
];
const turn = { asked: "A secret plan", model: "M.gguf", modelHash: "dd44", record, steps, review: null };
const text = (options, signed) => changeToMarkdown(change, turn, "site", () => "Model M", options, signed);

test("the record names who, what and with which fingerprints", () => {
  const out = text();
  for (const part of ["2027-01-01T10:42:00.000Z", "Sage, AI key `uhSage`", "identity `uhPerson`", "Model M, offline, model file SHA-256 `dd44`", "### src/a.css", "+6 -0 lines", "the file was not there", "`aa11`", "`bb22`", "the file was deleted", "The person, for this change", "AGENTS.md: 9 instructions, SHA-256 `cc33`", "`cd ~/site && npm test` passed"]) {
    assert.ok(out.includes(part), part);
  }
});

test("nothing private is in it unless the person says so", () => {
  assert.ok(!text().includes("secret plan") && text().includes("What was asked is left out"));
  assert.ok(text({ includeAsked: true }).includes("**Asked:** A secret plan"));
  assert.ok(!text({ includeAsked: true }).includes("/home/someone"), "never the computer's own path");
});

test("it claims what was recorded and no more", () => {
  for (const out of [text(), text({}, true)]) assert.ok(!/prove|verified|immutabl/i.test(out));
  assert.ok(text({}, true).includes("signed with the owner's Flowsta identity") && !text().includes("signed with"));
});
