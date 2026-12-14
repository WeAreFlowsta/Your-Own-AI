// How a reply's text is drawn: every heading level is a heading, a list
// hangs its numbers in the margin, words in code marks are a label, an
// address in code marks is a link, and only web addresses are opened.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";

const load = async (f) =>
  import(`data:text/javascript;base64,${Buffer.from(stripTypeScriptTypes(readFileSync(new URL(f, import.meta.url), "utf8"))).toString("base64")}`);

test("only web addresses are opened", async () => {
  const { webAddress } = await load("../src/utils/replyLinks.ts");
  assert.equal(webAddress("https://github.com/WeAreFlowsta"), true);
  assert.equal(webAddress("http://localhost:8080/x"), true);
  for (const no of ["file:///etc/passwd", "javascript:alert(1)", "flowsta://open/v1", "/chat", "", "mailto:a@b.c"]) {
    assert.equal(webAddress(no), false, no);
  }
});

let render;
try {
  ({ renderMarkdown: render } = await import("../src/utils/renderMarkdown.ts"));
} catch {
  render = null;
}

test("a reply's markdown is drawn with its structure", { skip: !render && "the renderer needs the app's packages" }, () => {
  const html = render(
    "#### Section 2: Track\n\n1. **Vault** (`https://github.com/WeAreFlowsta/flowsta-vault-app`) uses `flowsta-teams`.\n2. Two\n\n```\ncode here\n```\n",
  );
  assert.match(html, /<h4 class="[^"]*font-semibold/);
  assert.match(html, /<ol class="[^"]*list-outside/);
  assert.doesNotMatch(html, /list-inside/);
  assert.match(html, /<a class="reply-link" target="_blank" rel="noopener noreferrer" href="https:\/\/github\.com\/WeAreFlowsta\/flowsta-vault-app">/);
  assert.match(html, /<code class="reply-code">flowsta-teams<\/code>/);
  assert.doesNotMatch(html, /<pre><code class="reply-code"/);
  assert.match(html, /<strong class="font-semibold/);
});
