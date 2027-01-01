/**
 * A command line taken apart into its steps, for the sentence on a permission
 * request (requestWords.ts). Strict: what is not read here for certain is not
 * read at all, and the card then says that it cannot tell. Nothing is run and
 * nothing is filled in, but the files of a plain loop.
 *
 * It must part a line where the shell parts it. So only a space, a tab and a
 * new line part words, and any other blank or hidden character ends the
 * reading.
 */
export interface Piece {
  words: string[];
  /** `> file`, and `>> file`, which keeps what is there. */
  writes: { path: string; more: boolean }[];
  /** A text in the command itself is handed to it (`<<'EOF'`). */
  text: boolean;
  /** What it says goes on to the next one. */
  piped: boolean;
  /** `< file`. */
  input?: string;
  /** What stands before it: `&&` lets it run only if the one before worked. */
  after: "" | "&&" | "||";
}

/** Characters that do not show, or that turn the direction of text. */
// eslint-disable-next-line no-control-regex, no-misleading-character-class
export const HIDDEN = /[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u180b-\u180f\u200b-\u200f\u2028-\u202e\u2060-\u206f\u2800\u3164\ufe00-\ufe0f\ufeff\uffa0\ufff0-\uffff\ue000-\uf8ff]|[\u{1d173}-\u{1d17a}]|[\u{e0000}-\u{e0fff}]/gu;

/** Stand where a text in the command was, and where a loop's file is named. */
const TEXT = "\ue000";
const ITEM = "\ue001";
/** The same without quotes around it: a name with a blank falls apart there. */
const BARE = "\ue002";
/** `{a,b}`: open and close. */
const OPEN = "\ue003";
const CLOSE = "\ue004";

function spread(word: string): string[] {
  const at = word.indexOf(OPEN);
  if (at < 0) return [word];
  const end = word.indexOf(CLOSE);
  return word.slice(at + 1, end).split(",").flatMap((x) => spread(word.slice(0, at) + x + word.slice(end + 1)));
}

/** `$(cat <<'EOF' .. EOF)` at the start of `text`: a text with more than one
 *  line, as it is. */
function catText(text: string): { says: string; long: number } | undefined {
  const m = /^\$\(cat[ \t]+<<[ \t]*(?:'([A-Za-z_]\w*)'|"([A-Za-z_]\w*)")[ \t]*\n/.exec(text);
  if (!m) return undefined;
  const rows = text.slice(m[0].length).split("\n");
  const end = rows.indexOf(m[1] ?? m[2]);
  if (end < 0) return undefined;
  const says = rows.slice(0, end).join("\n");
  const from = m[0].length + rows.slice(0, end + 1).join("\n").length;
  const close = /^[ \t\n]*\)/.exec(text.slice(from));
  return close ? { says: says.replace(/\n+$/, ""), long: from + close[0].length } : undefined;
}

/** Words of the shell itself that change how the rest is to be taken. */
const KEYWORDS = new Set(["while", "until", "if", "then", "elif", "else", "fi", "case", "esac", "select", "do", "done", "function", "coproc", "time", "!", "[[", "in"]);

/** The steps, or nothing when it holds anything this does not read: a
 *  variable, a command inside a command, a condition, a script. */
