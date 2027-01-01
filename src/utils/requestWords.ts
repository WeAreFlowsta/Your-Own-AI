/**
 * What a permission request will do, in plain words.
 *
 * Worked out here from the request itself: never from what the AI says about
 * it, and never by a model. The reading is strict. A command, or a part of
 * one, that is not understood is said to be so, and no sentence reassures
 * about a command that was only partly read.
 *
 * Names out of the request (files, sites, packages) are parts of their own,
 * shown in bold and cleaned (`name`), so a name cannot pass as our sentence.
 */
export type Part = string | { name: string };

/** Why a person may want to look twice. In the order they are said. */
export type Care = "admin" | "sent" | "gone" | "outside" | "computer" | "unknown";

export interface Said {
  title: string;
  does: Part[];
  warn?: string;
  /** What kind of thing it is, for the picture beside the title. */
  icon: "run" | "edit" | "delete" | "web" | "install" | "read" | "move";
  /** All of it was understood: the sentence can stand for the request. */
  read: boolean;
}

interface Step {
  title: string;
  /** Reads after "It": "deletes ..". */
  does: Part[];
  care?: Care[];
  icon?: Said["icon"];
  /** Paths it touches, as written. */
  paths?: string[];
  /** Only looks. */
  reads?: boolean;
}

/** What the disk says about a path (`request_look.rs`). */
export interface Found {
  there: boolean;
  folder: boolean;
  files: number;
  /** More than were counted. */
  more?: boolean;
  /** A link itself. */
  link?: boolean;
  /** Reached through a link that leads out of the project. */
  outside?: boolean;
}

export interface Place {
  /** Where the AI works: the project's folder, or the copy of it. */
  folder?: string;
  /** The person's home folder. */
  home?: string;
  /** The AI works in a copy of the project. */
  copy?: boolean;
  /** What is at a path, written from where the AI works. */
  look?: (path: string) => Found | undefined;
}

const MAX_NAME = 60;
const MAX_STEPS = 5;

// Control characters, and the marks that turn the direction of text or take no room.
// eslint-disable-next-line no-control-regex
const HIDDEN = /[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u200b-\u200f\u2028-\u202e\u2060-\u2069\ufeff]/g;

export function name(text: string): { name: string } {
  const t = text.replace(HIDDEN, "").replace(/\s+/g, " ").trim();
  return { name: t.length > MAX_NAME ? `${t.slice(0, MAX_NAME - 1).trimEnd()}…` : t };
}

/** "a", "a and b", "a, b and 3 more". */
function list(items: string[], most = 3): Part[] {
  const shown = items.length > most ? items.slice(0, most - 1) : items;
  const more = items.length - shown.length;
  const out: Part[] = [];
  shown.forEach((x, i) => {
    if (i) out.push(i === shown.length - 1 && !more ? " and " : ", ");
    out.push(name(x));
  });
  if (more) out.push(` and ${more} more`);
  return out;
}

// ---------------------------------------------------------------- reading it

interface Piece {
  words: string[];
  /** `> file`, and `>> file`, which keeps what is there. */
  writes: { path: string; more: boolean }[];
  /** A text in the command itself is handed to it (`<<'EOF'`). */
  text: boolean;
  /** What a pipe hands on to the next. */
  piped: boolean;
}

/** Stands where a text in the command was; no command holds it. */
const TEXT = "\ue000";

/** The texts in a command (`<<'EOF' .. EOF`) taken out, their place marked.
 *  Nothing when one has no end, or could run something itself. */
