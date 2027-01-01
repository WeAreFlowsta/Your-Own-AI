/** Under the message box of the opening screen, in a project whose AIs have
 *  no instructions yet: one quiet line. Asked once per project. */
import { $, component$, useSignal, useVisibleTask$ } from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import { choosePageProject, draftingAi, readInstructions } from "../../utils/projectInstructions";
import { draftOf, startDraft } from "../../utils/instructionsDraft";

const KEY = "project-first-time-answered";
const answered = (): string[] => {
  try {
    const kept = JSON.parse(localStorage.getItem(KEY) || "[]");
    return Array.isArray(kept) ? kept : [];
  } catch {
    return [];
  }
};
const answer = (folder: string) => {
  try {
    localStorage.setItem(KEY, JSON.stringify([...new Set([...answered(), folder])].slice(-200)));
  } catch {
    /* asked again next time */
  }
};

export const FirstTime = component$<{ folder: string }>(({ folder }) => {
  const nav = useNavigate();
  const ai = useSignal<{ id: string; name: string } | null>(null);

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const at = track(() => folder);
    ai.value = null;
    if (answered().includes(at) || draftOf(at)) return;
    const [now, who] = await Promise.all([readInstructions(at).catch(() => null), draftingAi().catch(() => null)]);
    if (folder === at && now && who && !now.files.some((f) => f.main) && now.open.editable) ai.value = { id: who.id, name: who.name };
  }, { strategy: "document-ready" }); // it shows nothing yet, so there is nothing to come into view

  const draft = $(async () => {
    if (!ai.value) return;
    answer(folder);
    void startDraft(folder, { ...ai.value });
    choosePageProject(folder);
    await nav("/project-instructions/");
  });

  if (!ai.value) return null;
  return (
    <div class="mt-3 flex flex-wrap items-center justify-center gap-x-5 gap-y-1 text-sm text-[var(--text-secondary)]" data-testid="project-first-time">
      <span>No project instructions here yet.</span>
      <button type="button" class="cursor-pointer font-medium text-[var(--text-link)] hover:underline" data-testid="project-first-time-draft" onClick$={draft}>
        Draft them for me
      </button>
      <button
        type="button"
        class="cursor-pointer font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
        data-testid="project-first-time-not-now"
        onClick$={() => {
          answer(folder);
          ai.value = null;
        }}
      >
        Not now
      </button>
    </div>
  );
});
