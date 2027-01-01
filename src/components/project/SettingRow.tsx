/** One row of Project settings: what it does in plain words, its control on
 *  the right, and the technical name small under it. */
import { component$, Slot } from "@builder.io/qwik";

export const SettingRow = component$<{ title: string; says: string; tech?: string; testId: string }>(({ title, says, tech, testId }) => (
  <section class="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-card)] px-5 py-4" data-testid={testId}>
    <div class="flex items-center justify-between gap-4">
      <div class="min-w-0">
        <h3 class="text-base font-semibold text-[var(--text-primary)]">{title}</h3>
        <p class="mt-0.5 text-sm text-[var(--text-secondary)]">{says}</p>
      </div>
      <Slot name="control" />
    </div>
    {tech && <p class="mt-2 truncate font-mono text-xs text-[var(--text-muted)]" data-testid={`${testId}-tech`}>{tech}</p>}
    <Slot />
  </section>
));
