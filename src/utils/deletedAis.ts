/** The AIs deleted on any of the person's devices: `{ founding, at }`, by the
 *  key every device knows the AI by. It travels with the AI list, so the
 *  other devices remove the AI too, and none of them hands it back
 *  (config_sync.rs reads it). Kept to the newest 500. */
export type DeletedAi = { founding: string; at: number };

/** `list` with one more delete noted (once per AI, newest last). */
export function withDeletedAi(list: unknown, founding: string, at: number): DeletedAi[] {
  const have = (Array.isArray(list) ? list : []).filter(
    (d): d is DeletedAi => !!d && typeof (d as DeletedAi).founding === "string" && (d as DeletedAi).founding.length > 0,
  );
  if (!founding || have.some((d) => d.founding === founding)) return have;
  return [...have, { founding, at }].slice(-500);
}
