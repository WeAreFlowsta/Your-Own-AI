/** "Work on a copy": new conversations leave the person's own files as they
 *  are. Only where the project uses git. Copies with changes that were not
 *  brought in are listed here, each leading to where that is decided. */
import { $, component$, useSignal, useVisibleTask$, type QRL } from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import ConfirmModal from "../ConfirmModal";
import { SettingRow } from "./SettingRow";
import { Switch } from "./Switch";
import { copiesLeft, copyTrouble, discardCopy, type CopyWaiting } from "../../utils/projectCopy";
import { said } from "../../utils/said";

interface Props {
  folder: string;
  on: boolean;
  whyNot: string | null;
  onFlip$: QRL<(on: boolean) => void>;
}

export const CopyRow = component$<Props>(({ folder, on, whyNot, onFlip$ }) => {
  const nav = useNavigate();
  const left = useSignal<CopyWaiting[]>([]);
  const discarding = useSignal<CopyWaiting | null>(null);
  const busy = useSignal(false);
  const trouble = useSignal("");

  const look = $(async () => {
    trouble.value = "";
    left.value = await copiesLeft(folder).catch((e) => {
      trouble.value = said("Whether there are changes that were not brought in yet could not be read just now. Open this page again in a moment.", e);
      return [];
    });
  });
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(
    ({ track }) => {
      track(() => folder);
      void look();
    },
    { strategy: "document-ready" },
  );

  const open = $(async (w: CopyWaiting) => {
    sessionStorage.setItem("resume-conversation", JSON.stringify({ hash: w.conversation, agentKey: w.agentKey, title: w.title ?? undefined }));
    await nav("/chat/");
  });

  return (
    <SettingRow title="Work on a copy" says="Your files stay as they are until you bring the changes in." tech="git worktree" testId="project-row-copy">
      {(on || !whyNot) && <Switch q:slot="control" on={on} label="Work on a copy" testId="project-copy-switch" onFlip$={$((next: boolean) => onFlip$(next))} />}
      {whyNot && (
        <p class="mt-2 text-sm text-[var(--text-secondary)]" data-testid="project-copy-why-not">
          Not possible here now: {whyNot}
        </p>
      )}
      {left.value.length > 0 && (
        <div class="mt-4" data-testid="project-copies-left">
          <h4 class="text-sm font-semibold text-[var(--text-primary)]">Not brought in yet</h4>
          <ul class="m-0 mt-1.5 list-none p-0">
            {left.value.map((w) => (
              <li key={w.id} class="flex items-center gap-3.5 border-t border-[var(--border-subtle)] py-2.5 text-sm text-[var(--text-secondary)]" data-testid="project-copy-left">
                <span class="min-w-0 flex-1 truncate text-[var(--text-primary)]">{w.title || (w.aiName ? `A conversation with ${w.aiName}` : w.conversation ? "A conversation that is not on this computer" : "A conversation that was not kept")}</span>
                <span class="shrink-0">{w.changes === null ? "Could not be read" : w.changes === 1 ? "1 file" : `${w.changes} files`}</span>
                {w.conversation && w.agentKey ? (
                  <button type="button" class="shrink-0 font-medium text-[var(--highlight-solid)] hover:underline" onClick$={() => open(w)} data-testid="project-copy-open">
                    Open
                  </button>
                ) : (
                  <button type="button" class="shrink-0 font-medium text-[var(--highlight-solid)] hover:underline" onClick$={() => (discarding.value = w)} data-testid="project-copy-left-discard">
                    Discard
                  </button>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
      {trouble.value && <p role="alert" class="mt-2 text-sm text-red-500">{trouble.value}</p>}
      <ConfirmModal
        isOpen={!!discarding.value}
        testId="project-copy-left-confirm"
        title="Discard these changes?"
        message={`What changed in the copy is deleted${discarding.value?.changes == null ? "" : ` (${discarding.value.changes} ${discarding.value.changes === 1 ? "file" : "files"})`}. Your own files stay as they are. This cannot be undone.`}
        confirmLabel="Discard"
        cancelLabel="Keep them"
        variant="danger"
        busy={busy.value}
        onConfirm$={$(async () => {
          const w = discarding.value;
          if (!w) return;
          busy.value = true;
          trouble.value = "";
          const failed = await discardCopy(w.id).then(() => "", copyTrouble);
          busy.value = false;
          discarding.value = null;
          await look();
          if (failed) trouble.value = failed;
        })}
        onCancel$={$(() => {
          discarding.value = null;
        })}
      />
    </SettingRow>
  );
});
