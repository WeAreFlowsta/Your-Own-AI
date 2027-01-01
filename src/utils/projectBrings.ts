/** What a project's folder brings along that can start programs or allow
 *  them by itself. Left out until the person says yes, once per project
 *  (`src-tauri/src/project_brings.rs`). */
import { invoke } from "@tauri-apps/api/core";

export interface Brings {
  /** As the helper names them: mcp, hooks, permission and the like. */
  kinds: string[];
  used: boolean;
  /** The person has not been asked about all of these. */
  ask: boolean;
}

const WORDS: [string[], string][] = [
  [["mcp", "plugins"], "its own tools"],
  [["hooks", "lsp", "envrc", "claude"], "programs that start by themselves"],
  [["permission"], "its own rules about what needs no question"],
  [["agents", "roles", "personas", "workflows", "skills"], "its own helpers and ways of working"],
];

/** In plain words, as part of a sentence. */
export function bringsWords(kinds: string[]): string {
  const said = WORDS.filter(([of]) => of.some((k) => kinds.includes(k))).map(([, words]) => words);
  // A kind a newer helper knows.
  if (!said.length || kinds.some((k) => !WORDS.some(([of]) => of.includes(k)))) said.push(said.length ? "other extras" : "its own extras");
  return said.length === 1 ? said[0] : `${said.slice(0, -1).join(", ")} and ${said[said.length - 1]}`;
}

export const readBrings = (binary: string, folder: string) => invoke<Brings | null>("project_brings", { binary, folder });
export const saveBrings = (binary: string, folder: string, on: boolean) => invoke<Brings | null>("set_project_brings", { binary, folder, on });
