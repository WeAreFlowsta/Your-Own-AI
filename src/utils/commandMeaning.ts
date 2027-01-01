/**
 * What one step of a command does, in plain words (requestWords.ts puts the
 * steps together). Each program is known by the flags and words named here.
 * Anything else about it makes it an unknown program, and the card then says
 * that it cannot tell: a flag can turn a program that looks into one that
 * deletes or runs something.
 */
import { argsOf, hostOf, type Args } from "./shellRead.ts";

/** Why a person may want to look twice. In the order they are said. */
export type Care = "admin" | "sent" | "gone" | "outside" | "computer" | "where" | "unknown";

export type Icon = "run" | "edit" | "delete" | "web" | "install" | "read" | "move";

/** Words of ours, or something the request names: a name as it is, or paths,
 *  which are shown as the place they lead to. */
export type Bit = string | { name: string } | { names: string[]; most?: number } | { paths: string[]; most?: number };

export interface Step {
  title: string;
  /** Reads after "It": "deletes ..". */
  does: Bit[];
  care?: Care[];
  icon?: Icon;
  /** Paths it touches, as written. */
  paths?: string[];
  /** Files it writes over, when they are there. */
  into?: string[];
  /** What is copied or moved, and where to. */
  move?: { from: string[]; to: string };
  /** Only looks. */
  reads?: boolean;
  /** Does nothing but to the files in `paths`. */
  files?: boolean;
  /** Deletes `paths`: folders with all in them, or not. */
  deletes?: "files" | "folders";
  /** Sends what it is handed to these sites. */
  sends?: string[];
  /** Writes over files of the same name, when there are any. */
  mayReplace?: boolean;
  /** Runs what it is handed as a program. */
  runsInput?: boolean;
  /** Speaks of "this project": true only when it is started in it. */
  ofProject?: boolean;
}

const RUN = "run a command";
const base = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;

const unknown = (words: string[]): Step => ({ title: "run a program", does: ["runs the program ", { name: base(words[0]) }], care: ["unknown"] });
const own = (does: Bit[], title = RUN, more: Partial<Step> = {}): Step => ({ title, does, ofProject: true, ...more });
const looks = (does: Bit[], paths: string[] = [], title = "look at files"): Step => ({ title, icon: "read", does, paths, reads: true });
const small = (): Step => ({ title: "run a program", does: ["runs a small program your AI wrote for this, shown below"], care: ["unknown"] });

/** Names a file below where it starts, whatever the folder is. */
const below = (p: string) => !/^(\/|~|[a-z]:)/i.test(p) && !p.split(/[\\/]/).includes("..");
/** A name out of a list of names or versions, not an address or a path. */
const simple = (p: string) => /^@?[\w.-]+(\/[\w.-]+)?(@[\w.^~*-]+|[=<>]=[\w.*]+|\[[\w,-]+\])*$/.test(p) && below(p) && !p.startsWith(".");

/** Values that may stand in front of a command without changing what it is. */
const HARMLESS = /^(NODE_ENV|CI|PORT|HOST|DEBUG|LANG|LC_ALL|TZ|NO_COLOR|FORCE_COLOR|PYTHONUNBUFFERED|PYTHONDONTWRITEBYTECODE|RUST_BACKTRACE|RUST_LOG)=/;
const SHELLS = /^(bash|sh|zsh|dash|ksh|fish|pwsh|powershell|cmd)$/;
const RUNNERS = /^(python[\d.]*|py|node|nodejs|deno|bun|ruby|perl|php|lua|Rscript)$/;
const ADMIN = /^(sudo|doas|pkexec|su|runas|gsudo)$/;

/** Programs that only look, and the flags with which that stays so. */
const LOOK: Record<string, string> = {
  ls: "a A l h t r S R 1 d F G p i s --all --color= --human-readable",
  dir: "", type: "", pwd: "P L", whoami: "", true: "",
  cat: "n b s A e t v E T",
  head: "n: c: q v #", tail: "n: c: q v #",
  wc: "l w c m L",
  grep: "i v n r R l L c o w x h H E F P q s a e: A: B: C: m: # --include: --exclude: --exclude-dir: --color= --ignore-case --line-number --recursive",
  egrep: "i v n r l c o w h A: B: C: m:", fgrep: "i v n r l c o w h A: B: C: m:",
  rg: "i v n l c o w x S s F P U u e: g: t: T: A: B: C: m: --hidden --no-ignore --glob: --type: --max-count: --max-depth: --line-number --ignore-case --files --files-with-matches --no-heading --color:",
  which: "a", file: "b i", stat: "c: f: L", du: "s h a c d: k m --max-depth:", df: "h T i k", tree: "a d f L: I: --dirsfirst",
  sort: "n r u k: t: f h b V", uniq: "c d u i", cut: "d: f: c: b: s", tr: "d s c C", nl: "b:", column: "t s: c:",
  diff: "u r q N y w b B i U: --brief --color=", basename: "", dirname: "", realpath: "",
  date: "u I d: --date:", uname: "a s r m", jq: "r c e s n M S j --raw-output --compact-output --slurp", sleep: "",
};
/** The first word is what to look for, or how, not a file. */
const SOUGHT = /^(grep|egrep|fgrep|rg|jq)$/;
const NO_FILES = /^(date|uname|which|tr|sleep|basename|dirname|whoami|pwd|true)$/;

