// Where Back goes: the rules in src/utils/backStack.ts, run on the file
// itself (its type marks are taken off first).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { stripTypeScriptTypes } from "node:module";

const source = readFileSync(new URL("../src/utils/backStack.ts", import.meta.url), "utf8");
const file = join(mkdtempSync(join(tmpdir(), "back-stack-")), "backStack.mjs");
writeFileSync(file, stripTypeScriptTypes(source));
const { visited, backFrom, pathOf, HOME } = await import(file);

const walk = (...hrefs) => hrefs.reduce((pages, href) => visited(pages, href), []);

test("Back goes to the page before, whichever it was", () => {
  assert.equal(backFrom(walk("/chat/", "/your-ais/", "/your-memory/")), "/your-ais/");
  assert.equal(backFrom(walk("/chat/", "/settings/", "/your-memory/")), "/settings/");
  assert.equal(backFrom(walk("/chat/", "/conversations/", "/memory/?ai=a")), "/conversations/");
});

test("moving inside a page adds no page, and Back returns to where a page was left", () => {
  const pages = walk("/chat/", "/your-memory/", "/your-memory/?tab=rules", "/settings/", "/settings/#settings-engines");
  assert.deepEqual(pages, ["/chat/", "/your-memory/?tab=rules", "/settings/#settings-engines"]);
  assert.equal(backFrom(pages), "/your-memory/?tab=rules");
});

test("going back leaves the page, so Back twice goes two pages back", () => {
  let pages = walk("/chat/", "/add-ons/", "/add-ons/imports/");
  pages = visited(pages, backFrom(pages), true);
  assert.deepEqual(pages, ["/chat/", "/add-ons/"]);
  pages = visited(pages, backFrom(pages), true);
  assert.deepEqual(pages, ["/chat/"]);
});

test("a page reached again by a link or the menu is a new visit: Back is the page just left", () => {
  // Settings, then the chat, then Settings again from the menu.
  const pages = walk("/your-ais/", "/settings/", "/chat/", "/settings/");
  assert.equal(backFrom(pages), "/chat/");
  // And from there Back keeps going, one page at a time, never in a circle.
  let left = pages;
  const seen = [];
  for (let i = 0; i < 4; i++) {
    const to = backFrom(left);
    seen.push(to);
    left = visited(left, to, true);
  }
  assert.deepEqual(seen, ["/chat/", "/settings/", "/your-ais/", "/chat/"]);
});

test("with nothing before, Back goes to the chat; the start and the welcome are not places to go back to", () => {
  assert.equal(backFrom([]), HOME);
  assert.equal(backFrom(walk("/settings/")), HOME);
  assert.deepEqual(walk("/", "/welcome/", "/chat/", "/setup"), ["/chat/", "/setup"]);
});

test("a path is the same with or without its closing slash", () => {
  assert.equal(pathOf("/add-ons"), pathOf("/add-ons/"));
  assert.equal(pathOf("/"), "/");
  assert.deepEqual(walk("/chat", "/add-ons", "/add-ons/"), ["/chat", "/add-ons/"]);
});
