/** The two lists under a project's permission level: what the person always
 *  wants to be asked about, and what they allowed for good
 *  (`src-tauri/src/project_asks.rs`). The switches and the commands each
 *  covers are in `askFamilies.json`, read by both. */
import { invoke } from "@tauri-apps/api/core";
import families from "./askFamilies.json" with { type: "json" };
import { PROGRAMS } from "./alwaysLabel.ts";

export type AskFamily = keyof typeof families;

/** Kept as read: a newer version's switches survive this one. */
export type AskChoice = Partial<Record<AskFamily, boolean>> & { commands?: string[] };

export const ASK_FAMILIES = Object.keys(families) as AskFamily[];
export const askFamily = (id: AskFamily) => families[id];

const tidy = (command: string) => command.trim().split(/\s+/).join(" ");

export const ownCommands = (choice: AskChoice | undefined): string[] => choice?.commands ?? [];

export const anythingListed = (choice: AskChoice | undefined): boolean => ASK_FAMILIES.some((f) => choice?.[f]) || ownCommands(choice).length > 0;

function withCommands(choice: AskChoice, commands: string[]): AskChoice {
  const { commands: _was, ...rest } = choice;
  return commands.length ? { ...rest, commands } : rest;
}

export function withFamily(choice: AskChoice | undefined, id: AskFamily, on: boolean): AskChoice {
  const { [id]: _was, ...rest } = choice ?? {};
  return on ? { ...rest, [id]: true } : rest;
}

/** A command added by hand. One a switch covers turns that switch on. */
export function withCommand(choice: AskChoice | undefined, command: string): AskChoice {
  const c = tidy(command);
  if (!c) return choice ?? {};
  const covered = ASK_FAMILIES.find((id) => families[id].commands.includes(c));
  if (covered) return withFamily(choice, covered, true);
  return withCommands(choice ?? {}, [...new Set([...ownCommands(choice), c])].sort());
}

export const withoutCommand = (choice: AskChoice | undefined, command: string): AskChoice =>
  withCommands(choice ?? {}, ownCommands(choice).filter((c) => c !== command));

/** What the request card says when one of the switches is about this command. */
export function wantsTo(command: string | undefined, entry?: string): string | undefined {
  if (!command) return undefined;
  const parts = command.split(/&&|[;|\n]/).map((p) => tidy(p));
  const found = ASK_FAMILIES.find((id) => families[id].commands.some((c) => c === entry || parts.some((p) => p === c || p.startsWith(`${c} `))));
  return found && families[found].wants;
}

/** One thing allowed for good. */
export interface Kept {
  kind: "command" | "pattern" | "site" | "tool" | "addon" | "download" | (string & {});
  value: string;
}

export interface Allowed {
  /** The helper on this computer can list, take back and always ask. */
  supported: boolean;
  allowed: Kept[];
  /** Refused for good, which a request card could do before 0.9.9. */
  refused: Kept[];
}

const readable = (name: string) => name.replace(/_/g, " ").trim();

/** In plain words, with the technical name beside it. A command speaks for itself. */
export function keptShown({ kind, value }: Kept): { what: string; tech: string } {
  switch (kind) {
    case "download":
      return { what: `Downloads from ${value}`, tech: "" };
    case "site":
      return { what: `Reading ${value}`, tech: "" };
    case "addon":
      return { what: `Everything ${readable(value)} can do`, tech: "" };
    case "tool": {
      const [addon, tool] = value.split(/__(.+)/);
      return tool ? { what: `${readable(addon)}: ${readable(tool)}`, tech: "" } : { what: readable(value), tech: "" };
    }
    default: {
      const program = /^(\S+)(?: -)?$/.exec(value)?.[1];
      const scripts = program && PROGRAMS.find(([re]) => re.test(program))?.[1];
      return scripts ? { what: `All ${scripts}`, tech: value } : { what: "", tech: value };
    }
  }
}

export const readAllowed = (binary: string, folder: string) => invoke<Allowed>("project_allowed", { binary, folder });
export const askAgain = (binary: string, folder: string, kept: Kept) => invoke<Allowed>("project_ask_again", { binary, folder, kept });

// ── "Next time" on a request card ──

export type NextTime = "follow" | "ask" | "always";

export interface NextTimeOption {
  id: NextTime;
  label: string;
  /** On the closed menu. */
  short: string;
}

/** What a person can choose for the next time. `always`: the words of what
 *  would be allowed for good, when that is on offer (`alwaysLabel.ts`).
 *  `listable`: a command in a project. `listed`: it asked because it is on
 *  the "Always ask me before" list. */
export function nextTimeOptions(p: { always?: string; listable: boolean; listed: boolean }): { options: NextTimeOption[]; now: NextTime } {
  const options: NextTimeOption[] = [{ id: "follow", label: "Follow my permissions setting", short: "Follow my permissions setting" }];
  if (p.listable) options.push({ id: "ask", label: "Always ask me, even with Everything", short: "Always ask me" });
  if (p.always && !p.listed) options.push({ id: "always", label: p.always, short: p.always });
  return { options, now: p.listed ? "ask" : "follow" };
}