export function stepsOf(command: string, windows = false): Piece[] | undefined {
  const text = windows ? command.replace(/\r\n/g, "\n") : command;
  // The mark that makes an emoji colorful hides nothing.
  const odd = text.replace(/[\t\n\ufe0f]/g, "");
  if (odd.search(HIDDEN) >= 0 || /[^\S ]/.test(odd)) return undefined;
  // Another language's signs: cmd's %NAME% and ^, and the curly quotes that
  // PowerShell takes for straight ones.
  if (windows && /%[^%]*%|[\^‘’‚‛“”„]/.test(text)) return undefined;

  const out: Piece[] = [];
  const texts: { dash: boolean; end: string; plain: boolean }[] = [];
  let loop: { item: string; files: string[]; begun: boolean } | undefined;
  let words: string[] = [];
  let writes: Piece["writes"] = [];
  let word: string | undefined;
  let into = false;
  let more = false;
  let taking = false;
  let input: string | undefined;
  let after: Piece["after"] = "";

  const endWord = () => {
    if (word === undefined) return;
    if (taking) {
      input = word;
      taking = false;
    } else if (into) writes.push({ path: word, more });
    else words.push(word);
    into = false;
    word = undefined;
  };

  /** False: this is not read. */
  const endStep = (piped: boolean, aside = false): boolean => {
    endWord();
    if (into || taking) return false;
    let w = words;
    const to = writes;
    const takes = input;
    input = undefined;
    words = [];
    writes = [];
    if (!w.length && !to.length) return !piped && takes === undefined;
    if (takes !== undefined && (!w.length || /[\ue000-\ue004]/.test(takes) || w[0] === "for" || w[0] === "do" || w[0] === "done")) return false;
    const before = out[out.length - 1];
    if (w[0] === "for") {
      if (loop || to.length || piped || aside || before?.piped || w.length < 4 || w[2] !== "in" || !/^[A-Za-z_]\w*$/.test(w[1]) || w.some((x) => x.includes(TEXT))) return false;
      loop = { item: w[1], files: w.slice(3), begun: false };
      return true;
    }
    if (loop && !loop.begun) {
      if (w[0] !== "do") return false;
      loop.begun = true;
      w = w.slice(1);
      if (!w.length) return !to.length && !piped;
    } else if (w[0] === "done") {
      if (!loop || w.length > 1 || to.length || piped || aside || before?.piped) return false;
      loop = undefined;
      return true;
    }
    if (KEYWORDS.has(w[0])) return false;
    const { item, files } = loop ?? { item: "", files: [] };
    if (loop && w.some((x) => x.startsWith(`${item}=`) || x.startsWith(`${item}+=`))) return false;
    if (w.includes(BARE) && files.some((f) => /\s/.test(f))) return false;
    const full = w.flatMap((x) => (x === ITEM || x === BARE ? files : [x])).flatMap(spread);
    if (full.some((x) => /[\ue001-\ue004]/.test(x)) || to.some((x) => /[\ue000-\ue004]/.test(x.path))) return false;
    // A folder changed on the side, or inside a pipe, is not changed for what
    // follows; in a loop it is changed each time.
    if (full[0] === "cd" && (aside || piped || before?.piped || loop)) return false;
    out.push({ words: full.filter((x) => x !== TEXT), writes: to, piped, text: full.includes(TEXT), input: takes, after });
    return true;
  };

  /** The loop's own name for its file, at `i`: how long it is written. */
  const itemAt = (i: number): number => {
    const m = /^\$(?:\{([A-Za-z_]\w*)\}|([A-Za-z_]\w*))/.exec(text.slice(i, i + 80));
    return m && loop && (m[1] ?? m[2]) === loop.item ? m[0].length : 0;
  };

  /** `$HOME` and `$PWD` at the start of a path. */
  const ownFolder = (i: number): { as: string; long: number } | undefined => {
    const m = windows ? null : /^\$(?:(HOME|PWD)|\{(HOME|PWD)\})(?=[/\s"]|$)/.exec(text.slice(i, i + 12));
    return m ? { as: (m[1] ?? m[2]) === "HOME" ? "~" : ".", long: m[0].length } : undefined;
  };

  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    const next = text[i + 1];
    if (c === " " || c === "\t") endWord();
    else if (c === "\n") {
      const any = words.length || word !== undefined;
      if (!endStep(false)) return undefined;
      // A line may end in `&&`.
      if (any) after = "";
      for (const t of texts.splice(0)) {
        let found = false;
        const from = i + 1;
        let at = from;
        while (at < text.length && !found) {
          const end = text.indexOf("\n", at);
          const row = text.slice(at, end < 0 ? text.length : end);
          found = (t.dash ? row.replace(/^\t+/, "") : row) === t.end;
          if (found) {
            if (t.plain && /[$`\\]/.test(text.slice(from, at))) return undefined;
            i = end < 0 ? text.length : end;
          } else if (end < 0) return undefined;
          at = end + 1;
        }
        if (!found) return undefined;
      }
    } else if (c === "'") {
      const end = text.indexOf("'", i + 1);
      if (end < 0) return undefined;
      const inside = text.slice(i + 1, end);
      if (texts.length && inside.includes("\n")) return undefined;
      // cmd knows no such quotes.
      if (windows && /[&|<>;]/.test(inside)) return undefined;
      word = (word ?? "") + inside;
      i = end;
    } else if (c === '"') {
      let s = "";
      for (i++; i < text.length && text[i] !== '"'; i++) {
        const d = text[i];
        if (d === "`") return undefined;
        if (d === "$") {
          const t = windows || texts.length ? undefined : catText(text.slice(i));
          if (t) {
            s += t.says;
            i += t.long - 1;
            continue;
          }
          const own = s === "" && word === undefined ? ownFolder(i) : undefined;
          if (own) {
            s = own.as;
            i += own.long - 1;
            continue;
          }
          const n = itemAt(i);
          if (!n) return undefined;
          s += ITEM;
          i += n - 1;
        } else if (d === "\\") {
          const e = text[i + 1];
          if (windows && /["$`]/.test(e ?? "")) return undefined;
          if (!windows && e === "\n") i++;
          else if (!windows && /["\\$`]/.test(e ?? "")) s += text[++i];
          else s += d;
        } else {
          if (d === "\n" && texts.length) return undefined;
          s += d;
        }
      }
      if (i >= text.length) return undefined;
      word = (word ?? "") + s;
    } else if (c === "\\") {
      if (next === undefined) return undefined;
      if (windows) {
        // A path keeps its backslashes, in all but one of the shells there.
        if (/[^\w.\\~-]/.test(next) || /^-/.test(word ?? "")) return undefined;
        word = (word ?? "") + c;
      } else if (next === "\n") i++;
      else word = (word ?? "") + text[++i];
    } else if (c === "$") {
      const folder = word === undefined ? ownFolder(i) : undefined;
      const n = folder?.long ?? itemAt(i);
      if (!n) return undefined;
      word = (word ?? "") + (folder?.as ?? BARE);
      i += n - 1;
    } else if (c === "{") {
      const m = windows ? null : /^\{([\w./*-]*(?:,[\w./*-]*)+)\}/.exec(text.slice(i, i + 400));
      if (!m) return undefined;
      word = (word ?? "") + OPEN + m[1] + CLOSE;
      i += m[0].length - 1;
    } else if (windows && c === ",") return undefined;
    else if (/[`()}]/.test(c)) return undefined;
    else if (c === "#" && word === undefined) {
      if (windows) return undefined;
      while (i + 1 < text.length && text[i + 1] !== "\n") i++;
    } else if (c === "<" && !windows && !/[<(&>]/.test(next ?? "<")) {
      if (into || taking || input !== undefined || (word !== undefined && /^\d+$/.test(word))) return undefined;
      endWord();
      taking = true;
    } else if (c === "<") {
      const m = windows ? null : /^<<(-?)[ \t]*(?:'([A-Za-z_]\w*)'|"([A-Za-z_]\w*)"|([A-Za-z_]\w*))(?=[ \t\n;&|>]|$)/.exec(text.slice(i, i + 200));
      if (!m || into || taking || (word !== undefined && /^\d+$/.test(word))) return undefined;
      endWord();
      words.push(TEXT);
      texts.push({ dash: !!m[1], end: m[2] ?? m[3] ?? m[4], plain: m[4] !== undefined });
      i += m[0].length - 1;
    } else if (c === ">") {
      // `2>&1`, `2>/dev/null`: where messages go is not news.
      const quiet = /^>{1,2}(?:&[12]|[ \t]*\/dev\/null|[ \t]*nul)(?=[ \t\n;&|]|$)/i.exec(text.slice(i, i + 40));
      if (word !== undefined && /^\d$/.test(word)) word = undefined;
      endWord();
      if (into || taking) return undefined;
      if (quiet && (windows || !/nul$/i.test(quiet[0].replace(/\/dev\/null$/, "")))) {
        i += quiet[0].length - 1;
        continue;
      }
      into = true;
      more = next === ">";
      if (more) i++;
    } else if (c === "&") {
      if (next === ">") return undefined;
      if (next === "&") i++;
      if (!endStep(false, next !== "&")) return undefined;
      after = next === "&" ? "&&" : "";
    } else if (c === "|") {
      if (next === "&") return undefined;
      if (next === "|") i++;
      if (!endStep(next !== "|", next === "|")) return undefined;
      after = next === "|" ? "||" : after;
    } else if (c === ";") {
      if (!endStep(false)) return undefined;
      after = "";
    } else word = (word ?? "") + c;
  }
  if (!endStep(false) || texts.length || loop) return undefined;
  return out.length && !out[out.length - 1].piped ? out : undefined;
}

export interface Args {
  names: string[];
  /** Was one of these given? */
  has: (...flags: string[]) => boolean;
  values: (...flags: string[]) => string[];
}

/** A program's words, when every flag among them is one of `known`, written
 *  as `r` (-r), `n:` (-n takes the next word), `--all`, `--lines:`,
 *  `--color=` (with or without a value) and `#` (-20). Nothing otherwise: a
 *  flag not known here may change everything. */
export function argsOf(args: string[], known: string): Args | undefined {
  const flags = new Set(known.split(" ").filter(Boolean));
  const names: string[] = [];
  const given = new Map<string, string[]>();
  const put = (flag: string, value?: string) => given.set(flag, [...(given.get(flag) ?? []), ...(value === undefined ? [] : [value])]);
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === "--") {
      names.push(...args.slice(i + 1));
      break;
    }
    if (a === "-" || !a.startsWith("-")) names.push(a);
    else if (flags.has("#") && /^-\d+$/.test(a)) put("#", a.slice(1));
    else if (a.startsWith("--")) {
      const eq = a.indexOf("=");
      const flag = eq < 0 ? a : a.slice(0, eq);
      if (flags.has(`${flag}:`)) {
        const value = eq < 0 ? args[++i] : a.slice(eq + 1);
        if (value === undefined) return undefined;
        put(flag, value);
      } else if (flags.has(`${flag}=`)) put(flag, eq < 0 ? undefined : a.slice(eq + 1));
      else if (eq < 0 && flags.has(flag)) put(flag);
      else return undefined;
    } else {
      for (let j = 1; j < a.length; j++) {
        if (flags.has(`${a[j]}:`)) {
          const value = j + 1 < a.length ? a.slice(j + 1) : args[++i];
          if (value === undefined) return undefined;
          put(a[j], value);
          break;
        }
        if (!flags.has(a[j])) return undefined;
        put(a[j]);
      }
    }
  }
  return { names, has: (...f) => f.some((x) => given.has(x)), values: (...f) => f.flatMap((x) => given.get(x) ?? []) };
}

/** The computer a web or git address leads to, as the programs take it. */
export function hostOf(url: string): string | undefined {
  // eslint-disable-next-line no-control-regex
  if (/[\\\s\u0000-\u0020]/.test(url)) return undefined;
  const short = /^[\w][\w.-]*@([a-z0-9][a-z0-9.-]*):(?!\/\/)[^:]*$/i.exec(url);
  let host = short?.[1];
  if (!host) {
    if (!/^(https?|ssh|git|ftp):\/\/[^/]/i.test(url)) return undefined;
    try {
      const u = new URL(url);
      if (u.password || (u.username && u.protocol !== "ssh:")) return undefined;
      host = u.hostname;
    } catch {
      return undefined;
    }
  }
  host = host.toLowerCase();
  if (!/^([a-z0-9_-]+(\.[a-z0-9_-]+)*\.?|\[[0-9a-f:.]+\])$/.test(host)) return undefined;
  return host.replace(/^www\.(?=.*\.)/, "");
}
