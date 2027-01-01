/**
 * Project instructions: the file that tells an AI how to work in a folder
 * (AGENTS.md, or the name another tool gave it), one instruction at a
 * time. The app's core reads and writes the file
 * (`src-tauri/src/project_instructions.rs`); places are bytes in the text
 * that has `fingerprint`, and are only ever handed back to it.
 */
import { invoke } from "@tauri-apps/api/core";
import { leafName } from "./projectOverview";

export interface InstructionPiece {
  kind: "item" | "text" | "code";
  text: string;
  start: number;
  end: number;
}

export interface InstructionGroup {
  heading: string;
  at: number;
  pieces: InstructionPiece[];
}

export interface InstructionFile {
  path: string;
  name: string;
  /** `project`: in this project. `computer`: the person's own, for every project. */
  scope: "project" | "computer";
  main: boolean;
  editable: boolean;
  ignored: boolean;
  count: number;
}

export interface OpenedInstructions {
  path: string;
  name: string;
  editable: boolean;
  ignored: boolean;
  fingerprint: string;
  text: string;
  groups: InstructionGroup[];
  count: number;
}

export interface Instructions {
  files: InstructionFile[];
  open: OpenedInstructions;
}

export type InstructionChange =
  | { do: "edit"; start: number; end: number; text: string }
  | { do: "delete"; start: number; end: number }
  | { do: "add"; at: number; text: string }
  | { do: "whole"; text: string };

export interface InstructionsSaved {
  /** False when the file had changed since it was read: nothing was written. */
  saved: boolean;
  before: string;
  now: Instructions;
}

export const readInstructions = (folder: string, path?: string) => invoke<Instructions>("project_instructions", { folder, path: path ?? null });

export const changeInstructions = (folder: string, open: Pick<OpenedInstructions, "path" | "fingerprint">, change: InstructionChange) =>
  invoke<InstructionsSaved>("change_project_instructions", { folder, path: open.path, seen: open.fingerprint, change });

const KEY = "project-page-folder";
/** Another project was chosen for the page that is open. */
export const PROJECT_PAGE_EVENT = "yoai-project-page";

/** The project its pages are about: the one chosen on the way in, which
 *  need not be the open one. */
export function projectPageFolder(): string | null {
  try {
    return sessionStorage.getItem(KEY) || null;
  } catch {
    return null;
  }
}

export function choosePageProject(folder: string): void {
  try {
    sessionStorage.setItem(KEY, folder);
  } catch {
    /* the page falls back to the open project */
  }
  window.dispatchEvent(new CustomEvent(PROJECT_PAGE_EVENT));
}

export const projectName = (folder: string) => leafName(folder);

/** "9 instructions", "1 instruction". */
export const instructionCount = (n: number) => `${n} instruction${n === 1 ? "" : "s"}`;

/** A project's instructions in one line: the file and how many it holds. */
export function instructionsLine(i: Instructions): string {
  const main = i.files.find((f) => f.main);
  return main && main.count > 0 ? `${main.name} · ${instructionCount(main.count)}` : "Nothing written yet";
}

/** The groups worth showing: a heading with nothing under it only when it
 *  is not the file's title standing over the rest. */
export function groupsToShow(groups: InstructionGroup[]): InstructionGroup[] {
  return groups.filter((g, i) => g.pieces.length > 0 || i > 0 || groups.length === 1);
}

/** Where words being written go after the file changed underneath: the
 *  instruction they were for, if it is still there, else a new one. */
export function draftHome(groups: InstructionGroup[], heading: string, was: string | null): { editing?: InstructionPiece; addAt?: number } {
  if (was !== null) {
    const same = groups.flatMap((g) => g.pieces).find((p) => p.text === was);
    if (same) return { editing: same };
  }
  const group = groups.find((g) => g.heading === heading) ?? groups[groups.length - 1];
  return { addAt: group?.at ?? 0 };
}