function look(prog: string, args: string[], words: string[]): Step {
  if (prog === "dir" || prog === "type") args = args.filter((x) => !/^\/[a-z]$/i.test(x));
  const a = argsOf(args, LOOK[prog]);
  if (!a || (prog === "date" && a.names.some((n) => !n.startsWith("+"))) || (prog === "uniq" && a.names.length > 1)) return unknown(words);
  if (NO_FILES.test(prog)) return looks([prog === "pwd" ? "looks at which folder it is in" : prog === "sleep" ? "waits a moment" : "looks something up, changing nothing"]);
  const files = SOUGHT.test(prog) && (prog === "jq" || !a.has("e", "--files")) ? a.names.slice(1) : a.names;
  const shown = files.filter((f) => f !== "-");
  if (shown.length) return looks(["looks at ", { paths: shown }], shown);
  return looks([/^(ls|dir|tree|rg|du)$/.test(prog) ? "looks at what is in this folder" : "looks something up, changing nothing"]);
}

function deletes(paths: string[], folders: boolean): Step | undefined {
  return paths.length ? { title: "delete files", icon: "delete", does: ["deletes ", { paths, most: 8 }], care: ["gone"], paths, files: true, deletes: folders ? "folders" : "files" } : undefined;
}

function installs(packages: string[], everywhere: boolean): Step {
  const more = packages.length > 1;
  const here = packages.filter((p) => /^(\.|\/|~|file:|[a-z]:[\\/])/i.test(p));
  // Out of a folder: nothing is downloaded, and what it holds is run.
  if (here.length) return { title: "install software", icon: "install", does: ["installs ", { paths: here }, ...(here.length < packages.length ? [" and ", { names: packages.filter((p) => !here.includes(p)), most: 8 }] : [])], care: ["unknown"], paths: here };
  return {
    title: "install software",
    icon: "install",
    does: ["downloads ", packages.length ? { names: packages, most: 8 } : "the packages this project lists", " from the internet", everywhere ? ` and installs ${more ? "them" : "it"} on this computer` : packages.length ? ` and adds ${more ? "them" : "it"} to this project` : ""],
    care: everywhere ? ["computer"] : undefined,
    ofProject: !everywhere,
  };
}

// ------------------------------------------------------------------ git

/** Where a git project is sent or taken from: a name it was given, or a site. */
const remote = (r: string | undefined): Bit | undefined => {
  if (r === undefined) return "its online copy";
  const host = hostOf(r);
  return host ? { name: host } : /^[A-Za-z0-9][\w.-]*$/.test(r) ? { name: r } : undefined;
};

