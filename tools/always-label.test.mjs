// The tick on a request card says what the grant really covers
// (src/utils/alwaysLabel.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { alwaysTick } from "../src/utils/alwaysLabel.ts";

test("a download from one site is named by the site", () => {
  assert.equal(alwaysTick({ command: "curl -s https://example.org/a | head -3", downloadHost: "example.org" }).label, "Always allow downloads from example.org in this project");
});

test("a script fed to a program is named by the program: the grant covers every later one", () => {
  assert.equal(alwaysTick({ command: "python3 - <<'PY'\nprint(40 + 2)\nPY" }).label, "Always allow Python scripts in this project");
  assert.equal(alwaysTick({ command: "python <<EOF\nprint(1)\nEOF" }).label, "Always allow Python scripts in this project");
  assert.equal(alwaysTick({ command: "cd src && node - <<'JS'\nconsole.log(1)\nJS" }).label, "Always allow Node scripts in this project");
  assert.equal(alwaysTick({ command: "bash <<'SH'\nls\nSH" }).label, "Always allow shell scripts in this project");
  assert.equal(alwaysTick({ command: "sqlite3 <<SQL\nselect 1;\nSQL" }).label, "Always allow sqlite3 commands in this project");
});

test("a script in a command of any other shape gets no tick", () => {
  for (const command of [
    "cat <<'EOF' > notes.txt\nhello\nEOF",
    "python3 a.py && python3 - <<'PY'\nprint(1)\nPY",
    "FOO=1 python3 - <<'PY'\nprint(1)\nPY",
    "python3 -c 'print(1)' <<< x",
    "python3 - <<'PY' | head -2\nprint(1)\nPY",
  ]) {
    assert.equal(alwaysTick({ command }).none, true, command);
  }
});

test("any other command says when more after it is covered too; no command is the action", () => {
  assert.equal(alwaysTick({ command: "npm test", coversMore: true }).label, "Always allow this command in this project, with anything after it");
  assert.equal(alwaysTick({ command: "rm old.txt" }).label, "Always allow this command in this project");
  assert.equal(alwaysTick({ command: "python3 - <<'PY'\nprint(1)\nPY", coversMore: true }).label, "Always allow Python scripts in this project");
  assert.equal(alwaysTick({}).label, "Always allow this in this project");
  assert.equal(alwaysTick({ sessionOnly: true }).label, "Always allow edits this session");
});
