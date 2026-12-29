import { invoke } from "@tauri-apps/api/core";

/**
 * Background work asks the whole-machine check (src-tauri/src/machine.rs)
 * before each unit. Heavy work runs only when other programs leave the
 * processor alone, memory is not short, the computer is on mains power and
 * the person has been away from the keyboard for a few minutes; light work
 * only when memory is not short. While the answer is "not now" this waits,
 * looking again every 30 s, and the Activity tray says what waits.
 *
 * A backend without the check (an older build) answers by throwing: the
 * work then goes ahead, as it did before.
 */
export async function waitForCalm(job: string, heavy = true): Promise<void> {
  for (;;) {
    let ok = true;
    try {
      ok = await invoke<boolean>("machine_may_run", { heavy, job });
    } catch {
      ok = true;
    }
    if (ok) return;
    await new Promise((r) => setTimeout(r, 30_000));
  }
}

/** A job that finished or stopped no longer shows as waiting. */
export function machineDone(job: string): void {
  void invoke("machine_done", { job }).catch(() => {});
}

export interface MachineStatus {
  reading: { others_cpu_pct: number | null; memory_short: boolean; on_battery: boolean; away_secs: number | null } | null;
  /** [job, why] for each job waiting for the computer. */
  held: [string, string][];
}

export async function machineStatus(): Promise<MachineStatus | null> {
  try {
    return await invoke<MachineStatus>("machine_status");
  } catch {
    return null;
  }
}

/** When work that waits for the computer runs, by the reason it waits. */
export function runsWhen(why: string | undefined): string {
  if (why === "on battery") return "It runs when the computer is plugged in.";
  if (why === "memory is short") return "It runs when the computer has more memory free.";
  if (why === "other programs are busy") return "It runs when the computer is less busy.";
  return "It runs when you step away from the computer for a few minutes.";
}

/**
 * The tray's "Background work is still waiting" note, once the person has
 * closed it: it stays away while the work waits for the same reason (on
 * battery in a cafe), and is said again when the reason changes. Returns
 * whether to show it and the reason the close still stands for.
 */
export function waitNote(why: string, closedFor: string | null): { show: boolean; closedFor: string | null } {
  const stands = closedFor !== null && closedFor === why ? closedFor : null;
  return { show: stands === null, closedFor: stands };
}