function git(args: string[]): Step | undefined {
  if (args[0] === "--no-pager") args = args.slice(1);
  const [sub, ...rest] = args;
  const history = () => looks(["looks at this project's git history"], [], "look at the project's history");
  const as = (known: string): Args | undefined => argsOf(rest, known);
  switch (sub) {
    case "status": return as("s b u= --short --branch --porcelain=") && history();
    case "log": case "show": return as("n: p # --oneline --stat --graph --all --decorate= --since: --author: --pretty: --format: --name-only --name-status --no-color") && history();
    case "diff": return as("w --cached --staged --stat --name-only --name-status --color= --no-color") && history();
    case "blame": return as("L: w") && history();
    case "rev-parse": return as("--show-toplevel --abbrev-ref --short= --verify --is-inside-work-tree") && history();
    case "ls-files": return as("o m c s d --others --modified --cached --exclude-standard") && history();
    case "branch": return as("a r v --list --all --show-current --merged --no-merged")?.names.length === 0 ? history() : undefined;
    case "remote": return as("v")?.names.length === 0 || (rest[0] === "get-url" && rest.length === 2) ? history() : undefined;
    case "tag": return as("")?.names.length === 0 ? history() : undefined;
    case "stash": {
      const a = as("u m: --include-untracked");
      if (rest.length === 1 && rest[0] === "list") return history();
      if (rest.length === 1 && rest[0] === "pop") return own(["puts back the changes that were set aside in git"], "put changes back");
      return a && (!a.names.length || (a.names.length === 1 && a.names[0] === "push")) ? own(["puts changes that are not saved in git aside, so the files go back to how they were"], "set changes aside") : undefined;
    }
    case "checkout": case "switch": {
      const a = as(sub === "checkout" ? "b:" : "c:");
      // `checkout <name>` may also throw away the changes in a file.
      if (sub === "switch" && a && !a.has("c") && a.names.length === 1) return own(["goes to the line of work in git named ", { name: a.names[0] }], "switch to another line of work in git");
      return a?.has("b", "c") && !a.names.length ? own(["starts a separate line of work in git, named ", { name: a.values("b", "c")[0] }], "start a line of work in git") : undefined;
    }
    case "init": return as("q b: --initial-branch:")?.names.length === 0 ? own(["starts a git history for this project, on this computer"]) : undefined;
    case "add": return as("A u v --all --update") && own(["marks changed files to be saved in git"]);
    case "commit": return as("a m: F: q v --all --message: --file: --amend --no-edit --allow-empty") && own(["saves the changes in this project's git history, on this computer"], "save changes in git");
    case "push": {
      const a = as("u f q v d n --dry-run --set-upstream --force --force-with-lease= --tags --all --follow-tags --delete");
      const to = a && remote(a.names[0]);
      if (!a || !to) return undefined;
      if (a.has("n", "--dry-run")) return { title: "publish code", does: ["tries out sending this project's saved changes to ", to, ", and sends nothing"], reads: true, ofProject: true };
      const refs = a.names.slice(1);
      const gone = a.has("d", "--delete") ? refs : refs.filter((r) => r.startsWith(":")).map((r) => r.slice(1));
      if (gone.length) return { title: "delete from the online copy", icon: "web", does: ["deletes ", { names: gone }, " from ", to, gone.length < refs.length ? " and sends this project's saved changes there" : ""], care: ["sent"] };
      const over = a.has("f", "--force", "--force-with-lease") || refs.some((r) => r.startsWith("+"));
      return { title: "publish code", icon: "web", does: ["sends this project's saved changes to ", to, over ? ", writing over what is there" : ""], care: ["sent"], ofProject: true };
    }
    case "pull": case "fetch": {
      const a = as("r q v p --rebase= --no-rebase --ff-only --all --prune --tags --depth:");
      const from = a && remote(a.names[0]);
      return !from ? undefined : { title: "get changes from the internet", icon: "web", does: ["gets the newest changes of this project from ", from], ofProject: true };
    }
    case "clone": {
      const a = as("q v b: --branch: --depth: --single-branch --recursive --recurse-submodules");
      const host = a && hostOf(a.names[0] ?? "");
      return a && host && a.names.length <= 2 ? { title: "download a project", icon: "web", does: ["downloads a project from ", { name: host }, ...(a.names[1] ? [" into ", { paths: [a.names[1]] }] : [])], paths: a.names.slice(1) } : undefined;
    }
    case "rm": {
      const a = as("r f q --cached");
      if (a?.has("--cached")) return a.names.length ? own(["takes ", { names: a.names }, " out of git and leaves the files"]) : undefined;
      return a && deletes(a.names, a.has("r"));
    }
    case "clean": {
      const a = as("f d x X q n --dry-run --force");
      if (!a || a.names.length) return undefined;
      return a.has("n", "--dry-run") ? looks(["lists the files git does not know"]) : own(["deletes the files in this project that git does not know"], "delete files", { icon: "delete", care: ["gone"] });
    }
    case "reset": {
      const a = as("q --hard");
      if (a?.has("--hard") && a.names.length === 1 && a.names[0] !== "HEAD") return own(["puts this project back to ", { name: a.names[0] }, " in its git history, without anything made or saved since"], "throw away changes", { icon: "delete", care: ["gone"] });
      return a?.has("--hard") && a.names.length <= 1 ? own(["throws away changes that were not saved in git"], "throw away changes", { icon: "delete", care: ["gone"] }) : undefined;
    }
    case "restore": {
      const a = as("S W q --staged --worktree");
      if (!a?.names.length) return undefined;
      if (a.has("S", "--staged") && !a.has("W", "--worktree")) return own(["takes ", { names: a.names }, " off the list of changes to save in git"]);
      return own(["puts ", { paths: a.names }, " back as git last saved them, without the changes made since"], "throw away changes", { icon: "delete", care: ["gone"], paths: a.names });
    }
    default: return undefined;
  }
}

// ---------------------------------------------------------- the internet

