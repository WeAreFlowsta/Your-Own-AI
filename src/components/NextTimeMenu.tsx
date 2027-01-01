/** "Next time" on a request card: what should happen when the AI wants the
 *  same again. Chosen here, kept with the answer. */
import { component$, useOnDocument, useSignal, $, type QRL } from "@builder.io/qwik";
import { LuCheck, LuChevronDown } from "@qwikest/icons/lucide";
import type { NextTime, NextTimeOption } from "../utils/projectAsks";

export const NextTimeMenu = component$<{ options: NextTimeOption[]; now: NextTime; onPick$: QRL<(id: NextTime) => void> }>(({ options, now, onPick$ }) => {
  const open = useSignal(false);
  const root = useSignal<HTMLElement>();
  useOnDocument("pointerdown", $((e) => {
    if (open.value && !root.value?.contains(e.target as Node)) open.value = false;
  }));
  return (
    <div class="flex min-w-0 items-center gap-3 text-sm" ref={root}>
      <span class="shrink-0 text-[var(--text-secondary)]">Next time</span>
      <div class="relative min-w-0">
        <button
          type="button"
          data-testid="permission-next"
          data-now={now}
          aria-haspopup="listbox"
          aria-expanded={open.value}
          class="flex max-w-full cursor-pointer items-center gap-2 rounded-xl border border-[var(--border-input)] bg-[var(--bg-input)] px-3.5 py-2 font-medium text-[var(--text-primary)]"
          onClick$={() => (open.value = !open.value)}
          onKeyDown$={(e) => {
            if (e.key === "Escape") open.value = false;
          }}
        >
          <span class="truncate">{options.find((o) => o.id === now)?.short}</span>
          <LuChevronDown class="h-4 w-4 shrink-0 text-[var(--text-muted)]" />
        </button>
        {open.value && (
          <div role="listbox" aria-label="Next time" data-testid="permission-next-list" class="absolute left-0 top-full z-20 mt-1 w-96 max-w-[80vw] overflow-hidden rounded-xl border border-[var(--border-input)] bg-[var(--bg-card)] shadow-lg">
            {options.map((o) => (
              <button
                key={o.id}
                type="button"
                role="option"
                aria-selected={o.id === now}
                data-testid={o.id === "always" ? "permission-always" : `permission-next-${o.id}`}
                class={`flex w-full cursor-pointer items-start gap-2.5 px-4 py-2.5 text-left hover:bg-[var(--bg-dropdown-hover)] ${o.id === now ? "bg-[var(--bg-dropdown-hover)] text-[var(--text-primary)]" : "text-[var(--text-secondary)]"}`}
                onClick$={() => {
                  open.value = false;
                  onPick$(o.id);
                }}
              >
                <span class="mt-0.5 w-4 shrink-0">{o.id === now && <LuCheck class="h-4 w-4 text-[var(--text-link)]" />}</span>
                <span>{o.label}</span>
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
});
