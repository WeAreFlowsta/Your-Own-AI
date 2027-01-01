/** "Check the work": what runs after the AI changed something, already
 *  filled in with what the app finds in the folder. That one is off until
 *  the person turns it on, here or in the card when the project opens. */
import { $, component$, type QRL } from "@builder.io/qwik";
import { SettingRow } from "./SettingRow";
import { Switch } from "./Switch";
import { checkChosen, checkShown, type CheckChoice, type ProjectSetup } from "../../utils/projectSetup";

export const CheckRow = component$<{ setup: ProjectSetup; onChoose$: QRL<(choice: CheckChoice) => void> }>(({ setup, onChoose$ }) => {
  const shown = checkShown(setup);
  return (
    <SettingRow title="Check the work" says="After changing files, your AI runs this and fixes what fails." tech={shown.on ? undefined : shown.command} testId="project-row-check">
      <Switch q:slot="control" on={shown.on} label="Check the work" testId="project-check-switch" onFlip$={$((on: boolean) => onChoose$(checkChosen(setup, on, shown.command)))} />
      {shown.on && (
        <input
          type="text"
          aria-label="Command that checks the work"
          data-testid="project-check-command"
          placeholder="For example: npm test"
          autocomplete="off"
          autocapitalize="off"
          spellcheck={false}
          class="mt-3 w-full rounded-xl border border-[var(--border-input)] bg-[var(--bg-input)] px-3.5 py-2.5 font-mono text-sm text-[var(--text-primary)]"
          value={shown.command}
          onChange$={(_, el) => {
            // Left empty, it is the one the app found again.
            if (!el.value.trim()) el.value = setup.check_found ?? "";
            return onChoose$(checkChosen(setup, true, el.value));
          }}
          onKeyDown$={(e, el) => {
            if (e.key === "Enter") el.blur();
          }}
        />
      )}
      {shown.on && !shown.command && (
        <p class="mt-2 text-sm text-[var(--text-secondary)]" data-testid="project-check-none">Nothing is checked until there is a command here.</p>
      )}
    </SettingRow>
  );
});
