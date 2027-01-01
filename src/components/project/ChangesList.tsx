/** The files of a project that its AIs changed, the one changed last first. */
import { component$, useSignal, useVisibleTask$ } from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import { LuChevronRight } from "@qwikest/icons/lucide";
import { changesSeen, chooseFile, doneWhile, FILE_PAGE, findFiles, readChanges, readRestOfChanges, stateWord, whenDone, type FileHistory } from "../../utils/projectHistory";

const TONE: Record<string, string> = { since: "text-amber-700 dark:text-amber-400", gone: "text-amber-700 dark:text-amber-400", deleted: "text-red-600 dark:text-red-400" };
/** More rows than this are shown when asked for. */
const AT_ONCE = 200;

export const ChangesList = component$<{ folder: string }>(({ folder }) => {
  const nav = useNavigate();
  const files = useSignal<FileHistory[] | null>(null);
  const reading = useSignal(false);
  const trouble = useSignal("");
  const find = useSignal("");
  const all = useSignal(false);

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(
    async ({ track, cleanup }) => {
      const at = track(() => folder);
      let here = true;
      cleanup(() => (here = false));
      files.value = changesSeen(at);
      trouble.value = "";
      reading.value = true;
      try {
        // What is known at once, then what the records have beside it.
        const known = await readChanges(at);
        if (here) files.value = known;
        const missed = await readRestOfChanges(at);
        const now = await readChanges(at);
        if (!here) return;
        files.value = now;
        if (missed) trouble.value = "Some conversations could not be read just now. Open this page again in a moment.";
      } catch (e) {
        console.warn("[changes] not read:", e);
        if (here) trouble.value = "What was changed could not be read just now. Open this page again in a moment.";
      }
      if (here) reading.value = false;
    },
    { strategy: "document-ready" },
  );

  const shown = findFiles(files.value ?? [], find.value);
  const rows = all.value ? shown : shown.slice(0, AT_ONCE);
  return (
    <div class="flex flex-col gap-3">
      {!!files.value?.length && (
        <section class="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-card)] px-5 py-4" data-testid="changes-list">
          <input
            type="search"
            aria-label="Find a file"
            placeholder="Find a file"
            class="mb-3 w-full rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-input)] px-3.5 py-2.5 text-[15px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)]"
            data-testid="changes-find"
            bind:value={find}
          />
          <ul class="m-0 list-none p-0">
            {rows.map((f) => {
              const last = f.changes[0];
              const word = stateWord(f.state);
              return (
                <li key={f.path} class="border-t border-[var(--border-subtle)]" data-testid="changes-file" data-path={f.path} data-state={f.state}>
                  <button
                    type="button"
                    class="flex w-full items-center gap-3.5 py-3 text-left text-sm text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    onClick$={async () => {
                      chooseFile(f.path);
                      await nav(FILE_PAGE);
                    }}
                  >
                    <span class="min-w-0 flex-1 break-all font-mono text-[13px] text-[var(--text-primary)]">{f.path}</span>
                    {/* The time is the AI's change, so the AI stands beside it even when something happened since. */}
                    {word && <span class={`shrink-0 ${TONE[f.state] ?? ""}`}>{word}</span>}
                    <span class="max-w-48 shrink-0 truncate">{doneWhile(last)}</span>
                    <span class="w-24 shrink-0 text-right">{whenDone(last.at, true)}</span>
                    <LuChevronRight class="h-4 w-4 shrink-0" />
                  </button>
                </li>
              );
            })}
          </ul>
          {!shown.length && <p class="border-t border-[var(--border-subtle)] py-3 text-sm text-[var(--text-secondary)]" data-testid="changes-none-found">No file here has that in its name.</p>}
          {rows.length < shown.length && (
            <button type="button" class="mt-2 text-sm font-medium text-[var(--highlight-solid)] hover:underline" data-testid="changes-all" onClick$={() => (all.value = true)}>
              Show all {shown.length} files
            </button>
          )}
        </section>
      )}
      {files.value && !files.value.length && !reading.value && !trouble.value && (
        <p class="text-sm text-[var(--text-secondary)]" data-testid="changes-empty">Nothing was changed here by your AIs yet.</p>
      )}
      {reading.value && (
        <p role="status" class="text-sm text-[var(--text-muted)]" data-testid="changes-reading">Reading this project's conversations</p>
      )}
      {trouble.value && <p role="alert" class="text-sm text-red-500" data-testid="changes-trouble">{trouble.value}</p>}
    </div>
  );
});
