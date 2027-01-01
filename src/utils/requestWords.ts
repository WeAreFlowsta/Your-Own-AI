/**
 * What a permission request will do, in plain words.
 *
 * Worked out here from the request itself: never from what the AI says about
 * it, and never by a model. The reading is strict (shellRead.ts takes a
 * command apart, commandMeaning.ts knows the programs). A command, or a part
 * of one, that is not understood is said to be so, and no sentence reassures
 * about a command that was only partly read.
 *
 * Names out of the request (files, sites, packages) are parts of their own,
 * shown in bold and cleaned (`name`), so a name cannot pass as our sentence.
 * A file is named by the place it leads to, not by how the way is written.
 */
import { asksForAdmin, meaning, movesAway, type Bit, type Care, type Icon, type Step } from "./commandMeaning.ts";
import { HIDDEN, hostOf, stepsOf } from "./shellRead.ts";

export { hostOf, stepsOf };

export type Part = string | { name: string };

export interface Said {
  title: string;
  does: Part[];
  warn?: string;
  /** What kind of thing it is, for the picture beside the title. */
  icon: Icon;
  /** All of it was understood: the sentence can stand for the request. */
  read: boolean;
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

/** Cut in the middle: where a path ends says as much as where it begins. */
export function name(text: string): { name: string } {
  const t = text.replace(HIDDEN, "").replace(/\s+/g, " ").trim();
  return { name: t.length > MAX_NAME ? `${t.slice(0, 29).trimEnd()}…${t.slice(-(MAX_NAME - 30)).trimStart()}` : t };
}

/** The exact request, with what would not show made visible. */
export const visible = (text: string): string => text.replace(HIDDEN, (c) => (c === "\n" || c === "\t" || c === "\ufe0f" ? c : `⟨U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}⟩`));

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

// ---------------------------------------------------------------- where it is

const slashes = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "") || "/";
const absolute = (p: string) => p !== "" && /^(~|\/|[a-z]:)/i.test(slashes(p));

/** A path as the person knows it, and whether it lies in the project. Not
 *  known where it starts from = not said to be inside. */
export function placed(path: string, at: Place, from: string | undefined = ""): { shown: string; outside: boolean } {
  // Out of a folder that is not in the project.
  if (from && absolute(from) && !absolute(path)) return placed(`${from}/${path}`, at);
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
  } else if (p.startsWith("~")) return { shown: p, outside: true };
  else if (p.startsWith("/") || /^[a-z]:/i.test(p)) whole = tidy(p);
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

// ------------------------------------------------------------- saying it

const beyond = (at: Place) => `outside ${at.copy ? "the copy your AI works in" : "this project"}`;
const ADMIN = "It runs with administrator rights, so it can change anything on this computer.";
const CANNOT = "We can't tell from here what it changes.";

const first = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** Long lists of steps end in how many more there are. What a person may want
 *  to look at twice is never among those. */
function joined(steps: { does: Part[]; care: boolean }[]): Part[] {
  const room = Math.max(0, MAX_STEPS - 1 - steps.filter((s) => s.care).length);
  let plain = 0;
  const shown = steps.length > MAX_STEPS ? steps.filter((s) => s.care || plain++ < room) : steps;
  const more = steps.length - shown.length;
  const out: Part[] = [];
  shown.forEach((p, i) => {
    if (i) out.push(i === shown.length - 1 && !more ? (shown.length > 2 ? ", and " : " and ") : ", ");
    out.push(...p.does);
  });
  if (more) out.push(`, and does ${more} more thing${more === 1 ? "" : "s"}`);
  return out;
}

function sentence(parts: Part[]): Part[] {
  const out = [...parts];
  if (typeof out[0] === "string") out[0] = first(out[0]);
  out.push(".");
  return out;
}

