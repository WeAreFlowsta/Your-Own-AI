/**
 * A Markdown document as plain text, for the ".txt" export: the same words
 * in the same order, without the marks. Deliberately modest: what a person
 * would trip over reading it in a plain editor goes (heading hashes, bold
 * and italic marks, link syntax, code fences' marker lines, rule lines);
 * the text inside code stays exactly as written.
 */
export function markdownToPlainText(md: string): string {
  const out: string[] = [];
  let inFence = false;
  for (const raw of md.replace(/\r\n/g, "\n").split("\n")) {
    if (/^\s*(```|~~~)/.test(raw)) {
      // The fence's own lines go; what they hold is kept untouched.
      inFence = !inFence;
      continue;
    }
    if (inFence) {
      out.push(raw);
      continue;
    }
    let line = raw;
    // A rule line becomes an empty one.
    if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      out.push("");
      continue;
    }
    line = line.replace(/^(\s*)#{1,6}\s+/, "$1"); // headings
    line = line.replace(/^(\s*)>\s?/, "$1"); // quotes
    line = line.replace(/!\[([^\]]*)\]\(([^)\s]+)[^)]*\)/g, "$1 ($2)"); // images
    line = line.replace(/\[([^\]]+)\]\(([^)\s]+)[^)]*\)/g, (_m, text: string, url: string) => (text === url ? url : `${text} (${url})`)); // links
    line = line.replace(/(\*\*|__)(?=\S)(.+?)(?<=\S)\1/g, "$2"); // bold
    line = line.replace(/(?<![\w*])\*(?=\S)([^*]+?)(?<=\S)\*(?![\w*])/g, "$1"); // italic, asterisks
    line = line.replace(/(?<![\w_])_(?=\S)([^_]+?)(?<=\S)_(?![\w_])/g, "$1"); // italic, underscores
    line = line.replace(/`([^`]+)`/g, "$1"); // inline code
    line = line.replace(/^(\s*)[*+]\s+/, "$1- "); // list marks, one kind
    out.push(line);
  }
  // No more than one empty line in a row, none at the ends.
  return out.join("\n").replace(/\n{3,}/g, "\n\n").trim() + "\n";
}
