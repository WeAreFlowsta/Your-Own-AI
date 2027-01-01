/**
 * What the tick on a request card says, and whether there is one. The words
 * must be what the grant really covers.
 *
 * - A download from one site (the app keeps the site): named by the site.
 * - A script fed to a program on its input (`python3 - <<'PY' ..`): the
 *   project helper remembers the program alone, so ticking it lets every
 *   later script for that program run unasked (confirmed with a run,
 *   2026-12-29). The label says so. A command with a script in it that does
 *   not have this plain shape gets no tick: what would be remembered is not
 *   known here, so it is asked each time.
 * - Any other command: the helper remembers that command. For most it then
 *   also lets the same words with more after them through (`npm test --watch`
 *   after `npm test`), and says so with the request; for a few, deleting and
 *   publishing among them, it never does. A helper older than that says
 *   nothing, so then the label claims neither.
 */
export interface AlwaysTick {
  /** No tick: only Allow and Don't allow. */
  none?: boolean;
  label: string;
}

export const PROGRAMS: [RegExp, string][] = [
  [/^python[\d.]*$/, "Python scripts"],
  [/^(node|nodejs|deno|bun)$/, "Node scripts"],
  [/^(bash|sh|zsh|dash)$/, "shell scripts"],
  [/^ruby$/, "Ruby scripts"],
  [/^perl$/, "Perl scripts"],
];

/** `prog [-] <<'TAG'` at the start, after at most one `cd <folder> &&`. */
const FED_SCRIPT = /^(?:cd\s+[^\s;&|<>]+\s*&&\s*)?([A-Za-z0-9_.+-]+)(?:\s+-)?\s*<<-?\s*['"]?[A-Za-z_][A-Za-z0-9_]*['"]?[ \t]*\n/;

export function alwaysTick(p: { command?: string; downloadHost?: string; sessionOnly?: boolean; coversMore?: boolean }): AlwaysTick {
  if (p.downloadHost) return { label: `Always allow downloads from ${p.downloadHost} in this project` };
  if (p.sessionOnly) return { label: "Always allow edits this session" };
  const command = p.command?.trim();
  if (!command) return { label: "Always allow this in this project" };
  if (command.includes("<<")) {
    const program = FED_SCRIPT.exec(command)?.[1];
    if (!program) return { none: true, label: "" };
    const named = PROGRAMS.find(([re]) => re.test(program))?.[1] ?? `${program} commands`;
    return { label: `Always allow ${named} in this project` };
  }
  return { label: `Always allow this command in this project${p.coversMore ? ", with anything after it" : ""}` };
}