const onThisComputer = (host: string) => /^(localhost|127(\.\d+){3}|0\.0\.0\.0|\[::1\])$/.test(host);
/** Headers that say nothing of the person's. */
const PLAIN_HEADER = /^(accept|accept-language|accept-encoding|user-agent|content-type|cache-control)\s*:/i;

/** curl and wget. Whatever goes out with the address counts as sending. */
function fetches(prog: string, args: string[]): Step | undefined {
  const a = argsOf(args, prog === "curl"
    ? "s S L f k I v i g # 4 6 O o: X: H: A: m: d: F: T: u: b: G w: --write-out: --silent --show-error --location --fail --insecure --head --compressed --request: --header: --user-agent: --max-time: --connect-timeout: --retry: --output: --remote-name --data: --data-raw: --data-binary: --data-urlencode: --json: --form: --upload-file: --user: --cookie: --get --progress-bar"
    : "q O: c T: t: U: --quiet --no-verbose --output-document: --header: --user-agent: --post-data: --post-file: --body-data: --body-file: --method: --timeout: --tries: --no-check-certificate");
  if (!a?.names.length) return undefined;
  // How to print it may be read from a file, or write one.
  if (a.values("w", "--write-out").some((f) => f.startsWith("@") || f.includes("%output"))) return undefined;
  const found = a.names.map(hostOf);
  if (found.some((h) => !h)) return undefined;
  const sites = [...new Set(found as string[])];
  const files: string[] = [];
  // What is sent may be a file: `@name`, and in a form `field=@name`.
  for (const v of a.values("d", "--data", "--data-binary", "--json")) if (v.startsWith("@")) files.push(v.slice(1));
  for (const v of a.values("--data-urlencode")) if (/^[^=]*@/.test(v)) files.push(v.slice(v.indexOf("@") + 1));
  for (const v of a.values("F", "--form")) {
    const f = /=[@<]([^;,]+)/.exec(v);
    if (f) files.push(f[1]);
    if (/=[@<][^;]*,/.test(v)) return undefined;
  }
  if (prog === "curl") files.push(...a.values("T", "--upload-file"));
  files.push(...a.values("--post-file", "--body-file"));
  const headers = a.values("H", "--header");
  for (const h of headers) if (h.startsWith("@")) files.push(h.slice(1));
  const sends = files.length > 0
    || a.has("d", "--data", "--data-raw", "--data-binary", "--data-urlencode", "--json", "F", "--form", "u", "--user", "b", "--cookie", "--post-data", "--body-data")
    || a.values("X", "--request", "--method").some((m) => !/^(GET|HEAD)$/i.test(m))
    || headers.some((h) => !PLAIN_HEADER.test(h));
  const named = a.values("o", "--output", "O", "--output-document");
  const saved = named.filter((f) => f !== "-" && f !== "/dev/null");
  if (a.has("O", "--remote-name") && prog === "curl" || (prog === "wget" && !named.length)) saved.push(...a.names.map((u) => base(new URL(u).pathname)).filter((f) => f && f !== "/"));
  const keep: Bit[] = saved.length ? [" and saves it as ", { paths: saved }] : [];
  const into = { paths: [...files.filter((f) => f !== "-"), ...saved], into: saved };
  const handed = files.includes("-") || (a.has("d", "--data", "--data-binary") && a.values("d", "--data", "--data-binary").includes("@-"));
  if (sites.every(onThisComputer) && sends) return { title: "send something to a program on this computer", icon: "web", does: ["sends something to a program that runs on this computer, at ", { names: sites }, ...keep], ...into, care: ["unknown"] };
  if (sites.every(onThisComputer)) return { title: "ask a program on this computer", icon: "web", does: ["asks a program that runs on this computer, at ", { names: sites }, ...keep], ...into, files: false };
  if (sends) {
    const sent = files.filter((f) => f !== "-");
    return { title: sent.length ? "send a file" : "send something out", icon: "web", does: ["sends ", sent.length ? { paths: sent } : "what is in the command below", " to ", { names: sites }, ...keep], care: ["sent"], ...into, sends: handed && !sent.length ? sites : undefined };
  }
  if (prog === "wget" && !named.includes("-") || saved.length) return { title: "download a file", icon: "web", does: ["downloads ", a.names.length > 1 ? `${a.names.length} files` : "a file", " from ", { names: sites }, ...keep], ...into };
  return { title: "read a web page", icon: "web", does: ["opens ", a.names.length > 1 ? `${a.names.length} pages` : "one page", " on ", { names: sites }, " and reads it"], reads: true };
}

// ------------------------------------------------------ building and tests

