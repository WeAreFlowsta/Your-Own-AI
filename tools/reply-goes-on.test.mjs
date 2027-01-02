// A reply that reached its length limit and goes on (src/utils/replyGoesOn.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";
registerHooks({ resolve: (name, context, next) => next(name === "./replyBoundary" ? "./replyBoundary.ts" : name, context) });
const { goesInCircles, goOnWords, joined, wholePart } = await import("../src/utils/replyGoesOn.ts");

test("code is kept up to its last whole line", () => {
  assert.equal(wholePart("Here:\n```python\ndef a():\n    return 1\n\ndef b():\n    retu"), "Here:\n```python\ndef a():\n    return 1\n\ndef b():");
});

test("prose is kept up to its last whole sentence", () => {
  assert.equal(wholePart("One is done. Two is done. Three is ab"), "One is done. Two is done.");
  assert.equal(wholePart("It costs 3.14 and\nmore. Then th"), "It costs 3.14 and\nmore.");
  assert.equal(wholePart("- first\n- second\n- thi"), "- first\n- second");
  assert.equal(wholePart("all one line with no end"), "all one line with no end");
});

test("the next lines of code follow on, also when the block is opened again", () => {
  const kept = "```python\ndef a():\n    x = 1";
  assert.equal(joined(kept, "    return x\n```\nDone."), "```python\ndef a():\n    x = 1\n    return x\n```\nDone.");
  assert.equal(joined(kept, "```python\n    return x\n```"), "```python\ndef a():\n    x = 1\n    return x\n```");
});

test("lines said again are not there twice", () => {
  const kept = "```python\ndef a():\n    x = 1";
  assert.equal(joined(kept, "```python\ndef a():\n    x = 1\n    return x\n```"), "```python\ndef a():\n    x = 1\n    return x\n```");
  assert.equal(joined("- first point here\n- second point here", "- second point here\n- third point here"), "- first point here\n- second point here\n- third point here");
});

test("a closing bracket that comes twice in the code stays twice", () => {
  assert.equal(joined("```js\nif (a) {\n  if (b) {\n  }", "}\n```"), "```js\nif (a) {\n  if (b) {\n  }\n}\n```");
});

test("prose goes on in its paragraph, a list in its list, a heading on its own", () => {
  assert.equal(joined("One is done.", "Two is next."), "One is done. Two is next.");
  assert.equal(joined("- first\n- second", "- third"), "- first\n- second\n- third");
  assert.equal(joined("One is done.", "## Next\nText"), "One is done.\n\n## Next\nText");
  assert.equal(joined("One is done.", "  \n"), "One is done.");
});

test("what is asked fits where the reply stopped", () => {
  assert.match(goOnWords("```js\nlet a"), /code block/);
  assert.doesNotMatch(goOnWords("```js\nlet a\n```\nAnd so"), /code block/);
});

test("a reply that goes in circles is not asked for more", () => {
  const row = "The same long sentence comes again and again, word for word, until the limit is reached and nothing new is said in any of it. ";
  assert.equal(goesInCircles(row.repeat(20)), true);
  assert.equal(goesInCircles(Array.from({ length: 60 }, (_, i) => `Line ${i} says something of its own about item number ${i * 7}.`).join("\n")), false);
});
