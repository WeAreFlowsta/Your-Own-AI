// plainText.ts: the ".txt" export keeps the words and drops the marks.
import test from "node:test";
import assert from "node:assert";
import { markdownToPlainText } from "../src/utils/plainText.ts";

test("headings, bold, italic, inline code and links lose their marks", () => {
  const md = "# Title\n\n## A **bold** and *slanted* and _also_ `code` [site](https://example.com) line\n";
  assert.strictEqual(markdownToPlainText(md), "Title\n\nA bold and slanted and also code site (https://example.com) line\n");
});

test("a link whose text is its address is written once", () => {
  assert.strictEqual(markdownToPlainText("[https://a.b/c](https://a.b/c)"), "https://a.b/c\n");
});

test("code inside a fence is kept exactly; the fence lines go", () => {
  const md = "Run:\n\n```bash\nls **/*.md  # _not_ italic\n```\nDone.";
  assert.strictEqual(markdownToPlainText(md), "Run:\n\nls **/*.md  # _not_ italic\nDone.\n");
});

test("lists keep their shape with one kind of mark; numbers stay", () => {
  assert.strictEqual(markdownToPlainText("* one\n+ two\n- three\n1. four"), "- one\n- two\n- three\n1. four\n");
});

test("rule lines and runs of empty lines collapse; quotes lose their mark", () => {
  assert.strictEqual(markdownToPlainText("a\n\n---\n\n\n> said\n\nb\n"), "a\n\nsaid\n\nb\n");
});

test("names with underscores and arithmetic with asterisks are left alone", () => {
  assert.strictEqual(markdownToPlainText("save_text_download and 3 * 4 * 5"), "save_text_download and 3 * 4 * 5\n");
});