const TEST_FLAG = /^(--(run|watch|watchAll|coverage|verbose|silent|bail|ci|passWithNoTests|runInBand|lf|ff|maxfail|tb|grep|testNamePattern)(=[\w.-]+)?|-[tuivqxsk]|-vv)$/;

/** The project's own tests, for the files named, when they lie below. */
function tests(args: string[], words: string[]): Step {
  const names = args.filter((x) => !x.startsWith("-") && x !== "run");
  if (args.some((x) => x.startsWith("-") && !TEST_FLAG.test(x)) || !names.every(below)) return unknown(words);
  return own(["runs this project's tests"], "run the tests");
}

function checks(prog: string, args: string[], words: string[]): Step {
  const known: Record<string, string> = {
    tsc: "b w p: --noEmit --watch --project: --build --pretty= --skipLibCheck",
    eslint: "--fix --ext: --quiet --max-warnings: --cache",
    prettier: "w c l u --write --check --list-different --ignore-unknown",
    ruff: "--fix --check --select: --ignore:",
    mypy: "--strict --ignore-missing-imports",
  };
  const a = argsOf(args, known[prog]);
  if (!a || ![...a.names, ...a.values("p", "--project")].every(below)) return unknown(words);
  if (prog === "ruff" && !/^(check|format)$/.test(a.names[0] ?? "")) return unknown(words);
  const corrects = a.has("--fix", "--write", "w") && prog !== "tsc" || (prog === "ruff" && a.names[0] === "format" && !a.has("--check"));
  const builds = prog === "tsc" && !a.has("--noEmit");
  return own(["checks this project's code with ", { name: prog }, corrects ? " and changes the files it can correct" : builds ? " and builds it" : ""], corrects ? "correct the code" : "check the code");
}

/** Commands of a project that are what their name says in nearly all of them. */
const USUAL = /^(build|dev|start|test|tests|lint|typecheck|type-check|check|format|preview|watch|coverage)(:[\w-]+)*$/;

function packages(prog: string, args: string[], words: string[]): Step {
  const [sub, ...rest] = args;
  const or = (s: Step | undefined) => s ?? unknown(words);
  if (!sub) return prog === "yarn" ? installs([], false) : unknown(words);
  if (/^(install|i|add|ci)$/.test(sub)) {
    const a = argsOf(rest, "D S E P g f --save-dev --save-exact --save --dev --no-audit --no-fund --silent --legacy-peer-deps --frozen-lockfile --ignore-scripts --global");
    return or(a && installs(a.names, a.has("g", "--global")));
  }
  const own1 = (script: string, more: string[]): Step | undefined => {
    const given = more[0] === "--" ? more.slice(1) : more;
    if (/^tests?$/.test(script)) return tests(given, words);
    if (given.length && USUAL.test(script) && given.every((g) => /^--(fix|write)$/.test(g))) return own(["runs this project's own ", { name: script }, " command, and lets it change the files it can correct"]);
    return !given.length && /^[\w][\w:-]*$/.test(script) ? own(["runs this project's own ", { name: script }, " command"], RUN, USUAL.test(script) ? {} : { care: ["unknown"] }) : undefined;
  };
  if (sub === "test" || sub === "t") return tests(rest[0] === "--" ? rest.slice(1) : rest, words);
  if (sub === "run" && rest[0]) return or(own1(rest[0], rest.slice(1)));
  if (sub === "start") return or(rest.length ? undefined : own(["starts this project"]));
  // These two also take a command of the project by its name alone.
  if ((prog === "yarn" || prog === "pnpm") && USUAL.test(sub)) return or(own1(sub, rest));
  if (sub === "publish") {
    const a = argsOf(rest, "--access: --tag: --dry-run");
    if (!a || a.names.length) return unknown(words);
    return a.has("--dry-run") ? looks(["tries out publishing this project, and sends nothing"]) : { title: "publish code", icon: "web", does: ["publishes this project for everyone to download"], care: ["sent"], ofProject: true };
  }
  if (/^(uninstall|remove|rm)$/.test(sub)) {
    const a = argsOf(rest, "D S --save-dev --save");
    return or(a?.names.length ? own(["takes ", { names: a.names }, " out of this project"], "remove software") : undefined);
  }
  if (/^(ls|list|outdated|view|info|why|--version|-v)$/.test(sub)) return or(argsOf(rest, "a --depth: --json --all --production") && looks(["looks up the software this project uses"], [], "look at software"));
  if (sub === "audit") return or(argsOf(rest, "--json --production --omit:")?.names.length === 0 ? looks(["looks up the software this project uses"], [], "look at software") : undefined);
  return unknown(words);
}

const SYSTEM = /^(brew|apt|apt-get|dnf|pacman|zypper|apk|snap|flatpak|winget|choco|scoop|gem)$/;

