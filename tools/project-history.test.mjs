import assert from "node:assert/strict";
import test from "node:test";
import { allowedBy, checkAfter, doneWhile, findFiles, gapLine, howLine, instructionsGivenLine, largeFile, stateLine, whenDone, workedBy } from "../src/utils/projectHistory.ts";
import { commandsIn } from "../src/utils/projectChanges.ts";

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

test("a file of the same name in another folder keeps its own answer", () => {
  const files = (...paths) => ({ top: "/p", files: paths.map((path) => ({ path, how: "edited" })) });
  const steps = [edit("/p/docs/README.md", "d"), allow({ toolCallId: "d", via: "button" })];
  assert.equal(allowedBy({ steps, record: files("README.md", "docs/README.md") }, "README.md"), "");
  assert.equal(allowedBy({ steps, record: files("docs/README.md") }, "docs/README.md"), "You, for this change");
  // A record without its top folder: the file that fits best.
  const old = { files: [{ path: "README.md", how: "edited" }, { path: "docs/README.md", how: "edited" }] };
  assert.equal(allowedBy({ steps, record: old }, "README.md"), "");
  // Somebody else's.
  assert.equal(allowedBy({ steps, record: files("docs/README.md") }, "docs/README.md", false), "The person it was done for, for this change");
});

test("a command that names the file carries its own approval", () => {
  const record = { top: "/p", files: [{ path: "src/copied.txt", how: "command" }, { path: "made.txt", how: "during" }] };
  const steps = [step({ toolCallId: "c", kind: "execute", detail: "cp a.txt src/copied.txt" }), allow({ toolCallId: "c", via: "button", command: "cp a.txt src/copied.txt" })];
  assert.equal(allowedBy({ steps, record }, "src/copied.txt"), "You, for this change");
  assert.equal(allowedBy({ steps, record }, "made.txt"), "");
});

test("only commands that can change a file are asked for the files they name", () => {
  const run = (detail, more = {}) => step({ kind: "execute", detail, ...more });
  assert.deepEqual(commandsIn([run("cat fruit.txt"), run("git diff fruit.txt && ls"), run("grep -r x . 2>/dev/null")]), []);
  assert.deepEqual(commandsIn([run("cd src && CI=1 rm old.txt; cat a > b.txt")]), ["rm old.txt", "cat a > b.txt"]);
  assert.deepEqual(commandsIn([run("sed -n 1p a.txt"), run("sed -i s/a/b/ a.txt"), run("find . -name x -delete")]), ["sed -i s/a/b/ a.txt", "find . -name x -delete"]);
  assert.deepEqual(commandsIn([run("rm a.txt", { status: "failed" })]), [], "one that never ran changed nothing");
});

test("the check is a real one, the last, after the last change, with a result that is its own", () => {
  const run = (detail, more = {}) => step({ kind: "execute", detail, ...more });
  const after = (steps, record = null) => checkAfter({ steps, record });
  assert.deepEqual(after([run("npm test", { exitCode: 1 }), edit("a"), run("ls"), run("npm test")]), { command: "npm test", passed: true });
  assert.deepEqual(after([edit("a"), run("cargo test", { exitCode: 101 })]), { command: "cargo test", passed: false });
  assert.deepEqual(after([edit("a"), run("npm test", { status: "failed" })])?.passed, false);
  assert.equal(after([run("npm test"), edit("a")]), null, "one from before the edit says nothing");
  for (const not of ["git log --oneline", "ls test", "mkdir build", "grep -r test src", "cat check.txt", "npm install", "npm run testing-data"]) assert.equal(after([edit("a"), run(not)]), null, not);
  for (const is of ["npm run check:all", "pnpm lint", "npx tsc --noEmit", "python3 -m pytest -q", "./gradlew test", "cd app && cargo clippy", "go vet ./...", "make test", "CI=1 npm test"]) assert.equal(after([edit("a"), run(is)])?.passed, true, is);
  // Something else's exit, or none.
  for (const open of ["npm test 2>&1 | tail -5", "npm test; echo done", "npm test || true"]) assert.equal(after([edit("a"), run(open)])?.passed, null, open);
  assert.equal(after([edit("a"), run("npm run lint && npm test", { exitCode: 1 })])?.passed, null, "which of the two failed is not known");
  assert.equal(after([edit("a"), run("npm test", { endUnknown: true })])?.passed, null, "stopped while it ran");
  assert.equal(after([edit("a"), run("npm test", { status: "failed", toolCallId: "n" }), allow({ toolCallId: "n", decision: "reject" })]), null, "not allowed, so never run");
  // Files changed by a command: a check before the last command is not after it.
  const byCommand = { files: [{ path: "x", how: "during" }] };
  assert.equal(after([run("npm test"), run("npm run format")], byCommand), null);
  assert.equal(after([run("npm run format"), run("npm test")], byCommand)?.passed, true);
  // The project's own.
  assert.deepEqual(after([edit("a")], { files: [], check: { command: "npm test", status: "failed" } }), { command: "npm test", passed: false });
  assert.equal(after([edit("a")], { files: [], check: { command: "npm test", status: "slow" } }).passed, null);
});

test("nothing is put down to the AI that only happened while it worked", () => {
  const c = (how, more = {}) => ({ how, aiName: "Sage", now: "x", fromBefore: false, copy: false, ...more });
  assert.equal(doneWhile(c("edited")), "Sage");
  assert.equal(doneWhile(c("during")), "While Sage worked");
  assert.equal(howLine(c("during")), "Changed while Sage worked, by a command or by someone else");
  assert.equal(howLine(c("during", { now: null })), "Deleted while Sage worked, by a command or by someone else");
  assert.equal(howLine(c("command", { now: null })), "Deleted. A command Sage ran names this file");
  assert.equal(howLine(c("edited", { now: null })), "The file was deleted");
  assert.equal(howLine(c("edited", { now: null, fromBefore: true })), "The file was written", "what an old step left is not known");
  assert.equal(gapLine({ start: true, complete: true }), "");
  assert.match(gapLine({ start: false, complete: true }), /before this work is not known/);
  assert.match(gapLine({ start: true, complete: false }), /^Not every file/);
  assert.equal(largeFile("size:61000000:abcdef"), "61 MB, compared by its size and samples of it");
  assert.equal(largeFile("3fc4"), "");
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
  assert.equal(stateLine(all[1]), "This file was changed after Robin last worked on it.", "who changed it is not known");
  assert.equal(stateLine(all[0]), "");
  assert.equal(workedBy({ model: "Qwen3-4B.gguf", record: null }, () => "Qwen3 4B"), "Qwen3 4B, offline");
  assert.equal(workedBy({ model: "online:some-model", record: null }, () => ""), "some-model, online");
  assert.equal(workedBy({ model: "external:mine", record: null }, () => ""), "mine, on your own server");
  assert.equal(workedBy({ model: "auto:offline", record: null }, () => ""), "Not known");
  assert.equal(workedBy({ model: "a.gguf", record: { models: ["a.gguf", "online:b"] } }, () => "A"), "A, offline. b, online");
  assert.equal(instructionsGivenLine(null), "");
  assert.equal(instructionsGivenLine({ instructions: [] }), "None");
  assert.equal(instructionsGivenLine({ instructions: [{ name: "AGENTS.md", print: "", count: 9 }] }), "AGENTS.md, 9 instructions");
});
