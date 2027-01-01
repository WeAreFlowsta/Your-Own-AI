/** What goes into the exported record of one change. */
import { $, component$, useSignal, type QRL } from "@builder.io/qwik";
import LiquidMetalButton from "../LiquidMetalButton";
import { SignItChoice } from "../SignItChoice";
import type { ChangeExport } from "../../utils/exportChange";

interface Props {
  /** How many files the change is about. */
  files: number;
  onClose$: QRL<() => void>;
  onExport$: QRL<(options: ChangeExport, sign: boolean) => void>;
}

export const ExportChangeModal = component$<Props>(({ files, onClose$, onExport$ }) => {
  const asked = useSignal(false);
  const txt = useSignal(false);
  const sign = useSignal(false);
  const choice = "flex cursor-pointer items-start gap-3 text-sm text-[var(--text-secondary)]";
  const head = "mb-2 text-xs font-semibold uppercase tracking-wide text-[var(--text-muted)]";
  return (
    <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4" onClick$={onClose$}>
      <div class="w-full max-w-md rounded-xl bg-[var(--bg-header-footer)] p-6 shadow-2xl md:p-7" role="dialog" aria-label="Export this record" data-testid="export-change" onClick$={(e: MouseEvent) => e.stopPropagation()}>
        <h2 class="font-varela text-xl font-semibold text-[var(--text-primary)]">Export this record</h2>
        <p class="mb-5 mt-1 text-sm text-[var(--text-secondary)]">
          Who did it, with which AI and model, {files === 1 ? "the file" : `all ${files} files of this change`} with {files === 1 ? "its fingerprint" : "their fingerprints"}, what was given and who allowed it.
        </p>
        <p class={head}>Also include</p>
        <label class={`${choice} mb-5`}>
          <input type="checkbox" class="mt-0.5" data-testid="export-change-asked" checked={asked.value} onChange$={(_, el) => (asked.value = el.checked)} />
          <span>The words of your question.</span>
        </label>
        <p class={head}>Save as</p>
        <div class="mb-5 flex items-center gap-5">
          <label class={choice}>
            <input type="radio" name="export-change-format" class="mt-0.5" checked={!txt.value} onChange$={() => (txt.value = false)} />
            <span>Markdown (.md)</span>
          </label>
          <label class={choice}>
            <input type="radio" name="export-change-format" class="mt-0.5" checked={txt.value} onChange$={() => (txt.value = true)} />
            <span>Plain text (.txt)</span>
          </label>
        </div>
        <SignItChoice checked={sign.value} onChange$={$((on: boolean) => { sign.value = on; })} />
        <div class="flex items-center justify-between gap-3">
          <LiquidMetalButton variant="secondary" class="px-5 py-2 text-sm" testId="export-change-cancel" onClick$={onClose$}>
            Cancel
          </LiquidMetalButton>
          <LiquidMetalButton class="px-5 py-2 text-sm" testId="export-change-save" onClick$={() => onExport$({ includeAsked: asked.value, format: txt.value ? "txt" : "md" }, sign.value)}>
            {sign.value ? "Sign & export" : "Export"}
          </LiquidMetalButton>
        </div>
      </div>
    </div>
  );
});