// ------------------------------------------------------- texts and finding

const PLACE = String.raw`(?:\d+|\$|/(?:\\.|[^/\\\n])*/)`;
const SED = new RegExp(String.raw`^(?:${PLACE}(?:,${PLACE})?)?\s*(?:[pdq]|s([/|#,@:])(?:\\.|(?!\1)[^\\\n])*\1(?:\\.|(?!\1)[^\\\n])*\1[gIip\d]*)$`);

function sed(args: string[], words: string[]): Step {
  const scripts: string[] = [];
  const names: string[] = [];
  let edits = false;
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (/^-(n|E|r|En|nE)$/.test(a)) continue;
    if (/^(-i(\.\w+)?|--in-place(=\.\w+)?)$/.test(a)) {
      edits = true;
      // A Mac's sed takes an empty word after it.
      if (args[i + 1] === "") i++;
    } else if (a === "-e") scripts.push(args[++i] ?? "");
    else if (a.startsWith("--expression=")) scripts.push(a.slice(13));
    else if (a.startsWith("-")) return unknown(words);
    else names.push(a);
  }
  if (!scripts.length) scripts.push(names.shift() ?? "");
  if (!scripts.every((s) => SED.test(s)) || (edits && !names.length)) return unknown(words);
  if (edits) return { title: "change files", icon: "edit", does: ["changes text in ", { paths: names }], care: ["gone"], paths: names, files: true };
  return looks(names.length ? ["looks at ", { paths: names }] : ["looks at some of the lines"], names);
}

