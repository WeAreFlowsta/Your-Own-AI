// The theme and highlight rules in src/utils/appearance.ts, run on the
// file itself (its type marks are taken off first), and the stylesheet
// checked against the list of highlights.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { stripTypeScriptTypes } from "node:module";

const source = readFileSync(new URL("../src/utils/appearance.ts", import.meta.url), "utf8");
const file = join(mkdtempSync(join(tmpdir(), "appearance-")), "appearance.mjs");
writeFileSync(file, stripTypeScriptTypes(source));
const { themeChoiceFrom, shownTheme, highlightFrom, HIGHLIGHTS } = await import(file);
const css = readFileSync(new URL("../src/index.css", import.meta.url), "utf8");

test("nothing stored is auto, and so is anything unknown", () => {
  assert.equal(themeChoiceFrom(null), "auto");
  assert.equal(themeChoiceFrom("auto"), "auto");
  assert.equal(themeChoiceFrom("sepia"), "auto");
});

test("a stored light or dark is kept", () => {
  assert.equal(themeChoiceFrom("light"), "light");
  assert.equal(themeChoiceFrom("dark"), "dark");
});

test("auto follows the computer; a choice does not", () => {
  assert.equal(shownTheme("auto", true), "dark");
  assert.equal(shownTheme("auto", false), "light");
  assert.equal(shownTheme("light", true), "light");
  assert.equal(shownTheme("dark", false), "dark");
});

test("the highlight starts on ocean blue, and an unknown one falls back to it", () => {
  assert.equal(HIGHLIGHTS[0].id, "ocean");
  assert.equal(highlightFrom(null), "ocean");
  assert.equal(highlightFrom("mauve"), "ocean");
  assert.equal(highlightFrom("sunset"), "sunset");
});

test("every highlight has its colors for both themes in the stylesheet", () => {
  for (const h of HIGHLIGHTS) {
    if (h.id === "ocean") continue; // the colors the stylesheet starts on
    assert.ok(css.includes(`:root[data-highlight="${h.id}"] {`), `${h.id} has no dark colors`);
    assert.ok(css.includes(`:root[data-highlight="${h.id}"].theme-light {`), `${h.id} has no light colors`);
  }
  const named = [...css.matchAll(/:root\[data-highlight="([a-z-]+)"\] \{/g)].map((m) => m[1]);
  assert.deepEqual(named.sort(), HIGHLIGHTS.map((h) => h.id).filter((id) => id !== "ocean").sort());
});
