/** What a project's folder brings along that can start programs or allow
 *  them by itself, and the check found in it. Left out until the person
 *  says yes, once per project (`src-tauri/src/project_brings.rs`). */
import { invoke } from "@tauri-apps/api/core";

export interface Brings {
  /** As the helper names them: mcp, hooks, permission and the like. */
  kinds: string[];
  used: boolean;
  /** The person has not been asked about all of these. */
  ask: boolean;
  /** The check found in the folder, when they have not been asked about it. */
  check: string | null;
}

const WORDS: [string[], string][] = [
  [["mcp", "plugins"], "its own tools"],
  [["hooks", "lsp", "envrc", "claude"], "programs that start by themselves"],
  [["permission"], "its own rules about what needs no question"],
  [["check"], "a check your AI runs after its work"],
  [["agents", "roles", "personas", "workflows", "skills"], "its own helpers and ways of working"],
];

/** In plain words, as part of a sentence. */
export function bringsWords(kinds: string[]): string {
  const said = WORDS.filter(([of]) => of.some((k) => kinds.includes(k))).map(([, words]) => words);
  // A kind a newer helper knows.
  if (!said.length || kinds.some((k) => !WORDS.some(([of]) => of.includes(k)))) said.push(said.length ? "other extras" : "its own extras");
  return said.length === 1 ? said[0] : `${said.slice(0, -1).join(", ")} and ${said[said.length - 1]}`;
}

/** What the question is about now: only what was not answered. */
export const askedAbout = (b: Brings): string[] => [...(b.ask ? b.kinds : []), ...(b.check ? ["check"] : [])];

export const readBrings = (binary: string, folder: string) => invoke<Brings | null>("project_brings", { binary, folder });
export const saveBrings = (binary: string, folder: string, on: boolean) => invoke<Brings | null>("set_project_brings", { binary, folder, on });
export const answerCheck = (folder: string, on: boolean) => invoke<void>("answer_found_check", { folder, on });