/** One line with all there is to think about, the gravest first. */
function warning(care: Set<Care>, outside: string[], at: Place): string | undefined {
  if (care.has("admin")) return ADMIN;
  if (care.size === 1 && care.has("unknown")) return CANNOT;
  const say: string[] = [];
  if (care.has("sent")) say.push("once sent, it can't be taken back");
  if (care.has("gone")) say.push(care.has("sent") ? "Undo can't bring back what is gone" : "Undo can't bring it back");
  if (care.has("outside")) {
    const all = [...new Set(outside)].map((o) => name(o).name);
    say.push(`${all[0]}${all.length === 2 ? ` and ${all[1]}` : all.length > 2 ? ` and ${all.length - 1} other places` : ""} ${all.length > 1 ? "are" : "is"} ${beyond(at)}`);
  }
  if (care.has("computer")) say.push("it is installed on the whole computer, not only in this project");
  if (care.has("where")) say.push("we can't tell in which folder it does this");
  if (care.has("unknown")) say.push("we can't tell what the rest does");
  if (!say.length) return undefined;
  // A name keeps its first letter as it is.
  const opens = care.has("sent") || care.has("gone") || !care.has("outside") ? first(say[0]) : say[0];
  const rest = say.slice(1);
  return `${opens}${rest.length > 1 ? `, ${rest.slice(0, -1).join(", ")}, and ${rest[rest.length - 1]}` : rest.length ? `, and ${rest[0]}` : ""}.`;
}

/** A command that is not read at all: no guess, and the title it may still
 *  have from the "Always ask me before" switches (`wants`). */
function unread(command: string, wants?: string): Said {
  const program = /^\s*(?:cd\s+\S+\s*&&\s*)?(python[\d.]*|node|bash|sh|ruby|perl)\s+(-\s*<<|<<|-[ce]\s)/.test(command);
  return {
    title: wants ?? (program ? "Your AI wants to run a program" : "Your AI wants to run a command"),
    does: [program ? "Runs a small program your AI wrote for this, shown below." : "Runs the command below."],
    warn: /\b(sudo|doas|pkexec|runas|gsudo)\b/.test(command) ? ADMIN : CANNOT,
    icon: "run",
    read: false,
  };
}

