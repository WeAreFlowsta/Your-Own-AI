// The change an edit ask describes in its own arguments
// (src/utils/lineDiff.ts), run on the file itself (its type marks are
// taken off first).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { stripTypeScriptTypes } from "node:module";

const source = readFileSync(new URL("../src/utils/lineDiff.ts", import.meta.url), "utf8");
const file = join(mkdtempSync(join(tmpdir(), "line-diff-")), "lineDiff.mjs");
writeFileSync(file, stripTypeScriptTypes(source));
const { askedChange, computeLineDiff } = await import(file);

const OLD = "export function total(items, region, discount = 0) {\n  const sub = subtotal(items);\n  const tax = taxFor(sub, region);\n  const discounted = sub - sub * discount;\n  return Math.round((discounted + tax) * 100) / 100;\n}";
const NEW = "export function total(items, region, discount = 0) {\n  const sub = subtotal(items);\n  const discounted = sub - sub * discount;\n  const tax = taxFor(discounted, region);\n  return Math.round((discounted + tax) * 100) / 100;\n}";

test("a replacement is read from the ask's arguments, with its file", () => {
  const asked = askedChange({ variant: "SearchReplace", file_path: "src/invoice.js", old_string: OLD, new_string: NEW, replace_all: false });
  assert.deepEqual(asked, { path: "src/invoice.js", oldText: OLD, newText: NEW });
  const diff = computeLineDiff(asked.oldText, asked.newText);
  assert.equal(diff.added, 1);
  assert.equal(diff.removed, 1);
  assert.ok(diff.lines.some((l) => l.sign === "-" && l.text.includes("taxFor(sub, region)")));
  assert.ok(diff.lines.some((l) => l.sign === "+" && l.text.includes("taxFor(discounted, region)")));
});

test("anything that is not a replacement is left alone", () => {
  assert.equal(askedChange({ command: "npm test" }), undefined);
  assert.equal(askedChange({ file_path: "a.txt", content: "a whole new file" }), undefined);
  assert.equal(askedChange({ file_path: "a.txt", old_string: "x" }), undefined);
  assert.equal(askedChange(null), undefined);
  assert.equal(askedChange("text"), undefined);
});

test("a replacement with no file named still shows its change", () => {
  assert.deepEqual(askedChange({ old_string: "a", new_string: "b" }), { path: "", oldText: "a", newText: "b" });
});

test("a new file takes nothing out, and its last line end is no line", () => {
  for (const was of [null, ""]) {
    const diff = computeLineDiff(was, "hi\n");
    assert.deepEqual(diff, { lines: [{ sign: "+", text: "hi" }], added: 1, removed: 0 });
  }
  const emptied = computeLineDiff("a\nb", "");
  assert.equal(emptied.added, 0);
  assert.equal(emptied.removed, 2);
});
