/** A project with no instructions yet: write the first one, or have one of
 *  the person's AIs look through the folder and draft them. */
import { component$, useSignal, useVisibleTask$, type QRL } from "@builder.io/qwik";
import LiquidMetalButton from "../LiquidMetalButton";

interface Props {
  /** The AI that is writing, while it is. */
  writing: { by: string; since: number } | null;
  /** Nobody can draft: no AI is set up yet. */
  canDraft: boolean;
  onWrite$: QRL<() => void>;
  onDraft$: QRL<() => void>;
  onStop$: QRL<() => void>;
}

export const NothingYet = component$<Props>(({ writing, canDraft, onWrite$, onDraft$, onStop$ }) => {
  const seconds = useSignal(0);
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track, cleanup }) => {
    const since = track(() => writing?.since);
    const tell = () => (seconds.value = since ? Math.round((Date.now() - since) / 1000) : 0);
    tell();
    if (!since) return;
    const t = setInterval(tell, 1000);
    cleanup(() => clearInterval(t));
  });
  const time = seconds.value < 60 ? `${seconds.value} s` : `${Math.floor(seconds.value / 60)} min ${seconds.value % 60} s`;

  return (
    <section class="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-card)] px-6 py-7" data-testid="instructions-empty">
      <h3 class="text-lg font-semibold text-[var(--text-primary)]">{writing ? `${writing.by} is writing a first version` : "Nothing written yet"}</h3>
      <p class="mt-1.5 max-w-xl text-sm text-[var(--text-secondary)]" role={writing ? "status" : undefined}>
        {writing
          ? "It looks at what is in the folder first. This can take a few minutes, and goes on if you leave this page. You see it before anything is saved."
          : canDraft
            ? "What you write here is followed by every AI that works in this project. Your AI can look through the folder and write a first version. You see it before anything is saved."
            : "What you write here is followed by every AI that works in this project."}
      </p>
      <div class="mt-6 flex flex-wrap items-center justify-between gap-3">
        {writing ? (
          <>
            <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="instructions-draft-stop" onClick$={onStop$}>
              Cancel
            </LiquidMetalButton>
            <span class="text-sm tabular-nums text-[var(--text-muted)]" data-testid="instructions-draft-time">
              {time}
            </span>
          </>
        ) : canDraft ? (
          <>
            <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="instructions-first" onClick$={onWrite$}>
              Write my own
            </LiquidMetalButton>
            <LiquidMetalButton class="px-4 py-2 text-sm" testId="instructions-draft" onClick$={onDraft$}>
              Draft it for me
            </LiquidMetalButton>
          </>
        ) : (
          <LiquidMetalButton class="ml-auto px-4 py-2 text-sm" testId="instructions-first" onClick$={onWrite$}>
            Write my own
          </LiquidMetalButton>
        )}
      </div>
    </section>
  );
});