const pattern = (p: string) => /[*?[]/.test(p);
const last = (p: string) => slashes(p).split("/").pop()!;

export function sayCommand(command: string, at: Place = {}, wants?: string): Said {
  const pieces = command.length > 20_000 ? undefined : stepsOf(command, /^[a-z]:/i.test(at.folder ?? ""));
  if (!pieces) return unread(command, wants);

  const care = new Set<Care>();
  const outside: string[] = [];
  const told: { does: Part[]; care: boolean; step: Step }[] = [];
  // Where a relative name starts from: a folder in the project, the whole way
  // to one outside it, or not known.
  let from: string | undefined = "";
  // That the last `cd` worked is certain, and not only while `&&` goes on.
  let moved = true;
  let sure = true;
  const made = new Set<string>();
  // Something was copied or moved: a place may now be another than was looked at.
  let changed = false;
  // Every place it names was looked at, and is where the AI works.
  let stays = true;
  // What goes through a pipe: the files it came from, or the page.
  let files: string[] = [];
  let page: Step | undefined;
  let handed = false;

  const look = (p: string) => (absolute(p) ? at.look?.(p) : from === undefined ? undefined : at.look?.(from ? `${from}/${p}` : p));
  const away = (p: string, deleted = false) => {
    const is = look(p);
    // Not known where it is: that is said by itself ("where").
    if (from === undefined && !absolute(p)) return false;
    // A link that is deleted is only the link.
    return placed(p, at, from).outside || (!!is?.outside && !(is.link && deleted));
  };
  const said = (bits: Bit[], deleted = false): Part[] =>
    bits.flatMap((b): Part[] => {
      if (typeof b === "string") return [b];
      if ("name" in b) return [name(b.name)];
      if ("names" in b) return list(b.names, b.most);
      // What lies outside is named first, so it is not among "2 more".
      const far = b.paths.filter((p) => away(p, deleted));
      return list([...far, ...b.paths.filter((p) => !far.includes(p))].map((p) => placed(p, at, from).shown), b.most);
    });
  const overwrites = (p: string) => {
    const is = look(p);
    return !!is?.there && !is.folder;
  };

  for (const piece of pieces) {
    if (!handed) {
      files = [];
      page = undefined;
    }
    const before = handed;
    handed = piece.piped;
    // A `cd` that may not have happened holds only as far as `&&` goes on.
    if (piece.after !== "&&" && !before) {
      if (!moved) from = undefined;
      sure = piece.after !== "||";
    }
    if (piece.words[0] === "cd" && !piece.writes.length && !piece.text) {
      const to = piece.words.length === 1 ? "~" : piece.words[1];
      if (piece.words.length > 2 || to.startsWith("-") || pattern(to)) {
        care.add("unknown");
        from = undefined;
        continue;
      }
      const place = placed(to, at, from);
      const is = look(to);
      moved = sure && ((!!is?.there && is.folder) || made.has(place.shown));
      sure = moved;
      if (from === undefined && !absolute(to)) {
        care.add("where");
        continue;
      }
      const out = away(to);
      if (out) {
        care.add("outside");
        outside.push(place.shown);
        stays = false;
      }
      from = out ? (absolute(to) ? to : `${from ? `${from}/` : ""}${to}`) : place.shown === "this project" ? "" : place.shown;
      // `..` out of the project: the whole way.
      if (out && !absolute(from)) from = at.folder ? `${slashes(at.folder)}/${from}` : undefined;
      continue;
    }
    // What follows it with `&&` runs only if this worked, a `cd` too.
    sure = false;

    let step: Step = piece.words.length ? meaning(piece.words, piece.text) : { title: "change a file", does: ["empties ", { paths: piece.writes.map((w) => w.path) }], files: true };
    if (step.care?.includes("unknown")) {
      if (asksForAdmin(piece.words)) step = { ...step, care: ["admin", ...step.care] };
      if (movesAway(piece.words)) from = undefined;
    }
    // "This project" is only said where the project is.
    if (step.ofProject && (from === undefined || absolute(from))) step = { ...step, care: [...(step.care ?? []), "unknown"] };

    if (before && step.runsInput) {
      const site = page?.does.find((b): b is { names: string[] } => typeof b !== "string" && "names" in b);
      if (page) {
        const shown = told.findIndex((t) => t.step === page);
        if (shown >= 0) told.splice(shown, 1);
        step = { title: "run a downloaded program", icon: "web", does: ["downloads a program from ", site ?? "the internet", " and runs it right away"], care: step.care };
      } else step = { ...step, does: files.length ? ["runs what is in ", { paths: files }, " as a program"] : ["runs what comes before it as a program"] };
    } else if (piece.input !== undefined) {
      if (step.runsInput) step = { ...step, does: ["runs what is in ", { paths: [piece.input] }, " as a program"] };
      else if (step.sends) files = [piece.input];
      else if (step.reads && !step.paths?.length) step = { ...step, title: "look at files", icon: "read", does: ["looks at ", { paths: [piece.input] }] };
      step.paths = [...(step.paths ?? []), piece.input];
    }
    // Sent out: what an earlier step read is what goes.
    const passes = step.sends && (before || piece.input !== undefined);
    const passed = passes ? files : [];
    if (passes && !files.length) step = { ...step, does: ["sends what the step before it gives to ", { names: step.sends! }] };

    const writes = piece.writes.map((w) => w.path);
    for (const p of [...(step.paths ?? []), ...writes]) {
      const shown = placed(p, at, from).shown;
      if (!look(p)) stays = false;
      if (from === undefined && !absolute(p)) {
        care.add("where");
        stays = false;
      }
      // What lies there is run by git itself, later.
      if ((writes.includes(p) || (!step.reads && !step.deletes)) && /(^|\/)(\.git|\.husky)(\/|$)/.test(shown)) care.add("unknown");
      if (!away(p, !!step.deletes)) continue;
      stays = false;
      // The folder for passing things is nobody's.
      if (/^\/(tmp|dev\/null)(\/|$)/.test(shown)) continue;
      care.add("outside");
      outside.push(shown);
    }
    for (const c of step.care ?? []) care.add(c);
    if (step.files && !step.reads && changed) stays = false;
    if (step.move) changed = true;
    if (step.title === "make a folder" && !step.care) for (const p of step.paths ?? []) made.add(placed(p, at, from).shown);

    let does = passed.length ? said(["sends ", { paths: passed }, " to ", { names: step.sends! }]) : said(step.does, !!step.deletes);
    let reads = step.reads;
    let title = step.title;
    let icon = step.icon;

    if (step.deletes && step.paths?.length === 1) {
      const p = step.paths[0];
      const c = look(p);
      const shown = placed(p, at, from).shown;
      const it = name(shown);
      const whole = shown === "this project" || shown === "your home folder";
      if (whole) does = [`deletes everything in ${shown}`];
      else if (c?.folder) does = ["deletes the folder ", it, c.more ? " and everything in it" : c.files === 0 ? ", which holds no files" : c.files === 1 ? " and the one file in it" : ` and the ${c.files.toLocaleString("en-US")} files in it`];
      else if (c?.link) does = ["deletes the link ", it, ", not what it leads to"];
      else if (!c && step.deletes === "folders" && !pattern(p)) does = ["deletes the folder ", it];
    }

    let over = (step.into ?? []).some(overwrites);
    if (step.move) {
      const { from: what, to } = step.move;
      // Both are asked, so the disk is looked at for both.
      const folder = look(to)?.folder;
      const inside = what.map((w) => overwrites(`${to.replace(/[\\/]+$/, "")}/${last(w)}`));
      over = folder ? inside.some(Boolean) : overwrites(to);
      if (folder && over) does.push(", over what has the same name there");
      else if (folder && what.some((w) => pattern(w) || /[\\/]\.?$/.test(w) || look(w)?.folder)) does.push(", over any files of the same name there");
    }
    if (over) {
      care.add("gone");
      if (!step.move || !look(step.move.to)?.folder) does.push(", over what is in it now");
    }
    if (piece.writes.length) {
      // `echo .. > file`: the file is the news, not the line that is printed.
      const wrote = said(["writes ", { paths: writes }]);
      if (piece.writes.some((w) => !w.more && overwrites(w.path))) {
        over = true;
        care.add("gone");
        wrote.push(", over what is in it now");
      }
      if (!piece.words.length) does = piece.writes.every((w) => w.more) ? said(["makes ", { paths: writes }, " if it is not there yet"]) : wrote;
      else if (reads && icon !== "web") {
        does = wrote;
        title = "write a file";
        icon = "edit";
        reads = false;
        step = { ...step, files: true };
      } else does = [...does, " and ", ...wrote];
    }

    if (icon === "web" && !page) page = step;
    if (step.paths?.length && reads) files = [...files, ...step.paths];
    told.push({ does, care: over || !!step.care?.length || (step.paths ?? []).some((p) => away(p, !!step.deletes)) || writes.some((p) => away(p)), step: Object.assign(step, { title, icon, reads }) });
  }

  // Looking around before the real work is not worth a word. A page is: an
  // address can carry something out.
  const counts = told.filter((t) => !t.step.reads || t.step.icon === "web");
  const telling = counts.length ? counts : told.slice(0, 1);
  if (!telling.length) return { title: wants ?? "Your AI wants to run a command", does: ["Goes to another folder and does nothing there."], warn: warning(care, outside, at), icon: "read", read: !care.has("unknown") };
  // In a copy nothing of the person's own is gone, when all of it stays there.
  const onlyCopy = !!at.copy && care.has("gone") && care.size === 1 && stays && told.every((t) => t.step.reads || t.step.files);
  if (onlyCopy) care.delete("gone");
  const does = sentence(joined(telling));
  if (onlyCopy) does.push(" That is in the copy: your own files stay as they are.");
  const one = telling[0].step;
  return {
    title: telling.length > 1 && new Set(telling.map((t) => t.step.title)).size > 1 ? "Your AI wants to do several things" : telling.length === 1 && wants && !one.icon ? wants : `Your AI wants to ${one.title}`,
    does,
    warn: warning(care, outside, at),
    icon: telling.length > 1 ? "run" : one.icon ?? "run",
    read: !care.has("unknown"),
  };
}

/** The paths a command names, as `look` is asked for them. */
export function pathsOf(command: string, at: Place = {}): string[] {
  const asked = new Set<string>();
  sayCommand(command, { ...at, look: (p) => (asked.add(p), { there: true, folder: true, files: 0 }) });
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
  return { title: isNew ? "Your AI wants to make a file" : "Your AI wants to change a file", does, warn: outside ? `${name(where!.shown).name} is ${beyond(at)}.` : undefined, icon: "edit", read: true };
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
  const t = text.replace(HIDDEN, " ").replace(/[“”„‟«»"＂″‴‶‷〝〞〟❝❞˝ˮ]/g, "'").replace(/\s+/g, " ").trim();
  return t ? (t.length > 240 ? `${t.slice(0, 239).trimEnd()}…` : t) : undefined;
}

/** The sentence as text, for the one-line receipt and the tests. */
export const asText = (parts: Part[]): string => parts.map((p) => (typeof p === "string" ? p : p.name)).join("");
