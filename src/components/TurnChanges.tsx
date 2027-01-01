/** Under a finished reply that changed files: put them back, or have
 *  another model check them. The result opens right below. */
import { component$, useSignal, useVisibleTask$, type QRL } from "@builder.io/qwik";
import { LuListChecks, LuRotateCcw } from "@qwikest/icons/lucide";
import { iconForKind } from "./ActionIcon";
import { REVIEW_EVENT, reviewOf, reviewRunning } from "../utils/review";
import type { AgentLogItem } from "../types";

/** The files a turn changed, and how many lines. */
export function changedIn(log: AgentLogItem[]): { files: number; added: number; removed: number } {
  const files = new Set<string>();
  let added = 0, removed = 0;
  for (const item of log) {
    if (item.type !== "action") continue;
    const a = item.action;
    if (a.diff) {
      files.add(a.diff.path || a.toolCallId);
      added += a.diff.added;
      removed += a.diff.removed;
    } else if ((a.icon ?? iconForKind(a.kind)) === "edit") {
      for (const p of a.locations ?? []) files.add(p);
    }
  }
  return { files: files.size, added, removed };
}

interface Props {
  messageId: string;
  undone: boolean;
  /** The last finished turn only, while its session is open. */
  onUndo$?: QRL<() => void>;
  onReview$?: QRL<() => void>;
}

const BUTTON = "btn-liquid-metal btn-secondary-metal flex items-center gap-1.5 px-3 py-1.5 text-xs";

export const TurnChanges = component$<Props>(({ messageId, undone, onUndo$, onReview$ }) => {
  const running = useSignal<"" | "here" | "elsewhere">("");
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track, cleanup }) => {
    const id = track(() => messageId);
    const look = () => (running.value = reviewOf(id)?.kind === "running" ? "here" : reviewRunning() ? "elsewhere" : "");
    look();
    window.addEventListener(REVIEW_EVENT, look);
    cleanup(() => window.removeEventListener(REVIEW_EVENT, look));
  });

  if (undone) return <p class="!mt-3 text-xs text-[var(--text-muted)] md:pl-10" data-testid="turn-undone">This turn's file changes were undone.</p>;
  if (!onUndo$) return null;
  return (
    <div class="!mt-4 flex flex-wrap items-center gap-2 md:pl-10" data-testid="turn-changes">
      <button type="button" onClick$={onUndo$} data-testid="turn-undo" class={BUTTON} title="Put every file this turn changed back how it was">
        <span class="shader-inner-fill" />
        <span class="btn-content flex items-center gap-1.5">
          <LuRotateCcw class="h-3 w-3" />
          Undo this turn's changes
        </span>
      </button>
      {onReview$ && (
        <button
          type="button"
          onClick$={onReview$}
          disabled={!!running.value}
          data-testid="review-changes"
          class={`${BUTTON} ${running.value ? "opacity-60" : ""}`}
          title={running.value === "elsewhere" ? "Another check is still running" : "Another model reads what changed and checks it against the project's instructions"}
        >
          <span class="shader-inner-fill" />
          <span class="btn-content flex items-center gap-1.5">
            <LuListChecks class="h-3 w-3" />
            {running.value === "here" ? "Checking.." : "Review changes"}
          </span>
        </button>
      )}
    </div>
  );
});
