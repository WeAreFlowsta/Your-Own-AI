/** Pointing at a project's folder on this computer. Files do not travel
 *  between the person's devices yet: a project they have elsewhere is
 *  worked on here by choosing its folder here. */
import { invoke } from "@tauri-apps/api/core";

export interface ChosenFolder {
  folder: string;
  /** False: that folder is another project. */
  same: boolean;
}

/** Null when nothing was chosen. `project`: its id, where that is known. */
export async function chooseProjectFolder(project: string | null, name?: string): Promise<ChosenFolder | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const folder = await open({ directory: true, title: name ? `Choose the folder of ${name}` : "Choose the project's folder" });
  if (typeof folder !== "string" || !folder) return null;
  // Not known which project it is: the person's word is all there is.
  const same = !project || (await invoke<boolean>("is_project_folder", { folder, project }).catch(() => true));
  return { folder, same };
}

export const conversationProject = (agentKey: string, conversationHash: string) =>
  invoke<string | null>("conversation_project", { agentKey, conversationHash }).catch(() => null);

export interface ProjectElsewhere {
  id: string;
  name: string;
}

/** The person's projects that have no folder on this computer. */
export const projectsElsewhere = (knownFolders: string[]) => invoke<ProjectElsewhere[]>("projects_elsewhere", { knownFolders }).catch(() => [] as ProjectElsewhere[]);
