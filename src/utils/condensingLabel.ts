/**
 * What the step says while a project session condenses its working notes:
 * how much of the session the model has read, then that it is writing.
 * Words only: no imports, so it can be tested by itself.
 */
export function condensingLabel(read?: number): string {
  const base = "Condensing its working notes to keep going";
  if (read === undefined || !Number.isFinite(read)) return base;
  // The engine reports in large steps and seldom a full 1.
  if (read >= 0.99) return `${base} · writing them up`;
  return `${base} · ${Math.max(0, Math.floor(read * 100))}% read`;
}