function withoutTexts(line: string): string | undefined {
  if (line.includes(TEXT)) return undefined;
  const lines = line.split(/\r?\n/);
  const out: string[] = [];
  for (let i = 0; i < lines.length; i++) {
    const at = /<<(-?)[ \t]*(?:'([A-Za-z_]\w*)'|"([A-Za-z_]\w*)"|([A-Za-z_]\w*))/.exec(lines[i]);
    if (!at) {
      out.push(lines[i]);
      continue;
    }
    const rest = lines[i].slice(at.index + at[0].length);
    if (rest.includes("<<")) return undefined;
    const end = at[2] ?? at[3] ?? at[4];
    const from = i + 1;
    for (i++; i < lines.length && (at[1] ? lines[i].replace(/^\t+/, "") : lines[i]) !== end; i++);
    if (i >= lines.length) return undefined;
    if (at[4] && /[$`]/.test(lines.slice(from, i).join("\n"))) return undefined;
    out.push(`${lines[from - 1].slice(0, at.index)} ${TEXT} ${rest}`);
  }
  return out.join("\n");
}

const LOOP = /(^|[;\n&][ \t]*)for[ \t]+([A-Za-z_]\w*)[ \t]+in[ \t]+([\w./*?~@%+,:= \t-]+?)[ \t]*[;\n]\s*do\s+([\s\S]*?)[;\n]\s*done(?=[ \t]*(?:$|[;\n&]))/;

/** A plain loop over named files, as its steps done to all of them. One with
 *  anything more to it stays as it is, and is not read. */
function withoutLoops(text: string): string {
  let out = text;
  for (let n = 0; n < 5; n++) {
    const m = LOOP.exec(out);
    if (!m) break;
    const [all, before, item, files, body] = m;
    if (new RegExp(`\\b(for|while|until|if|case|select|do|done)\\b|\\b${item}=`).test(body)) break;
    const each = new RegExp(`(^|\\s)(?:"\\$${item}"|"\\$\\{${item}\\}"|\\$${item}|\\$\\{${item}\\})(?=\\s|$|;)`, "g");
    out = out.slice(0, m.index) + before + body.replace(each, (_, space) => space + files.trim()) + out.slice(m.index + all.length);
  }
  return out;
}

/** A command line as its steps, or nothing when it holds anything this does
 *  not read: a variable, a command inside a command, a script. */
export function stepsOf(line: string): Piece[] | undefined {
  const bare = withoutTexts(line);
  if (bare === undefined) return undefined;
  const text = withoutLoops(bare.replace(/\\\r?\n/g, " "));
  const out: Piece[] = [];
  let more = false;
  let words: string[] = [];
  let writes: Piece["writes"] = [];
  let word: string | undefined;
  let into = false;
  const endWord = () => {
    if (word === undefined) return;
    if (into) writes.push({ path: word, more });
    else words.push(word);
    into = false;
    word = undefined;
  };
  const endStep = (piped: boolean): boolean => {
    endWord();
    if (into) return false;
    if (words.length || writes.length) out.push({ words: words.filter((w) => w !== TEXT), writes, piped, text: words.includes(TEXT) });
    else if (piped) return false;
    words = [];
    writes = [];
    return true;
  };
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === "'") {
      const end = text.indexOf("'", i + 1);
      if (end < 0) return undefined;
      word = (word ?? "") + text.slice(i + 1, end);
      i = end;
    } else if (c === '"') {
      let s = "";
      for (i++; i < text.length && text[i] !== '"'; i++) {
        if (text[i] === "$" || text[i] === "`") return undefined;
        if (text[i] === "\\" && /["\\$`]/.test(text[i + 1] ?? "")) i++;
        s += text[i];
      }
      if (i >= text.length) return undefined;
      word = (word ?? "") + s;
    } else if (c === "\\") {
      // A Windows path keeps its backslashes; before a space or a mark it hides one.
      if (/[\s'"\\$`&|;<>()*?]/.test(text[i + 1] ?? "")) word = (word ?? "") + text[++i];
      else word = (word ?? "") + c;
    } else if (c === "$" || c === "`" || c === "(" || c === ")" || c === "{" || c === "}") {
      return undefined;
    } else if (c === "#" && word === undefined) {
      while (i + 1 < text.length && text[i + 1] !== "\n") i++;
    } else if (c === "<") {
      return undefined;
    } else if (c === ">") {
      // `2>&1`, `2>/dev/null`: where messages go is not news.
      const quiet = /^>{1,2}(?:&[12]|\s*\/dev\/null)(?=\s|$|[;&|])/.exec(text.slice(i));
      if (quiet) {
        if (word !== undefined && /^[12&]$/.test(word)) word = undefined;
        endWord();
        i += quiet[0].length - 1;
        continue;
      }
      if (word !== undefined && /^\d$/.test(word)) word = undefined;
      endWord();
      if (into) return undefined;
      into = true;
      more = text[i + 1] === ">";
      if (more) i++;
    } else if (c === "&") {
      if (text[i + 1] === "&") i++;
      else if (text[i + 1] === ">") return undefined;
      if (!endStep(false)) return undefined;
    } else if (c === "|") {
      const or = text[i + 1] === "|";
      if (or) i++;
      if (!endStep(!or)) return undefined;
    } else if (c === ";" || c === "\n") {
      if (!endStep(false)) return undefined;
    } else if (/\s/.test(c)) {
      endWord();
    } else {
      word = (word ?? "") + c;
    }
  }
  if (!endStep(false)) return undefined;
  return out.length && !out[out.length - 1].piped ? out : undefined;
}

// ---------------------------------------------------------------- where it is

const slashes = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "") || "/";

/** A path as the person knows it, and whether it lies in the project. Not
 *  known where it starts from = not said to be inside. */
export function placed(path: string, at: Place, from: string | undefined = ""): { shown: string; outside: boolean } {
  const p = slashes(path);
  const folder = at.folder ? slashes(at.folder) : undefined;
  const home = at.home ? slashes(at.home) : undefined;
  const same = (a: string, b: string) => (/^[a-z]:/i.test(b) ? a.toLowerCase() === b.toLowerCase() : a === b);
  const tidy = (x: string) => {
    const absolute = x.startsWith("/");
    const out: string[] = [];
    for (const s of x.split("/")) {
      if (!s || s === ".") continue;
      if (s === "..") {
        if (out.length && out[out.length - 1] !== "..") out.pop();
        else if (!absolute) out.push("..");
      } else out.push(s);
    }
    return (absolute ? "/" : "") + out.join("/");
  };
  let whole: string;
  if (/^~(\/|$)/.test(p)) {
    if (!home) return { shown: p, outside: true };
    whole = tidy(home + p.slice(1));
  } else if (p.startsWith("/") || /^[a-z]:/i.test(p)) whole = tidy(p);
  else {
    if (from === undefined) return { shown: p, outside: true };
    const inside = tidy(`${from}/${p}`.replace(/^\/+/, ""));
    if (!inside.startsWith("..")) return { shown: inside || "this project", outside: false };
    if (!folder) return { shown: p, outside: true };
    whole = tidy(`${folder}/${inside}`);
  }
  if (folder && same(whole, folder)) return { shown: "this project", outside: false };
  if (folder && same(whole.slice(0, folder.length + 1), `${folder}/`)) return { shown: whole.slice(folder.length + 1), outside: false };
  if (home && same(whole, home)) return { shown: "your home folder", outside: true };
  if (home && whole.startsWith(`${home}/`)) return { shown: `~/${whole.slice(home.length + 1)}`, outside: true };
  return { shown: whole, outside: true };
}

// ------------------------------------------------------------- what it means

const isFlag = (w: string) => /^-/.test(w) && w !== "-";
const plain = (args: string[]) => args.filter((a) => !isFlag(a));
const has = (args: string[], short: string, ...long: string[]) => args.some((a) => long.some((l) => a === l || a.startsWith(`${l}=`)) || (!!short && /^-[a-zA-Z]+$/.test(a) && a.includes(short)));

const LOOK = new Set(["ls", "cat", "head", "tail", "wc", "grep", "rg", "pwd", "which", "file", "stat", "du", "df", "tree", "sort", "uniq", "cut", "diff", "less", "more", "nl", "basename", "dirname", "realpath", "whoami", "date", "uname", "dir", "type", "jq", "column", "true"]);
const SHELLS = /^(bash|sh|zsh|dash|fish|pwsh|powershell|cmd)(\.exe)?$/;
const RUNNERS = /^(python[\d.]*|py|node|nodejs|deno|bun|ruby|perl|php|lua|Rscript)(\.exe)?$/;

const RUN = "run a command";
const unknown = (words: string[]): Step => ({ title: "run a program", does: ["runs the program ", name(words[0].split(/[\\/]/).pop() ?? words[0])], care: ["unknown"] });
const project = (does: Part[], title = RUN): Step => ({ title, does });

function installs(packages: string[], everywhere: boolean): Step {
  const what: Part[] = packages.length ? [...list(packages)] : ["the packages this project lists"];
  return {
    title: "install software",
    icon: "install",
    does: ["downloads ", ...what, everywhere ? " from the internet and installs it on this computer" : packages.length ? ` from the internet and adds ${packages.length > 1 ? "them" : "it"} to this project` : " from the internet"],
    care: everywhere ? ["computer"] : undefined,
  };
}

function git(args: string[]): Step | undefined {
  if (args.some((a) => a === "-C" || a === "-c" || a.startsWith("--git-dir") || a.startsWith("--work-tree"))) return undefined;
  const [sub, ...rest] = args;
  const names = plain(rest);
  switch (sub) {
    case "status": case "log": case "diff": case "show": case "blame": case "rev-parse": case "ls-files": case "describe": case "shortlog":
      return { title: "look at the project's history", icon: "read", does: ["looks at this project's git history"], reads: true };
    case "branch": case "tag": case "remote": case "stash":
      return names.length || rest.some(isFlag) ? undefined : { title: "look at the project's history", icon: "read", does: ["looks at this project's git history"], reads: true };
    case "init": return project(["starts a git history for this project, on this computer"]);
    case "add": return project(["marks changed files to be saved in git"]);
    case "commit": return project(["saves the changes in this project's git history, on this computer"], "save changes in git");
    case "push":
      return { title: "publish code", icon: "web", does: ["sends this project's saved changes to ", name(names[0] ?? "its online copy"), ...(has(rest, "f", "--force", "--force-with-lease") ? [", writing over what is there"] : [])], care: ["sent"] };
    case "pull": case "fetch": return { title: "get changes from the internet", icon: "web", does: ["gets the newest changes of this project from ", name(names[0] ?? "its online copy")] };
    case "clone": {
      const host = hostOf(names[0] ?? "");
      return { title: "download a project", icon: "web", does: ["downloads a project from ", name(host ?? names[0] ?? "the internet")], paths: names[1] ? [names[1]] : undefined };
    }
    case "rm": return deletes(names, has(rest, "r"));
    case "clean": return { title: "delete files", icon: "delete", does: ["deletes files in this project that git does not know"], care: ["gone"] };
    case "reset": return has(rest, "", "--hard") ? { title: "throw away changes", icon: "delete", does: ["throws away changes that were not saved in git"], care: ["gone"] } : undefined;
    case "restore": return { title: "throw away changes", icon: "delete", does: ["puts ", ...(names.length ? list(names) : ["files"]), " back as git last saved them, without the changes made since"], care: ["gone"] };
    default: return undefined;
  }
}

const deletes = (paths: string[], folders: boolean): Step | undefined =>
  paths.length ? { title: "delete files", icon: "delete", does: [folders && paths.length === 1 ? "deletes the folder " : "deletes ", ...list(paths)], care: ["gone"], paths } : undefined;

export function hostOf(url: string): string | undefined {
  const m = /^(?:https?|ssh|git|ftp):\/\/(?:[^/@\s]*@)?([a-z0-9.-]+)(?::\d+)?(?:[/?#]|$)/i.exec(url) ?? /^[a-z0-9_-]+@([a-z0-9.-]+):/i.exec(url);
  return m?.[1].toLowerCase().replace(/^www\./, "");
}

const onThisComputer = (host: string) => /^(localhost|127(\.\d+){3}|0\.0\.0\.0)$/.test(host);

/** curl and wget. Anything that could send something out and is not
 *  understood counts as sending. */
function fetches(prog: string, args: string[]): Step | undefined {
  const urls: string[] = [];
  const sent: string[] = [];
  const saved: string[] = [];
  let sends = false;
  let keeps = prog === "wget";
  const takes = /^(-H|--header|-A|--user-agent|-m|--max-time|--connect-timeout|--retry|-e|--referer|-w|--write-out|--timeout|-t|--tries|-T)$/;
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    const [flag, joined] = /^--[^=]+=/.test(a) ? [a.slice(0, a.indexOf("=")), a.slice(a.indexOf("=") + 1)] : [a, undefined];
    const value = () => joined ?? args[++i] ?? "";
    if (/^(-d|--data|--data-raw|--data-binary|--data-urlencode|--json|-F|--form|--upload-file|--post-data|--post-file|--body-data|--body-file)$/.test(flag) || (prog === "curl" && flag === "-T")) {
      sends = true;
      const v = value();
      const file = /(?:^|=)@([^;]+)/.exec(v)?.[1] ?? (/^(-T|--upload-file|--post-file|--body-file)$/.test(flag) ? v : undefined);
      if (file && file !== "-") sent.push(file);
    } else if (/^(-X|--request|--method)$/.test(flag)) {
      if (!/^(GET|HEAD)$/i.test(value())) sends = true;
    } else if (/^(-o|--output|-O|--output-document)$/.test(flag) && !(prog === "curl" && flag === "-O")) {
      keeps = true;
      const v = value();
      if (v !== "-" && v !== "/dev/null") saved.push(v);
      else keeps = false;
    } else if (flag === "-O" || flag === "--remote-name") keeps = true;
    else if (takes.test(flag)) value();
    else if (isFlag(a)) {
      // Joined short flags and the harmless long ones; any other is not read.
      if (!/^-[sSLfkIvqgcn#46]+[oO]?$|^--(silent|show-error|location|fail|insecure|head|compressed|quiet|no-verbose|no-check-certificate|ipv4|ipv6|progress-bar)$/.test(a)) return undefined;
      if (/o$/.test(a)) { keeps = true; saved.push(args[++i] ?? ""); } else if (/O$/.test(a)) keeps = true;
    } else urls.push(a);
  }
  const hosts = urls.map(hostOf);
  if (!urls.length || hosts.some((h) => !h)) return undefined;
  const sites = [...new Set(hosts as string[])];
  if (sites.every(onThisComputer) && !saved.length) return { title: "check something on this computer", icon: "web", does: ["asks a program that runs on this computer, at ", ...list(sites)] };
  if (sends) return { title: sent.length ? "send a file" : "send something out", icon: "web", does: ["sends ", ...(sent.length ? list(sent) : ["what is in the command below"]), " to ", ...list(sites)], care: ["sent"], paths: sent };
  if (keeps) return { title: "download a file", icon: "web", does: ["downloads ", urls.length > 1 ? `${urls.length} files` : "a file", " from ", ...list(sites), ...(saved.length ? [" and saves it as ", ...list(saved)] : [])], paths: saved };
  return { title: "read a web page", icon: "web", does: ["opens ", urls.length > 1 ? `${urls.length} pages` : "one page", " on ", ...list(sites), " and reads it"], reads: true };
}

function meaning(words: string[]): Step {
  let w = words;
  // NAME=value in front of a command.
  while (w.length && /^[A-Za-z_]\w*=/.test(w[0])) w = w.slice(1);
  if (!w.length) return { title: RUN, does: ["sets a value for the next command"], reads: true };
  const prog = w[0].split(/[\\/]/).pop()!.replace(/\.exe$/i, "");
  const args = w.slice(1);
  const names = plain(args);
  if (prog === "sudo" || prog === "doas") {
    if (!names.length || isFlag(args[0])) return { ...unknown(w), care: ["admin", "unknown"] };
    const inner = meaning(args);
    return { ...inner, reads: false, care: ["admin", ...(inner.care ?? [])] };
  }
  // A program given by its path is that file, whatever it is called.
  if (/[\\/]/.test(w[0]) && !/^\/(usr\/(local\/)?)?s?bin\//.test(w[0])) return { title: "run a program", does: ["runs ", name(w[0])], care: ["unknown"], paths: [w[0]] };
  const or = (s: Step | undefined) => s ?? unknown(w);
  if (LOOK.has(prog)) {
    if (prog === "sort" && has(args, "o", "--output")) return unknown(w);
    const files = /^(grep|rg|jq)$/.test(prog) ? names.slice(1) : prog === "cut" || prog === "date" || prog === "uname" || prog === "which" ? [] : names;
    return { title: "look at files", icon: "read", does: files.length ? ["looks at ", ...list(files)] : [prog === "ls" || prog === "tree" || prog === "pwd" || prog === "dir" ? "looks at what is in this folder" : "looks something up, changing nothing"], paths: files, reads: true };
  }
  switch (prog) {
    case "echo": case "printf": return { title: RUN, does: ["prints a line of text"], reads: true };
    case "sed":
      if (has(args, "i", "--in-place")) return { title: "change files", icon: "edit", does: ["changes text in ", ...list(names.slice(1))], care: ["gone"], paths: names.slice(1) };
      return args[0] === "-n" && /^[\d,$p]+$/.test(names[0] ?? "") ? { title: "look at files", icon: "read", does: names.length > 1 ? ["looks at ", ...list(names.slice(1))] : ["looks at some of the lines"], paths: names.slice(1), reads: true } : unknown(w);
    case "find":
      if (args.includes("-delete")) return { title: "delete files", icon: "delete", does: ["deletes every file it finds in ", ...list(names.slice(0, 1))], care: ["gone"], paths: names.slice(0, 1) };
      return args.some((a) => /^-(exec|execdir|ok|okdir|fprint|fprintf|fls|fprint0)$/.test(a)) ? unknown(w) : { title: "look for files", icon: "read", does: ["looks for files"], paths: names[0] && !/^-/.test(args[0]) ? [names[0]] : [], reads: true };
    case "cd": return { title: RUN, does: [], reads: true };
    case "mkdir": return names.length ? { title: "make a folder", icon: "edit", does: [names.length > 1 ? "makes the folders " : "makes the folder ", ...list(names)], paths: names } : unknown(w);
    case "touch": return names.length ? { title: "make a file", icon: "edit", does: ["makes ", ...list(names), " if it is not there yet"], paths: names } : unknown(w);
    case "cp": case "mv": case "copy": case "move": {
      if (has(args, "t", "--target-directory") || names.length < 2) return unknown(w);
      const from = names.slice(0, -1);
      const to = names[names.length - 1];
      const copy = prog[0] === "c";
      return { title: copy ? "copy files" : "move files", icon: "move", does: [copy ? "copies " : "moves ", ...list(from), " to ", name(to)], paths: names };
    }
    case "rm": case "unlink": case "shred": return or(deletes(names, has(args, "r", "--recursive") || has(args, "R")));
    case "rmdir": return or(names.length ? { title: "delete a folder", icon: "delete", does: ["deletes the empty folder ", ...list(names)], paths: names } : undefined);
    case "trash": case "trash-put": return or(names.length ? { title: "delete files", icon: "delete", does: ["puts ", ...list(names), " in the trash"], paths: names } : undefined);
    case "git": return or(git(args));
    case "curl": case "wget": return or(fetches(prog, args));
    case "npm": case "pnpm": case "yarn": case "bun": {
      const [sub, ...rest] = args;
      const given = plain(rest);
      if (/^(install|i|add|ci)$/.test(sub ?? "")) return rest.some((a) => /^--(prefix|cwd|dir)/.test(a) || a === "-C") ? unknown(w) : installs(given, has(rest, "g", "--global"));
      if (prog === "yarn" && !sub) return installs([], false);
      if (sub === "test" || sub === "t") return project(["runs this project's tests"], "run the tests");
      if (sub === "run" && given[0]) return project(["runs this project's own ", name(given[0]), " command"]);
      if (sub === "start") return project(["starts this project"]);
      if (sub === "publish") return { title: "publish code", icon: "web", does: ["publishes this project for everyone to download"], care: ["sent"] };
      if (/^(uninstall|remove|rm)$/.test(sub ?? "") && given.length) return project(["takes ", ...list(given), " out of this project"], "remove software");
      if (/^(ls|list|outdated|view|info|audit|why|--version|-v)$/.test(sub ?? "") && !rest.includes("fix") && !rest.includes("--fix")) return { title: "look at software", icon: "read", does: ["looks up the software this project uses"], reads: true };
      return unknown(w);
    }
    case "npx": case "pnpx": case "bunx": case "uvx": case "pipx":
      if (names[0] === "tsc" || names[0] === "eslint" || names[0] === "prettier") return project(["checks this project's code with ", name(names[0]), ...(args.some((a) => /^--(fix|write)$/.test(a)) ? [" and corrects what it can"] : [])], "check the code");
      return names[0] ? { title: "run a program", icon: "install", does: ["runs ", name(names[0]), ", downloading it first if it is not here"], care: ["unknown"] } : unknown(w);
    case "pip": case "pip3": {
      if (args[0] !== "install") return unknown(w);
      const listed = args.findIndex((a) => a === "-r" || a === "--requirement");
      return listed >= 0 ? { ...installs([], false), paths: args[listed + 1] ? [args[listed + 1]] : [] } : installs(names.slice(1), true);
    }
    case "brew": case "apt": case "apt-get": case "dnf": case "pacman": case "zypper": case "apk": case "snap": case "flatpak": case "winget": case "choco": case "scoop": case "gem":
      return /^(install|add|-S)$/.test(args[0] ?? "") && names.length ? installs(names.filter((n) => n !== args[0]), true) : unknown(w);
    case "cargo": case "go": {
      const sub = args[0] ?? "";
      if (sub === "test") return project(["runs this project's tests"], "run the tests");
      if (/^(check|clippy|vet)$/.test(sub)) return project(["checks this project's code"], "check the code");
      if (/^(build|fmt)$/.test(sub)) return project([sub === "fmt" ? "tidies this project's code" : "builds this project"], sub === "fmt" ? "tidy the code" : "build the project");
      if (sub === "run") return project(["builds and starts this project"]);
      if (sub === "add" || sub === "get") return installs(names.slice(1), false);
      if (sub === "install") return installs(names.slice(1), true);
      if (sub === "publish") return { title: "publish code", icon: "web", does: ["publishes this project for everyone to download"], care: ["sent"] };
      return unknown(w);
    }
    case "pytest": case "jest": case "vitest": case "mocha": return project(["runs this project's tests"], "run the tests");
    case "tsc": case "eslint": case "ruff": case "mypy": case "prettier": return project(["checks this project's code with ", name(prog)], "check the code");
  }
  if (RUNNERS.test(prog) || SHELLS.test(prog)) {
    if (args.length === 1 && /^(--version|-v|-V)$/.test(args[0])) return { title: RUN, does: ["looks up which version of ", name(prog), " is here"], reads: true };
    if (RUNNERS.test(prog) && args[0] === "-m" && args[1] === "pytest") return project(["runs this project's tests"], "run the tests");
    if (RUNNERS.test(prog) && args[0] === "-m" && /^pip3?$/.test(args[1] ?? "")) return meaning(args.slice(1));
    const file = args[0] && !isFlag(args[0]) ? args[0] : undefined;
    return file && file !== "-" ? { title: "run a program", does: ["runs the program ", name(file)], care: ["unknown"], paths: [file] } : { title: "run a program", does: ["runs a small program your AI wrote for this"], care: ["unknown"] };
  }
  return unknown(w);
}

// ------------------------------------------------------------- saying it

const outsideOf = (shown: string, at: Place) => `${name(shown).name} is outside ${at.copy ? "the copy your AI works in" : "this project"}.`;

const WARN: Record<Exclude<Care, "outside">, string> = {
  admin: "It runs with administrator rights, so it can change anything on this computer.",
  sent: "Once sent, it can't be taken back.",
  gone: "Undo can't bring it back.",
  computer: "It is installed on the whole computer, not only in this project.",
  unknown: "We can't tell from here what it changes.",
};

const first = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** Long lists of steps end in how many more there are. */
function joined(parts: Part[][]): Part[] {
  const shown = parts.length > MAX_STEPS ? parts.slice(0, MAX_STEPS - 1) : parts;
  const more = parts.length - shown.length;
  const out: Part[] = [];
  shown.forEach((p, i) => {
    if (i) out.push(i === shown.length - 1 && !more ? (shown.length > 2 ? ", and " : " and ") : ", ");
    out.push(...p);
  });
  if (more) out.push(`, and does ${more} more things`);
  return out;
}

function sentence(parts: Part[]): Part[] {
  const out = [...parts];
  if (typeof out[0] === "string") out[0] = first(out[0]);
  out.push(".");
  return out;
}

function warning(care: Set<Care>, outside: string[], at: Place): string | undefined {
  const order: Care[] = ["admin", "sent", "gone", "outside", "computer", "unknown"];
  const c = order.find((x) => care.has(x));
  if (!c) return undefined;
  const said = c === "outside" ? outsideOf(outside[0], at) : WARN[c];
  return care.has("unknown") && c !== "unknown" && c !== "admin" ? `${said.replace(/\.$/, "")}, and we can't tell what the rest does.` : said;
}

/** A command that is not read at all: no guess, and the title it may still
 *  have from the "Always ask me before" switches (`wants`). */
const unread = (wants?: string): Said => ({ title: wants ?? "Your AI wants to run a command", does: ["Runs the command below."], warn: WARN.unknown, icon: "run", read: false });

export function sayCommand(command: string, at: Place = {}, wants?: string): Said {
  const pieces = command.length > 20_000 ? undefined : stepsOf(command);
  if (!pieces) {
    return /^\s*(?:cd\s+\S+\s*&&\s*)?(python[\d.]*|node|bash|sh|ruby|perl)\s+(-\s*<<|<<|-[ce]\s)/.test(command)
      ? { title: wants ?? "Your AI wants to run a program", does: ["Runs a small program your AI wrote for this, shown below."], warn: WARN.unknown, icon: "run", read: false }
      : unread(wants);
  }
  const care = new Set<Care>();
  const outside: string[] = [];
  const steps: Step[] = [];
  // Where a relative name starts from; not known after a `cd` out of the project.
  let from: string | undefined = "";
  const look = (p: string) => (/^(~|\/|[a-z]:)/i.test(slashes(p)) ? at.look?.(p) : from === undefined ? undefined : at.look?.(from ? `${from}/${p}` : p));
  let fed: Step | undefined;
  // Every place it names was looked at: none is reached through a link unseen.
  let seen = true;
  for (const piece of pieces) {
    const step: Step = piece.words.length ? meaning(piece.words) : { title: "change a file", does: [] };
    if (piece.words[0] === "cd") {
      const to = placed(piece.words[1] ?? "~", at, from);
      from = to.outside ? undefined : to.shown === "this project" ? "" : to.shown;
      if (to.outside) {
        care.add("outside");
        outside.push(to.shown);
      }
      continue;
    }
    // A text handed to a program that runs it is a program itself.
    if (piece.text && piece.words.length && piece.words[0] !== "cat") {
      steps.push(RUNNERS.test(piece.words[0]) || SHELLS.test(piece.words[0]) ? { title: "run a program", does: ["runs a small program your AI wrote for this, shown below"] } : unknown(piece.words));
      care.add("unknown");
      fed = undefined;
      continue;
    }
    // Sent out: what an earlier step read is what goes.
    if (fed?.paths?.length && step.care?.includes("sent") && !step.paths?.length && step.icon === "web") {
      const to = step.does.lastIndexOf(" to ");
      step.does = ["sends ", ...list(fed.paths), ...step.does.slice(to)];
    }
    // What a page sent is run: the one thing to say about both.
    if (fed?.icon === "web" && (SHELLS.test(piece.words[0] ?? "") || RUNNERS.test(piece.words[0] ?? "") || piece.words[0] === "sudo")) {
      steps.pop();
      const site = fed.does.find((p): p is { name: string } => typeof p !== "string");
      steps.push({ title: "run a downloaded program", icon: "web", does: ["downloads a program from ", site ?? "the internet", " and runs it right away"] });
      care.add("unknown");
      if (piece.words[0] === "sudo") care.add("admin");
      fed = undefined;
      continue;
    }
    for (const p of [...(step.paths ?? []), ...piece.writes.map((w) => w.path)]) {
      const where = placed(p, at, from);
      const is = look(p);
      if (!is) seen = false;
      // A link that is deleted is only the link.
      if (is?.outside && !(is.link && step.icon === "delete")) {
        care.add("outside");
        outside.push(where.shown);
      } else if (where.outside && !/^\/(tmp|dev\/null)/.test(where.shown)) {
        care.add("outside");
        outside.push(where.shown);
      }
    }
    for (const c of step.care ?? []) care.add(c);
    if (piece.writes.length) {
      // `echo .. > file`: the file is the news, not the line that is printed.
      const wrote: Part[] = ["writes ", ...list(piece.writes.map((w) => w.path))];
      if (piece.writes.some((w) => !w.more && look(w.path)?.there)) {
        care.add("gone");
        wrote.push(", over what is in it now");
      }
      if (step.reads && !/web/.test(step.icon ?? "")) Object.assign(step, { title: "write a file", icon: "edit", does: wrote, reads: false });
      else step.does = [...step.does, " and ", ...wrote];
    }
    if (step.title === "delete files" && step.paths?.length === 1) {
      const c = look(step.paths[0]);
      const n = c?.files.toLocaleString("en-US");
      if (c?.folder) step.does = ["deletes the folder ", name(step.paths[0]), c.more ? " and everything in it" : c.files === 0 ? ", which holds no files" : c.files === 1 ? " and the one file in it" : ` and the ${n} files in it`];
      else if (c?.link) step.does = ["deletes the link ", name(step.paths[0]), ", not what it leads to"];
      else if (c?.there) step.does = ["deletes ", name(step.paths[0])];
    }
    // A pipe that only looks at what came before adds nothing to say.
    if (fed && step.reads && steps.length) {
      fed = piece.piped ? fed : undefined;
      continue;
    }
    steps.push(step);
    fed = piece.piped ? step : undefined;
  }
  // Looking around before the real work is not worth a word.
  const telling = steps.some((s) => !s.reads) ? steps.filter((s) => !s.reads) : steps.slice(0, 1);
  if (!telling.length) return { title: wants ?? "Your AI wants to run a command", does: ["Goes to another folder and does nothing there."], warn: warning(care, outside, at), icon: "read", read: true };
  // In a copy nothing of the person's own is gone, when all of it stays there.
  const onlyCopy = !!at.copy && care.has("gone") && care.size === 1 && seen;
  if (onlyCopy) care.delete("gone");
  const does = sentence(joined(telling.map((s) => s.does)));
  if (onlyCopy) does.push(" That is in the copy: your own files stay as they are.");
  const title = telling.length > 1 && new Set(telling.map((s) => s.title)).size > 1 ? "Your AI wants to do several things" : `Your AI wants to ${telling[0].title}`;
  return {
    title: telling.length === 1 && wants && !telling[0].icon ? wants : title,
    does,
    warn: warning(care, outside, at),
    icon: telling.length > 1 ? "run" : telling[0].icon ?? "run",
    read: !care.has("unknown"),
  };
}

/** The paths a command names, as `look` is asked for them. */
export function pathsOf(command: string, at: Place = {}): string[] {
  const asked = new Set<string>();
  sayCommand(command, { ...at, look: (p) => void asked.add(p) as undefined });
  return [...asked];
}

/** A change to a file by the editing tool, which Undo puts back in a project.
 *  `whole`: the text given is the whole file. */
export function sayEdit(path: string | undefined, lines: { added: number; removed: number; whole?: boolean } | undefined, at: Place = {}, undo = true): Said {
  const where = path ? placed(path, at) : undefined;
  const is = path ? at.look?.(path) : undefined;
  // Where the project is could not be read: neither inside nor outside is said.
  const known = !!at.folder || !/^(~|\/|[a-z]:)/i.test(slashes(path ?? ""));
  const outside = !!where && known && (where.outside || !!is?.outside);
  const n = lines ? Math.max(lines.added, lines.removed) : 0;
  const count = `${n.toLocaleString("en-US")} line${n === 1 ? "" : "s"}`;
  const file: Part = where ? name(where.shown) : "a file";
  const isNew = !!lines?.whole && is?.there === false;
  const does: Part[] = isNew
    ? ["Makes ", file, ...(n ? [`, ${count} long`] : []), "."]
    : lines?.whole
      ? ["Writes all of ", file, ...(is?.there ? [", over what is in it now"] : []), "."]
      : ["Changes ", ...(n ? [`${count} in `] : []), file, "."];
  if (undo && known && !outside) does.push(" You can undo it afterward.");
  return { title: isNew ? "Your AI wants to make a file" : "Your AI wants to change a file", does, warn: outside ? outsideOf(where!.shown, at) : undefined, icon: "edit", read: true };
}

/** A page read by the app's own reader: nothing but the address goes out. */
export function sayPage(url: string): Said {
  const host = hostOf(url);
  return { title: "Your AI wants to read a web page", does: host ? ["Opens one page on ", name(host), " and reads it. Only the address below is sent."] : ["Opens the page below and reads it."], icon: "web", read: true };
}

/** The same outside a project, where an AI uses its tools in a folder of its own. */
export function notInProject(s: Said): Said {
  const words = (t: string) => t.replace(/\bthis project's\b/g, "the folder's").replace(/\bthis project\b/g, "the folder your AI works in");
  return { ...s, does: s.does.map((p) => (typeof p === "string" ? words(p) : p)), warn: s.warn && words(s.warn) };
}

/** The AI's own reason, as words of its own: no marks that would end the
 *  quotation, and not longer than a reason is. */
export function reasonOf(text: unknown): string | undefined {
  if (typeof text !== "string") return undefined;
  const t = text.replace(HIDDEN, " ").replace(/[“”„«»"]/g, "'").replace(/\s+/g, " ").trim();
  return t ? (t.length > 240 ? `${t.slice(0, 239).trimEnd()}…` : t) : undefined;
}

/** The sentence as text, for the one-line receipt and the tests. */
export const asText = (parts: Part[]): string => parts.map((p) => (typeof p === "string" ? p : p.name)).join("");
