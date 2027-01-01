import assert from "node:assert/strict";
import test from "node:test";
import { allowedBy, checkAfter, findFiles, instructionsGivenLine, stateLine, whenDone, workedBy } from "../src/utils/projectHistory.ts";

const step = (action) => ({ id: "s", type: "action", action: { toolCallId: "t", label: "", status: "completed", ...action } });
const allow = (permission) => ({ id: "p", type: "permission", permission: { requestId: 1, title: "", options: [], state: "answered", decision: "allow", ...permission } });
const edit = (path, toolCallId = "t") => step({ toolCallId, kind: "edit", diff: { path, added: 1, removed: 0 } });

test("who allowed a change is read from the question about that file alone", () => {
  const by = (...steps) => allowedBy({ steps, record: null }, "src/theme.css");
  assert.equal(by(edit("/p/src/theme.css"), allow({ toolCallId: "t", via: "button", scope: "once" })), "You, for this change");
  assert.equal(by(edit("/p/src/theme.css"), allow({ toolCallId: "t", via: "button", scope: "always" })), "You, for this and from then on");
  assert.equal(by(edit("C:\\p\\src\\theme.css"), allow({ toolCallId: "t", via: "auto", autoReason: "always" })), "You, by letting this project work without asking");
  // Another file's answer says nothing about this one.
  assert.equal(by(edit("/p/src/theme.css"), edit("/p/other.css", "o"), allow({ toolCallId: "o", via: "button" })), "No question was needed, as this project is set");
  // Changed by a command: the steps do not name it.
  assert.equal(by(step({ kind: "execute", detail: "npm run format" })), "");
  // A declined question did not allow it.
  assert.equal(by(edit("/p/src/theme.css"), allow({ toolCallId: "t", decision: "reject" })), "No question was needed, as this project is set");
});

test("the check is the last one that ran after the last edit", () => {
  const run = (detail, more = {}) => step({ kind: "execute", detail, ...more });
  assert.deepEqual(checkAfter([run("npm test", { exitCode: 1 }), edit("a"), run("ls"), run("npm test")]), { command: "npm test", passed: true });
  assert.deepEqual(checkAfter([edit("a"), run("cargo test", { exitCode: 101 })]), { command: "cargo test", passed: false });
  assert.deepEqual(checkAfter([edit("a"), run("npm test", { status: "failed" })])?.passed, false);
  assert.equal(checkAfter([run("npm test"), edit("a")]), null, "one from before the edit says nothing");
  assert.equal(checkAfter([edit("a"), run("git log --oneline")]), null);
});

test("days are said as a person says them", () => {
  const now = new Date(2027, 0, 1, 15, 0);
  const at = (...d) => new Date(...d).getTime() * 1000;
  assert.equal(whenDone(at(2027, 0, 1, 10, 42), true, now), "Today, 10:42");
  assert.equal(whenDone(at(2026, 11, 31, 23, 59), true, now), "Yesterday");
  assert.equal(whenDone(at(2026, 11, 29, 16, 20), false, now), "Dec 29, 2026 at 16:20");
  assert.equal(whenDone(at(2027, 0, 1, 0, 5), false, now), "today at 00:05");
});

test("the words about a file, its model and its instructions", () => {
  const file = (path, aiName, state = "same") => ({ path, state, changes: [{ aiName }] });
  const all = [file("src/theme.css", "Sage"), file("README.md", "Robin", "since")];
  assert.deepEqual(findFiles(all, "css SRC").map((f) => f.path), ["src/theme.css"]);
  assert.deepEqual(findFiles(all, "robin").map((f) => f.path), ["README.md"]);
  assert.equal(findFiles(all, " ").length, 2);
  assert.match(stateLine(all[1]), /after Robin last worked on it/);
  assert.equal(stateLine(all[0]), "");
  assert.equal(workedBy("Qwen3-4B.gguf", () => "Qwen3 4B"), "Qwen3 4B, offline");
  assert.equal(workedBy("online:some-model", () => ""), "some-model, online");
  assert.equal(workedBy("external:mine", () => ""), "mine, on your own server");
  assert.equal(instructionsGivenLine(null), "");
  assert.equal(instructionsGivenLine({ instructions: [] }), "None");
  assert.equal(instructionsGivenLine({ instructions: [{ name: "AGENTS.md", print: "", count: 9 }] }), "AGENTS.md, 9 instructions");
});
