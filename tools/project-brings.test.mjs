import assert from "node:assert/strict";
import test from "node:test";
import { askedAbout, bringsWords } from "../src/utils/projectBrings.ts";

test("what a project brings along is said in plain words", () => {
  assert.equal(bringsWords(["mcp"]), "its own tools");
  assert.equal(bringsWords(["hooks", "mcp", "plugins"]), "its own tools and programs that start by themselves");
  assert.equal(bringsWords(["mcp", "envrc", "permission"]), "its own tools, programs that start by themselves and its own rules about what needs no question");
  assert.equal(bringsWords(["something-new"]), "its own extras");
  assert.equal(bringsWords(["skills", "something-new"]), "its own helpers and ways of working and other extras");
});

test("only what was not answered is asked about", () => {
  assert.deepEqual(askedAbout({ kinds: ["mcp"], used: false, ask: true, check: "npm run check" }), ["mcp", "check"]);
  assert.deepEqual(askedAbout({ kinds: ["mcp"], used: true, ask: false, check: "npm run check" }), ["check"]);
  assert.deepEqual(askedAbout({ kinds: ["mcp"], used: true, ask: false, check: null }), []);
  assert.equal(bringsWords(["mcp", "check"]), "its own tools and a check your AI runs after its work");
});
