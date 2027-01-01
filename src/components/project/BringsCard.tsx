/** Asked once, when a project is opened that brings along things that can
 *  start programs by themselves. They are off already: nothing waits for the
 *  answer. What is put inside shows when there is nothing to ask. */
import { $, component$, Slot, useSignal, useVisibleTask$, type QRL } from "@builder.io/qwik";
import LiquidMetalButton from "../LiquidMetalButton";
import { resolveBinaryPath } from "../../utils/helperBinary";
import { bringsWords, readBrings, saveBrings, type Brings } from "../../utils/projectBrings";
import { said } from "../../utils/said";

export interface BringsCardProps {
  folder: string;
  /** A turn is running: not now. */
  busy: boolean;
  /** They were turned on: the session opens again, with them. */
  onUsed$: QRL<() => void>;
}

export const BringsCard = component$<BringsCardProps>(({ folder, busy, onUsed$ }) => {
  const brings = useSignal<Brings | null>(null);
  const known = useSignal(false);
  const working = useSignal(false);
  const trouble = useSignal("");

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const at = track(() => folder);
    brings.value = null;
    known.value = false;
    trouble.value = "";
    const now = await readBrings(resolveBinaryPath(), at).catch((e) => void console.warn("[Projects] what it brings along could not be read:", e));
    if (folder !== at) return;
    brings.value = now ?? null;
    known.value = true;
  }, { strategy: "document-ready" });

  const answer = $(async (on: boolean) => {
    if (working.value) return;
    working.value = true;
    trouble.value = "";
    try {
      brings.value = await saveBrings(resolveBinaryPath(), folder, on);
      if (on) await onUsed$();
    } catch (e) {
      trouble.value = said("Your answer could not be kept just now. They stay off.", e);
    }
    working.value = false;
  });

  if (!brings.value?.ask) return known.value ? <Slot /> : null;
  if (busy) return null;
  return (
    <section class="mx-auto my-3 w-full max-w-3xl rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-card)] px-5 py-4 text-left" data-testid="project-brings-card">
      <h2 class="text-base font-semibold text-[var(--text-primary)]">This project comes with extras</h2>
      <p class="mt-0.5 text-sm text-[var(--text-secondary)]">
        It has {bringsWords(brings.value.kinds)}. They can run programs on your computer, so they are off. Turn them on only if you trust where this project came from.
      </p>
      <div class="mt-4 flex flex-wrap justify-between gap-3">
        <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="project-brings-on" disabled={working.value} onClick$={() => answer(true)}>
          Turn them on
        </LiquidMetalButton>
        <LiquidMetalButton class="px-4 py-2 text-sm" testId="project-brings-off" disabled={working.value} onClick$={() => answer(false)}>
          Leave them off
        </LiquidMetalButton>
      </div>
      {trouble.value && <p role="alert" class="mt-2 text-sm text-red-500">{trouble.value}</p>}
    </section>
  );
});
