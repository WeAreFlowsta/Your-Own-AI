/**
 * Shared markdown rendering utility.
 *
 * Renders markdown text to styled HTML using marked + highlight.js.
 * Used by ChatMessage, Memory page, and thinking panels.
 */
import { marked } from "marked";
import { markedHighlight } from "marked-highlight";
import hljs from "highlight.js";

// Configure marked with highlight.js (runs once on import)
marked.use({ gfm: true, breaks: false });
marked.use(
  markedHighlight({
    emptyLangClass: "hljs",
    langPrefix: "hljs language-",
    highlight(code: string, lang: string) {
      if (lang && hljs.getLanguage(lang)) {
        return hljs.highlight(code, { language: lang }).value;
      }
      return hljs.highlightAuto(code).value;
    },
  }),
);

/**
 * Render markdown text to styled HTML string.
 */
/** Turn delimiters a local model can emit as text when the engine does
 *  not treat its closer as an end token (Gemma 4's "<turn|>" on the memory
 *  page, 09-11). Generation stops on them now; this trims one that already
 *  sits in recorded text. Mirrors llm.rs TURN_MARKERS. */
const TURN_MARKERS = ["<turn|>", "<|turn>", "<end_of_turn>", "<start_of_turn>", "<|im_end|>", "<|im_start|>", "<|eot_id|>", "<|end|>"];

export function stripTurnMarkers(text: string): string {
  let out = text;
  for (const m of TURN_MARKERS) if (out.includes(m)) out = out.split(m).join("");
  return out;
}

/** A small model now and then indents its whole answer, or a part of it,
 *  by four spaces; markdown reads that as a code block and shows the bare
 *  "**" (the trip test, 2026-12-09). Code a model means as code comes in a
 *  fence. An indented block outside a fence and outside a list is set back
 *  to the margin when it is the whole text or holds bold text. */
export function unindentProse(text: string): string {
  const lines = text.split("\n");
  const indent = (l: string) => (l.startsWith("\t") ? 4 : l.length - l.trimStart().length);
  const blank = (l: string) => l.trim() === "";
  const listItem = (l: string) => /^\s*([-*+]|\d+[.)])\s/.test(l);
  const everyLine = lines.filter((l) => !blank(l));
  let fenced = false;
  let lastText = "";
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    if (/^\s*(```|~~~)/.test(l)) {
      fenced = !fenced;
      lastText = l;
      continue;
    }
    if (fenced || blank(l)) continue;
    const opens = indent(l) >= 4 && (i === 0 || blank(lines[i - 1])) && !listItem(lastText) && indent(lastText) < 4;
    if (!opens) {
      lastText = l;
      continue;
    }
    let end = i;
    for (let j = i; j < lines.length && (blank(lines[j]) || (indent(lines[j]) >= 4 && !/^\s*(```|~~~)/.test(lines[j]))); j++) {
      if (!blank(lines[j])) end = j;
    }
    const block = lines.slice(i, end + 1);
    const whole = block.filter((x) => !blank(x)).length === everyLine.length;
    if (whole || block.some((x) => /\*\*[^*\s][^*]*\*\*/.test(x))) {
      const cut = Math.min(...block.filter((x) => !blank(x)).map((x) => (x.startsWith("\t") ? 1 : indent(x))));
      for (let j = i; j <= end; j++) lines[j] = blank(lines[j]) ? lines[j] : lines[j].slice(cut);
    }
    lastText = lines[end];
    i = end;
  }
  return lines.join("\n");
}

export function renderMarkdown(text: string): string {
  let html = marked.parse(unindentProse(stripTurnMarkers(text))) as string;
  // Add styled classes to elements
  // One left edge for a reply's text: a list's numbers and marks hang in
  // the margin, so a wrapped line returns under the words and not under
  // the number. All six heading levels are drawn as headings (a model
  // often writes its sections at level 4). Structure comes from size and
  // space; bold is one step up, not two.
  html = html
    .replace(/<p>/g, '<p class="mb-3 last:mb-0">')
    .replace(/<ol>/g, '<ol class="list-decimal list-outside my-3 pl-6 space-y-1">')
    .replace(/<ol start=/g, '<ol class="list-decimal list-outside my-3 pl-6 space-y-1" start=')
    .replace(/<ul>/g, '<ul class="list-disc list-outside my-3 pl-6 space-y-1">')
    .replace(/<li>/g, '<li class="py-0.5 pl-1">')
    .replace(/<strong>/g, '<strong class="font-semibold text-[var(--text-primary)]">')
    .replace(/<h1>/g, '<h1 class="text-2xl font-semibold mt-6 mb-3 first:mt-0 text-[var(--text-primary)]">')
    .replace(/<h2>/g, '<h2 class="text-xl font-semibold mt-6 mb-2 first:mt-0 text-[var(--text-primary)]">')
    .replace(/<h3>/g, '<h3 class="text-lg font-semibold mt-5 mb-2 first:mt-0 text-[var(--text-primary)]">')
    .replace(/<h4>/g, '<h4 class="text-base font-semibold mt-5 mb-2 first:mt-0 text-[var(--text-primary)]">')
    .replace(/<h5>/g, '<h5 class="text-sm font-semibold mt-4 mb-1 first:mt-0 text-[var(--text-primary)]">')
    .replace(/<h6>/g, '<h6 class="text-sm font-semibold mt-4 mb-1 first:mt-0 text-[var(--text-secondary)]">')
    .replace(
      /<table>/g,
      '<table class="w-full my-4 text-sm border-collapse">',
    )
    .replace(
      /<tr>/g,
      '<tr class="border-b border-[var(--border-reply)]">',
    )
    .replace(
      /<th>/g,
      '<th class="p-2 font-semibold text-left text-[var(--text-primary)] border-b-2 border-[var(--border-reply)]">',
    )
    .replace(/<td>/g, '<td class="p-2 align-top">')
    // Words in code marks inside a sentence: a small label on a soft
    // ground. (A block of code keeps its own look: it is inside <pre>.)
    .replace(/<pre><code>/g, '<pre><code class="hljs">')
    .replace(/<code>/g, '<code class="reply-code">')
    // An address a model put in code marks is an address: it is a link,
    // in the text's own font.
    .replace(/<code class="reply-code">(https?:\/\/[^\s<"]+)<\/code>/g, '<a href="$1">$1</a>')
    .replace(/<a href=/g, '<a class="reply-link" target="_blank" rel="noopener noreferrer" href=');
  return html;
}
