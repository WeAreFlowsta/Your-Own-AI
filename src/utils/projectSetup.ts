/** What a person chose for one project. What follows them to their other
 *  devices is kept sealed in their own records, one record per choice; the
 *  permission level stays on this computer (`agentPermissions.ts`). The
 *  keeping is in `src-tauri/src/project_setup.rs`. */
import { invoke } from "@tauri-apps/api/core";
import type { AskChoice } from "./projectAsks.ts";

/** "Check the work". No command: the one found in the folder. */
export interface CheckChoice {
  on: boolean;
  command?: string;
}

/** "Work on a copy", for conversations that begin from now on. */
export interface CopyChoice {
  on: boolean;
}

export interface ProjectSetup {
  id: string;
  name: string;
  git: boolean;
  choices: { check?: CheckChoice; ask?: AskChoice; copy?: CopyChoice };
  level: string | null;
  /** The check the app finds in the folder by itself. */
  check_found: string | null;
  /** The person agreed, on this computer, that it runs. */
  check_agreed: boolean;
  /** Why no copy of it can be made to work on, when that is so. */
  copy_why_not: string | null;
}

/** `fresh` also asks the records for what another device saved. */
export const readProjectSetup = (folder: string, fresh = false) => invoke<ProjectSetup>("project_setup", { folder, fresh });

/** False: saved, but the open session could not be told. */
export const saveProjectChoice = (project: string, choice: keyof ProjectSetup["choices"], value: unknown, folder: string) =>
  invoke<boolean>("set_project_choice", { project, choice, value: value ?? null, folder });

/** The project's choices once this one is saved. Turning on the check that
 *  was found is the yes to it. */
export function withChoice(s: ProjectSetup, what: keyof ProjectSetup["choices"], value: CheckChoice | AskChoice | CopyChoice): ProjectSetup {
  const check = value as CheckChoice;
  const yes = what === "check" && check.on && !check.command && !!s.check_found;
  return { ...s, check_agreed: s.check_agreed || yes, choices: { ...s.choices, [what]: value } };
}

export interface CheckShown {
  /** A folder of documents has nothing to check: no row. */
  applies: boolean;
  on: boolean;
  command: string;
}

export function checkShown(s: ProjectSetup): CheckShown {
  const chosen = s.choices.check;
  // The one found in the folder runs once the person said so here.
  const may = !!chosen?.command || !s.check_found || s.check_agreed;
  return {
    applies: s.git || !!s.check_found || !!chosen,
    on: may && (chosen ? chosen.on : !!s.check_found),
    command: chosen?.command ?? s.check_found ?? "",
  };
}

/** What to keep when the switch or the command is changed: the command
 *  only when it is the person's own, so a project that changes its scripts
 *  is still followed. */
export function checkChosen(s: ProjectSetup, on: boolean, command: string): CheckChoice {
  const own = command.trim();
  return own && own !== s.check_found ? { on, command: own } : { on };
}
