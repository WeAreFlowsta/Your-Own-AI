/** "Work on a copy": new conversations leave the person's own files as they
 *  are. Only where the project uses git. */
import { $, component$, type QRL } from "@builder.io/qwik";
import { SettingRow } from "./SettingRow";
import { Switch } from "./Switch";

export const CopyRow = component$<{ on: boolean; whyNot: string | null; onFlip$: QRL<(on: boolean) => void> }>(({ on, whyNot, onFlip$ }) => (
  <SettingRow title="Work on a copy" says="Your files stay as they are until you bring the changes in." tech="git worktree" testId="project-row-copy">
    {(on || !whyNot) && <Switch q:slot="control" on={on} label="Work on a copy" testId="project-copy-switch" onFlip$={$((next: boolean) => onFlip$(next))} />}
    {whyNot && (
      <p class="mt-2 text-sm text-[var(--text-secondary)]" data-testid="project-copy-why-not">
        Not possible here now: {whyNot}
      </p>
    )}
  </SettingRow>
));
