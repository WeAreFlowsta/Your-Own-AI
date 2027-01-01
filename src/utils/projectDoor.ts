/**
 * A project that nothing on this computer can run: what the catalog has
 * for it. Read when the offer above the message field is made, so the line
 * can name a model and carry its download as one button, where it used to
 * send the person to the Offline Models page to work it out.
 */
import { invoke } from "@tauri-apps/api/core";
import { betterProjectPick, projectDoorPick } from "../data/recommended-models";
import { getCachedCatalogModes, refreshCatalogModes } from "./modelCache";
import { modelManager } from "./modelManager";
import { agentModelQueued } from "./firstModel";
import type { ProjectDoor } from "./actionLabels";

/** Room kept on the drive beside the download, in GB. */
export const DOOR_SPARE_GB = 5;

/** `have`: the best one here that can. Then only a model graded above it is
 *  named, and only one that is quick enough here for a project's many steps. */
export async function projectDoor(have?: string): Promise<ProjectDoor> {
  try {
    const local = await invoke<{ filename?: string; name?: string }[]>("list_local_models");
    const installed = new Set(local.map((m) => m.filename ?? m.name ?? ""));
    // The model for agent work taken at the welcome step, still on its way.
    const queued = agentModelQueued();
    if (queued && !installed.has(queued.filename)) return { kind: "getting", label: queued.label };
    const modes = getCachedCatalogModes() ?? (await refreshCatalogModes());
    const pick = have ? betterProjectPick(modes, installed, have) : projectDoorPick(modes, installed);
    if (!pick) return { kind: "none" };
    const label = `${pick.family.name} ${pick.variant.parameterCount}`;
    const st = await modelManager.downloadStatus(pick.variant.filename).catch(() => null);
    if (st?.downloading) return { kind: "getting", label };
    const disk = await invoke<{ free_bytes: number }>("models_disk_info").catch(() => null);
    const needGb = Math.ceil(pick.variant.size + DOOR_SPARE_GB);
    if (disk && disk.free_bytes / 1024 ** 3 < pick.variant.size + DOOR_SPARE_GB) return { kind: "no-space", label, needGb };
    return { kind: "get", filename: pick.variant.filename, label, sizeGb: pick.variant.size };
  } catch (e) {
    console.warn("[project] the catalog could not be read for the offer:", e);
    return { kind: "none" };
  }
}
