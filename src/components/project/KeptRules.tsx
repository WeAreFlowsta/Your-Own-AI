/** Rules a person kept for this project before they went into its file, or
 *  while its folder was not on this computer. Its AIs are given them too,
 *  so they stand with the instructions. One the file has as well is not
 *  shown twice (nor given twice). */
import { $, component$, useStore, useVisibleTask$ } from "@builder.io/qwik";
import { LuPencil, LuTrash2 } from "@qwikest/icons/lucide";
import { invoke } from "@tauri-apps/api/core";
import LiquidMetalButton from "../LiquidMetalButton";
import { deletion, listMemoryRows, listMemoryRowsCached, projectScope, revise, saveMemoryRow, type MemoryRow } from "../../utils/memoryRows";
import { said } from "../../utils/said";
import { sameInstruction } from "../../utils/projectInstructions";

const ICON = "p-2 rounded-lg bg-transparent border-none cursor-pointer text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-dropdown-hover)]";

interface State {
  rows: MemoryRow[];
  editing: string;
  draft: string;
  deleted: MemoryRow | null;
  trouble: string;
}

export const KeptRules = component$<{ folder: string; inFile: string[] }>((props) => {
  const s = useStore<State>({ rows: [], editing: "", draft: "", deleted: null, trouble: "" });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const folder = track(() => props.folder);
    const id = await invoke<string>("project_identity_for", { folder }).catch(() => "");
    if (!id) return;
    const rules = (all: MemoryRow[]) => all.filter((r) => r.kind === "rule" && !r.deleted && !r.valid_to && r.text.trim());
    s.rows = rules(await listMemoryRowsCached(projectScope(id)).catch(() => []));
    const fresh = await listMemoryRows(projectScope(id)).catch(() => null);
    if (fresh && !s.editing && !s.deleted) s.rows = rules(fresh);
  });

  const save = $(async (next: MemoryRow) => {
    s.trouble = "";
    try {
      await saveMemoryRow(next);
      return true;
    } catch (e) {
      s.trouble = said("It could not be saved just now.", e);
      return false;
    }
  });

  const saveEdit = $(async (row: MemoryRow) => {
    const next = revise(row, { text: s.draft.trim() });
    if (!(await save(next))) return;
    s.rows = s.rows.map((r) => (r.id === row.id ? next : r));
    s.editing = "";
  });

  const remove = $(async (row: MemoryRow) => {
    if (!(await save(deletion(row)))) return;
    s.rows = s.rows.filter((r) => r.id !== row.id);
    s.deleted = row;
  });

  const undo = $(async () => {
    const row = s.deleted;
    if (!row) return;
    const back = { ...revise(row, {}), deleted: false };
    if (!(await save(back))) return;
    s.rows = [...s.rows, back];
    s.deleted = null;
  });

  const shown = s.rows.filter((r) => !props.inFile.some((t) => sameInstruction(t, r.text)));
  if (!shown.length && !s.deleted) return <div />;
  return (
    <section class="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-card)] px-6 py-5" data-testid="kept-rules">
      <h3 class="mb-2 font-semibold text-[var(--text-primary)]">Kept in Memory for this project</h3>
      <ul class="m-0 list-none p-0">
        {shown.map((r) => (
          <li key={r.id} class="border-b border-[var(--border-subtle)] last:border-b-0">
            {s.editing === r.id ? (
              <div class="py-3">
                <textarea
                  aria-label="Instruction"
                  data-testid="kept-rule-field"
                  rows={2}
                  class="w-full resize-y rounded-xl border border-[var(--border-input)] bg-[var(--bg-input)] px-3.5 py-3 text-[var(--text-primary)]"
                  value={s.draft}
                  onInput$={(_, el) => (s.draft = el.value)}
                />
                <div class="mt-3 flex justify-between gap-3">
                  <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" onClick$={() => (s.editing = "")}>
                    Cancel
                  </LiquidMetalButton>
                  <LiquidMetalButton class="px-4 py-2 text-sm" testId="kept-rule-save" disabled={!s.draft.trim()} onClick$={() => saveEdit(r)}>
                    Save
                  </LiquidMetalButton>
                </div>
              </div>
            ) : (
              <div class="flex items-start gap-3 py-3" data-testid="kept-rule">
                <span class="min-w-0 flex-1 whitespace-pre-wrap break-words text-[15px] text-[var(--text-primary)]">{r.text}</span>
                <span class="-my-1 flex shrink-0">
                  <button
                    type="button"
                    class={ICON}
                    aria-label={`Edit: ${r.text.slice(0, 60)}`}
                    title="Edit"
                    data-testid="kept-rule-edit"
                    onClick$={() => {
                      s.draft = r.text;
                      s.editing = r.id;
                    }}
                  >
                    <LuPencil class="h-4 w-4" aria-hidden="true" />
                  </button>
                  <button type="button" class={ICON} aria-label={`Delete: ${r.text.slice(0, 60)}`} title="Delete" data-testid="kept-rule-delete" onClick$={() => remove(r)}>
                    <LuTrash2 class="h-4 w-4" aria-hidden="true" />
                  </button>
                </span>
              </div>
            )}
          </li>
        ))}
      </ul>
      {s.deleted && (
        <div class="flex items-center gap-4 py-3 text-sm text-[var(--text-secondary)]" data-testid="kept-rule-deleted">
          Instruction deleted.
          <button type="button" class="cursor-pointer border-none bg-transparent p-0 text-sm text-[var(--text-link)] hover:underline" data-testid="kept-rule-undo" onClick$={undo}>
            Undo
          </button>
        </div>
      )}
      {s.trouble && <p role="alert" class="pt-2 text-sm text-red-500">{s.trouble}</p>}
    </section>
  );
});
