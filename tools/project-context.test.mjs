// The ring under a project's composer: the rules in
// src/utils/projectContext.ts, run on the file itself (its type marks are
// taken off first).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { stripTypeScriptTypes } from "node:module";

const source = readFileSync(new URL("../src/utils/projectContext.ts", import.meta.url), "utf8");
const file = join(mkdtempSync(join(tmpdir(), "project-context-")), "projectContext.mjs");
writeFileSync(file, stripTypeScriptTypes(source));
const { contextLevel, contextLine, compactLine, isProgramCommand, CLOSE_FROM, FULL_FROM, PERMISSION_HINTS, PERMISSION_NAMES } = await import(file);

const at = (percent, more = {}) => ({ used: Math.round(327.68 * percent), total: 32768, percent, compacts_at: 85, compactions: 0, ...more });

test("the ring warns as the context gets close, and again when it is nearly full", () => {
  assert.equal(contextLevel(0), "room");
  assert.equal(contextLevel(CLOSE_FROM - 1), "room");
  assert.equal(contextLevel(CLOSE_FROM), "close");
  assert.equal(contextLevel(FULL_FROM - 1), "close");
  assert.equal(contextLevel(FULL_FROM), "full");
  assert.equal(contextLevel(100), "full");
});

test("it warns before the session would compact by itself", () => {
  assert.ok(CLOSE_FROM < 85 && 85 < FULL_FROM);
});

test("the line says how full, in tokens a person can read", () => {
  assert.equal(contextLine(at(61, { used: 20100 })), "Context 61% full: 20,100 of 32,768 tokens");
  assert.equal(contextLine(null), "Context: not known yet");
});

test("what happens next follows the choice and the session's own figure", () => {
  assert.match(compactLine(at(40), true), /^Compacts by itself at 85%/);
  assert.match(compactLine(at(40, { compacts_at: 65 }), true), /at 65%/);
  // Nothing known yet, or a session opened with it off and since turned on.
  assert.match(compactLine(null, true), /at 85%/);
  assert.match(compactLine(at(40, { compacts_at: 100 }), true), /at 85%/);
  assert.match(compactLine(at(40), false), /^It is not compacted by itself/);
});

test("only the compact command goes to the program alone", () => {
  assert.equal(isProgramCommand("/compact"), true);
  assert.equal(isProgramCommand("  /compact\n"), true);
  assert.equal(isProgramCommand("/compact the notes about the ferry"), false);
  assert.equal(isProgramCommand("please /compact"), false);
  assert.equal(isProgramCommand(""), false);
});

test("every permission choice has a name and a line", () => {
  for (const mode of ["ask", "auto", "all"]) {
    assert.ok(PERMISSION_NAMES[mode]);
    assert.ok(PERMISSION_HINTS[mode].endsWith("."));
  }
});
