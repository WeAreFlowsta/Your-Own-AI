// An answer a model indented by four spaces is prose, not a code block.
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderMarkdown, unindentProse } from "../src/utils/renderMarkdown.ts";

test("a wholly indented answer is set back to the margin", () => {
  const html = renderMarkdown("    **Day 1**\n    * Morning train to Porto\n\n    **Day 2**\n    * A quiet walk");
  assert.ok(!html.includes("<pre>"), html);
  assert.ok(html.includes("Day 1</strong>"), html);
  assert.ok(html.includes("<li"), html);
});

test("an indented part with bold text after an opening line is prose too", () => {
  const html = renderMarkdown("Here is the plan:\n\n    **Day 1:** the morning train\n    **Day 2:** the quiet hotel\n\nEnjoy.");
  assert.ok(!html.includes("<pre>"), html);
  assert.ok(html.includes("Day 2:</strong>"), html);
});

test("code stays code", () => {
  const fenced = "Run this:\n\n```python\n    x = a ** b ** c\n    **kwargs\n```\n";
  assert.equal(unindentProse(fenced), fenced);
  assert.ok(renderMarkdown(fenced).includes("<pre>"));
  const indented = "Run this:\n\n    # install\n    npm ci\n    npm run build\n\nThen open it.";
  assert.equal(unindentProse(indented), indented);
  assert.ok(renderMarkdown(indented).includes("<pre>"));
});

test("a list's own indented lines are left alone", () => {
  const list = "- First\n\n    more on the **first**\n\n- Second";
  assert.equal(unindentProse(list), list);
  const plain = "One line.\n\nAnother **bold** line.";
  assert.equal(unindentProse(plain), plain);
});
