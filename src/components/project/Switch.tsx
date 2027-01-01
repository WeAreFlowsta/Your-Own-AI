import { component$, type QRL } from "@builder.io/qwik";

export const Switch = component$<{ on: boolean; label: string; testId: string; onFlip$: QRL<(on: boolean) => void> }>(({ on, label, testId, onFlip$ }) => (
  <button
    type="button"
    role="switch"
    aria-checked={on}
    aria-label={label}
    data-testid={testId}
    class={`relative inline-block h-6 w-11 shrink-0 cursor-pointer rounded-full border-none transition-colors ${on ? "bg-[var(--highlight-solid)]" : "bg-[var(--border-field)]"}`}
    onClick$={() => onFlip$(!on)}
  >
    <span class={`absolute top-0.5 h-5 w-5 rounded-full bg-white shadow transition-all ${on ? "left-[22px]" : "left-0.5"}`} />
  </button>
));