function find(args: string[], words: string[]): Step {
  let i = 0;
  const paths: string[] = [];
  while (i < args.length && !/^[-(!]/.test(args[i])) paths.push(args[i++]);
  if (!paths.length) paths.push(".");
  let gone = false;
  for (; i < args.length; i++) {
    if (args[i] === "-delete") gone = true;
    else if (/^-(name|iname|path|ipath|type|maxdepth|mindepth|mtime|mmin|size|newer)$/.test(args[i])) i++;
    else if (!/^(-not|-o|-or|-a|-and|-print|-print0|-empty|-prune|[!()])$/.test(args[i])) return unknown(words);
  }
  return gone
    ? { title: "delete files", icon: "delete", does: ["deletes every file it finds in ", { paths }], care: ["gone"], paths, files: true }
    : looks(["looks for files"], paths, "look for files");
}

// ------------------------------------------------------------------ all of it

/** What a program that runs programs is given to run. */
function runs(prog: string, args: string[], words: string[]): Step {
  if (args.length === 1 && /^(--version|-v|-V)$/.test(args[0])) return looks(["looks up which version of ", { name: prog }, " is here"], [], RUN);
  const shell = SHELLS.test(prog);
  if (/^py/.test(prog) && args[0] === "-m") {
    const [, module, ...rest] = args;
    if (module === "pytest") return tests(rest, words);
    if (/^pip3?$/.test(module ?? "")) return meaning(["pip", ...rest]);
    if (module === "json.tool" && !rest.length) return looks(["looks something up, changing nothing"]);
    if (module === "venv" && rest.length === 1) return { title: "make a folder", icon: "edit", does: ["makes ", { paths: rest }, ", a place for this project's own Python packages"], paths: rest, files: true };
    return unknown(words);
  }
  if (!args.length || args[0] === "-" || (shell && /^-[ls]$/.test(args[0]))) return { ...small(), runsInput: true };
  if (/^-(c|e|p|pe|ne|lc|ic|ec|r)$/.test(args[0])) return small();
  const file = args.find((a) => !/^-[exuv]+$/.test(a));
  return file && !file.startsWith("-") ? { title: "run a program", does: ["runs the program ", { paths: [file] }], care: ["unknown"], paths: [file] } : unknown(words);
}

/** `text`: a text in the command itself is handed to it. */
export function meaning(words: string[], text = false): Step {
  let w = words;
  while (w.length && HARMLESS.test(w[0])) w = w.slice(1);
  if (!w.length) return { title: RUN, does: ["sets a value for the next command"], reads: true };
  // Another value may change which program it is: `PATH=.. ls`.
  if (/^[A-Za-z_]\w*\+?=/.test(w[0])) {
    const then = w.find((x) => !/^[A-Za-z_]\w*\+?=/.test(x));
    return then ? unknown([then]) : { title: RUN, does: ["sets a value for what comes after"], care: ["unknown"] };
  }
  // A program given by its path is that file, whatever it is called.
  if (/[\\/~]/.test(w[0]) && !/^\/(usr\/(local\/)?)?s?bin\/[\w.+-]+$/.test(w[0])) return { title: "run a program", does: ["runs the program ", { paths: [w[0]] }], care: ["unknown"], paths: [w[0]] };
  const prog = base(w[0]).replace(/\.exe$/i, "");
  const args = w.slice(1);
  const or = (s: Step | undefined) => s ?? unknown(w);

  if (ADMIN.test(prog)) {
    const plain = prog === "sudo" || prog === "doas";
    const at = args.findIndex((a) => !/^-[EHn]$/.test(a));
    const inner = plain && at >= 0 && !args[at].startsWith("-") ? meaning(args.slice(at), text) : unknown(w);
    return { ...inner, reads: false, files: false, care: ["admin", ...(inner.care ?? [])] };
  }
  const message = prog === "git" && args[0] === "commit" && args.some((a, i) => /^(-F|--file)$/.test(a) && args[i + 1] === "-");
  if (text && prog !== "cat" && prog !== "tee" && !message) {
    const ready = (RUNNERS.test(prog) || SHELLS.test(prog)) && !args.some((a) => a !== "-" && !/^-[exus]+$/.test(a));
    return ready ? small() : unknown(w);
  }
  if (Object.keys(LOOK).includes(prog)) return look(prog, args, w);
  switch (prog) {
    case "echo": case "printf": return { title: RUN, does: ["prints a line of text"], reads: true };
    case "set": return args.length && args.every((a) => /^(-[eux]*o?|pipefail)$/.test(a)) ? { title: RUN, does: ["sets how it goes on when something fails"], reads: true } : unknown(w);
    case "[": case "test": {
      const a = prog === "[" ? args.slice(0, -1) : args;
      const fine = (prog === "test" || args[args.length - 1] === "]") && a.length === 2 && /^-[defsrwxnz]$/.test(a[0]);
      return fine ? { title: RUN, does: ["checks whether something is there"], reads: true, paths: /^-[nz]$/.test(a[0]) ? [] : [a[1]] } : unknown(w);
    }
    case "ps": return args.every((a) => /^-?[a-zA-Z]+$/.test(a)) ? looks(["looks at which programs are running"]) : unknown(w);
    case "lsof": return args.every((a) => /^(-[itnP]+(:\d+)?|:\d+)$/.test(a)) ? looks(["looks at which programs are running"]) : unknown(w);
    case "chmod": return args.length > 1 && /^[ugoa]*\+x$/.test(args[0]) && !args.slice(1).some((a) => a.startsWith("-")) ? { title: "change what may run", does: ["lets ", { paths: args.slice(1) }, " be run as a program"], paths: args.slice(1), files: true } : unknown(w);
    case "sed": return sed(args, w);
    case "find": return find(args, w);
    case "tee": {
      const a = argsOf(args, "a");
      return or(a?.names.length ? { title: "write a file", icon: "edit", does: ["writes ", { paths: a.names }], paths: a.names, into: a.has("a") ? [] : a.names, files: true } : undefined);
    }
    case "mkdir": {
      const a = argsOf(args, "p v");
      return or(a?.names.length ? { title: "make a folder", icon: "edit", does: [a.names.length > 1 ? "makes the folders " : "makes the folder ", { paths: a.names }], paths: a.names, files: true } : undefined);
    }
    case "touch": {
      const a = argsOf(args, "a c m");
      return or(a?.names.length ? { title: "make a file", icon: "edit", does: ["makes ", { paths: a.names }, " if it is not there yet"], paths: a.names, files: true } : undefined);
    }
    case "cp": case "mv": case "copy": case "move": {
      const copy = prog[0] === "c";
      const a = argsOf(args.filter((x) => !/^\/[a-z]$/i.test(x) || !/^(copy|move)$/.test(prog)), copy ? "r R a f n p v u" : "f n v u");
      if (!a || a.names.length < 2) return unknown(w);
      const from = a.names.slice(0, -1);
      const to = a.names[a.names.length - 1];
      return { title: copy ? "copy files" : "move files", icon: "move", does: [copy ? "copies " : "moves ", { paths: from }, " to ", { paths: [to] }], paths: a.names, move: a.has("n") ? undefined : { from, to }, files: true };
    }
    case "rm": {
      const a = argsOf(args, "r R f v d --recursive --force --verbose");
      return or(a && deletes(a.names, a.has("r", "R", "--recursive")));
    }
    case "unlink": return or(args.length === 1 && !args[0].startsWith("-") ? deletes(args, false) : undefined);
    case "rmdir": {
      const a = argsOf(args, "p v");
      return or(a?.names.length && !a.names.some((n) => /^\/[a-z]$/i.test(n)) ? { title: "delete a folder", icon: "delete", does: ["deletes ", { paths: a.names }, " if nothing is in it"], paths: a.names, files: true } : undefined);
    }
    case "trash": case "trash-put": return or(args.length && !args.some((a) => a.startsWith("-")) ? { title: "delete files", icon: "delete", does: ["puts ", { paths: args }, " in the trash"], paths: args, files: true } : undefined);
    case "git": return or(git(args));
    case "curl": case "wget": return or(fetches(prog, args));
    case "npm": case "pnpm": case "yarn": return packages(prog, args, w);
    case "bun": return /^(install|i|add|test|remove|run)$/.test(args[0] ?? "") ? packages(prog, args, w) : runs(prog, args, w);
    case "npx": case "pnpx": case "bunx": case "uvx": case "pipx":
      if (/^(tsc|eslint|prettier)$/.test(args[0] ?? "")) return checks(args[0], args.slice(1), w);
      if (/^(jest|vitest|mocha)$/.test(args[0] ?? "")) return tests(args.slice(1), w);
      return args[0] && simple(args[0]) ? { title: "run a program", icon: "install", does: ["runs ", { name: args[0] }, ", downloading it first if it is not here"], care: ["unknown"] } : unknown(w);
    case "pip": case "pip3": {
      const a = args[0] === "install" ? argsOf(args.slice(1), "r: q U --upgrade --quiet --user --requirement:") : undefined;
      if (!a) return /^(list|show|freeze|--version)$/.test(args[0] ?? "") && args.every((x) => !x.startsWith("-") || x === "--version") ? looks(["looks up the Python packages on this computer"], [], "look at software") : unknown(w);
      const lists = a.values("r", "--requirement");
      if (!lists.length) return or(a.names.length ? installs(a.names, true) : undefined);
      const all = installs(a.names, true);
      return { ...all, does: ["downloads the packages listed in ", { paths: lists }, ...(a.names.length ? [" and ", { names: a.names }] : []), " from the internet and installs them on this computer"], paths: lists };
    }
    case "cargo": {
      const [sub, ...rest] = args;
      const a = argsOf(rest, "q v r D p: --release --lib --all --workspace --all-targets --all-features --no-run --locked --dev --package: --features: --test: --bin: --example:");
      if (!a) return unknown(w);
      if (sub === "test") return own(["runs this project's tests"], "run the tests");
      if (/^(check|clippy)$/.test(sub ?? "") && !a.names.length) return own(["checks this project's code"], "check the code");
      if (sub === "build" && !a.names.length) return own(["builds this project"], "build the project");
      if (sub === "fmt" && !rest.length) return own(["tidies this project's code"], "tidy the code");
      if (sub === "run" && !a.names.length) return own(["builds and starts this project"]);
      if ((sub === "add" || sub === "install") && a.names.length) return installs(a.names, sub === "install");
      return unknown(w);
    }
    case "go": {
      const [sub, ...rest] = args;
      const names = rest.filter((r) => !r.startsWith("-"));
      if (rest.some((r) => r.startsWith("-") && !/^-(v|race|short|cover|count=\d+)$/.test(r))) return unknown(w);
      const here = names.every((n) => /^\.(\/|$)/.test(n) && below(n));
      if (/^(test|vet|build|fmt)$/.test(sub ?? "") && here) return own([sub === "test" ? "runs this project's tests" : sub === "vet" ? "checks this project's code" : sub === "fmt" ? "tidies this project's code" : "builds this project"], sub === "test" ? "run the tests" : sub === "build" ? "build the project" : "check the code");
      if (sub === "run" && here && names.length) return own(["builds and starts this project"]);
      if ((sub === "get" || sub === "install") && names.length && names.every(below)) return installs(names, sub === "install");
      return unknown(w);
    }
    case "pytest": case "jest": case "vitest": case "mocha": return tests(args, w);
    case "tsc": case "eslint": case "ruff": case "mypy": case "prettier": return checks(prog, args, w);
  }
  if (SYSTEM.test(prog)) {
    const a = argsOf(args, "y q --yes --quiet --no-install-recommends --cask --classic");
    return or(a && /^(install|add)$/.test(a.names[0] ?? "") && a.names.length > 1 ? installs(a.names.slice(1), true) : undefined);
  }
  return RUNNERS.test(prog) || SHELLS.test(prog) ? runs(prog, args, w) : unknown(w);
}

/** After one of these it is not known in which folder the next step works. */
export const movesAway = (words: string[]): boolean => words.some((x) => /^(cd|pushd|popd|source|\.|eval|builtin|command|exec|export|alias|env)$/.test(x));
export const asksForAdmin = (words: string[]): boolean => words.some((x) => ADMIN.test(base(x)));
