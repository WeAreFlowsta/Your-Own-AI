/**
 * A project's instructions, each by itself with Edit and Delete, in the
 * file's own groups; or the whole file as text. Only what was changed is
 * written. When the file changed in another program meanwhile, nothing is
 * written: the newer text is shown and the person's words stay in the
 * field.
 */
import { component$, useSignal, useStore, useVisibleTask$, $ } from "@builder.io/qwik";
import { LuPencil, LuPlus, LuTrash2 } from "@qwikest/icons/lucide";
import LiquidMetalButton from "../LiquidMetalButton";
import { ChangedNotice } from "./ChangedNotice";
import { KeptRules } from "./KeptRules";
import { NothingYet } from "./NothingYet";
import {
  answerInstructionsNews,
  changeDraft,
  changeInstructions,
  draftToSave,
  draftingAi,
  draftHome,
  groupsToShow,
  instructionCount,
  readInstructions,
  type InstructionChange,
  type InstructionGroup,
  type InstructionPiece,
  type Instructions,
} from "../../utils/projectInstructions";
import { cancelDraft, DRAFT_EVENT, draftOf, keepDraft, startDraft } from "../../utils/instructionsDraft";

interface State {
  now: Instructions | null;
  /** The instruction being edited, by where it starts; -1 none. */
  editing: number;
  /** The group a new one is being written for, by its place; -1 none. */
  adding: number;
  draft: string;
  /** The whole file as text, while that is what is edited. */
  whole: string | null;
  /** The last one deleted: its group's heading, the file before, and its words. */
  deleted: { heading: string; at: number; before: string; text: string } | null;
  notice: string;
  trouble: string;
  busy: boolean;
  /** What is shown is a draft: in no file until it is saved. */
  isDraft: boolean;
  /** The AI that is writing one, while it is, and since when. */
  writing: { by: string; since: number } | null;
  /** The file before the old version was put back. */
  putBack: string | null;
  drafter: { id: string; name: string } | null;
}

const LINK = "inline-flex items-center gap-1.5 bg-transparent border-none cursor-pointer p-0 text-sm text-[var(--text-link)] hover:underline";
const ICON = "p-2 rounded-lg bg-transparent border-none cursor-pointer text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-dropdown-hover)]";
const FIELD = "w-full resize-y rounded-xl border border-[var(--border-input)] bg-[var(--bg-input)] px-3.5 py-3 text-[var(--text-primary)]";
const CARD = "rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-card)]";

export const InstructionsEditor = component$<{ folder: string }>((props) => {
  const s = useStore<State>({ now: null, editing: -1, adding: -1, draft: "", whole: null, deleted: null, notice: "", trouble: "", busy: false, isDraft: false, writing: null, putBack: null, drafter: null });
  const field = useSignal<HTMLTextAreaElement>();

  const load = $(async (path?: string) => {
    s.trouble = "";
    try {
      s.now = await readInstructions(props.folder, path);
      s.isDraft = false;
      s.editing = -1;
      s.adding = -1;
      s.whole = null;
      s.deleted = null;
      s.putBack = null;
      s.notice = "";
    } catch (e) {
      s.trouble = String(e);
    }
  });

  /** A draft being written, or waiting to be saved, is shown as it was left. */
  const showDraft = $(() => {
    const d = draftOf(props.folder);
    s.writing = d?.kind === "writing" ? { by: d.by, since: d.since } : null;
    if (d?.kind === "trouble") {
      s.trouble = d.words;
      keepDraft(props.folder, null);
    }
    if (d?.kind === "ready" && !s.isDraft && s.now && !s.now.files.some((f) => f.main)) {
      s.now = { ...d.now, files: s.now.files };
      s.isDraft = true;
      s.adding = -1;
      s.trouble = "";
    }
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track, cleanup }) => {
    const folder = track(() => props.folder);
    const on = (e: Event) => (e as CustomEvent<string>).detail === folder && void showDraft();
    window.addEventListener(DRAFT_EVENT, on);
    cleanup(() => window.removeEventListener(DRAFT_EVENT, on));
    if (folder) await load();
    await showDraft();
    s.drafter = await draftingAi();
  });

  const draft = $(() => {
    s.trouble = "";
    if (s.drafter) void startDraft(props.folder, { ...s.drafter });
  });

  const discard = $(async () => {
    keepDraft(props.folder, null);
    await load();
  });

  /** The draft becomes the project's file. */
  const saveDraft = $(async () => {
    const open = s.now?.open;
    if (!open || s.busy) return;
    s.busy = true;
    s.trouble = "";
    try {
      const got = await changeInstructions(props.folder, { path: open.path, fingerprint: "" }, { do: "whole", text: draftToSave(open.text) });
      if (got.saved) {
        keepDraft(props.folder, null);
        s.now = got.now;
        s.isDraft = false;
        s.deleted = null;
      } else {
        s.notice = "This project got instructions in another program meanwhile, so the draft was not saved. Discard it to see them.";
      }
    } catch (e) {
      s.trouble = String(e);
    } finally {
      s.busy = false;
    }
  });

  // The field that just opened takes the typing.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    track(() => [s.editing, s.adding, s.whole === null]);
    const el = field.value;
    if (el && (s.editing >= 0 || s.adding >= 0 || s.whole !== null)) {
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
    }
  });

  const close = $(() => {
    s.editing = -1;
    s.adding = -1;
    s.draft = "";
    s.notice = "";
    s.trouble = "";
  });

  /** Make one change. True when it is in the file. */
  const apply = $(async (change: InstructionChange, at: { heading: string; was: string | null }): Promise<string | null> => {
    const open = s.now?.open;
    if (!open || s.busy) return null;
    s.busy = true;
    s.notice = "";
    s.trouble = "";
    try {
      const got = s.isDraft
        ? await changeDraft(props.folder, open.text, change)
        : await changeInstructions(props.folder, { path: open.path, fingerprint: open.fingerprint }, change);
      s.now = s.isDraft ? { ...got.now, files: s.now?.files ?? [] } : got.now;
      if (s.isDraft) keepDraft(props.folder, { kind: "ready", now: s.now });
      if (got.saved) {
        s.deleted = null;
        s.putBack = null;
        s.editing = -1;
        s.adding = -1;
        s.draft = "";
        s.whole = null;
        return got.before;
      }
      if (change.do === "whole") {
        s.notice = "This file changed in another program while you were writing, so nothing was saved. Your text is still here. Saving again replaces what the other program wrote.";
      } else if (change.do === "delete") {
        s.notice = "This file changed in another program, so nothing was deleted. This is what it says now.";
      } else {
        const home = draftHome(got.now.open.groups, at.heading, at.was);
        s.editing = home.editing ? home.editing.start : -1;
        s.adding = home.editing ? -1 : (home.addAt ?? 0);
        s.notice = `This file changed in another program while you were writing, so nothing was saved yet. Your words are still here. ${home.editing ? "Save" : "Add"} puts them in the newer file.`;
      }
    } catch (e) {
      s.trouble = String(e);
    } finally {
      s.busy = false;
    }
    return null;
  });

  const answer = $(async (which: "keep" | "other") => {
    if (!s.now?.news || s.busy) return;
    s.busy = true;
    s.trouble = "";
    s.notice = "";
    try {
      const got = await answerInstructionsNews(props.folder, s.now, which);
      s.now = got.now;
      s.editing = -1;
      s.adding = -1;
      s.whole = null;
      s.deleted = null;
      s.putBack = got.saved && which === "other" ? got.before : null;
      if (!got.saved) s.notice = "This file changed again just now, so nothing was done. This is what it says now.";
    } catch (e) {
      s.trouble = String(e);
    } finally {
      s.busy = false;
    }
  });

  /** Words being written are not dropped for another field. */
  const held = $(() => {
    const was = s.now?.open.groups.flatMap((g) => g.pieces).find((p) => p.start === s.editing)?.text ?? "";
    if ((s.editing < 0 && s.adding < 0) || !s.draft.trim() || s.draft.trim() === was.trim()) return false;
    s.notice = "Save or cancel what you are writing first.";
    field.value?.focus();
    return true;
  });

  const startEdit = $(async (p: InstructionPiece) => {
    if (await held()) return;
    s.adding = -1;
    s.draft = p.text;
    s.editing = p.start;
    s.notice = "";
    s.trouble = "";
  });

  const startAdd = $(async (at: number) => {
    if (await held()) return;
    s.editing = -1;
    s.draft = "";
    s.adding = at;
    s.notice = "";
    s.trouble = "";
  });

  const remove = $(async (g: InstructionGroup, p: InstructionPiece) => {
    const heading = g.heading;
    const index = g.pieces.findIndex((x) => x.start === p.start);
    const before = await apply({ do: "delete", start: p.start, end: p.end }, { heading, was: p.text });
    if (before !== null) s.deleted = { heading, at: index, before, text: p.text };
  });

  const undo = $(async () => {
    const d = s.deleted;
    if (!d || s.busy || (await held()) || (await apply({ do: "whole", text: d.before }, { heading: d.heading, was: null })) !== null || s.trouble || !s.now) return;
    // The file says something newer: the words go in as new ones there.
    s.deleted = null;
    s.draft = d.text;
    s.editing = -1;
    s.adding = draftHome(s.now.open.groups, d.heading, null).addAt ?? 0;
    s.notice = "This file changed in another program meanwhile. The words you deleted are here: Add puts them in the newer file.";
  });

  /** What was there before "Use the other one": back, if nothing newer is. */
  const putBack = $(async () => {
    const text = s.putBack;
    if (text === null || s.busy || (await apply({ do: "whole", text }, { heading: "", was: null })) !== null || s.trouble) return;
    s.notice = "This file changed in another program meanwhile, so nothing was put back. This is what it says now. Undo again replaces that.";
  });

  /** Another of the project's files, when nothing is being written. */
  const openOther = $(async (path?: string) => {
    if (s.whole !== null && s.whole !== s.now?.open.text) {
      s.notice = "Save or cancel what you are writing first.";
      return;
    }
    if (!(await held())) await load(path);
  });

  const onKeys = $(async (e: KeyboardEvent) => {
    if (e.key === "Escape" && !(await held())) void close();
  });

  const now = s.now;
  if (!now) {
    return s.trouble ? (
      <p class="text-sm text-[var(--text-secondary)]" data-testid="instructions-trouble">
        {s.trouble}
      </p>
    ) : (
      <div />
    );
  }

  const open = now.open;
  const groups = groupsToShow(open.groups);
  const empty = open.count === 0 && !open.text.trim();
  // Its group is gone from the page with it: the way back stands by itself.
  const deletedAlone = s.whole === null && !!s.deleted && ((empty && s.adding < 0) || !groups.some((g) => g.heading === s.deleted!.heading));
  const others = now.files.filter((f) => f.path !== open.path && !f.ignored);
  const isMain = !now.files.length || now.files.some((f) => f.main && f.path === open.path) || empty;

  return (
    <div class="flex flex-col gap-5" data-testid="project-instructions">
      <div class="flex flex-wrap items-center gap-3">
        {s.isDraft && (
          <span class="text-sm font-semibold text-amber-700 dark:text-amber-400" data-testid="instructions-is-draft">
            Draft, not saved yet
          </span>
        )}
        <span class="min-w-0 truncate font-mono text-sm text-[var(--text-muted)]" data-testid="instructions-file">
          {(!empty || open.fingerprint) && open.name}
          {!empty && ` · ${instructionCount(open.count)}`}
        </span>
        <span class="ml-auto flex items-center gap-4">
          {!isMain && (
            <button type="button" class={LINK} data-testid="instructions-main" onClick$={() => openOther()}>
              Show this project's own
            </button>
          )}
          {open.editable && !empty && s.whole === null && (
            <LiquidMetalButton
              variant="secondary"
              class="px-4 py-2 text-sm"
              testId="instructions-as-text"
              onClick$={async () => {
                if (await held()) return;
                s.editing = -1;
                s.adding = -1;
                s.notice = "";
                s.trouble = "";
                s.whole = open.text;
              }}
            >
              Edit as text
            </LiquidMetalButton>
          )}
        </span>
      </div>

      {open.ignored && (
        <p class="text-sm text-[var(--text-secondary)]" data-testid="instructions-ignored">
          Git is set to ignore this file, so your AIs are not given it.
        </p>
      )}
      {!open.editable && (
        <p class="text-sm text-[var(--text-secondary)]" data-testid="instructions-read-only">
          This file is outside the project, so it can be read here but not changed.
        </p>
      )}
      {s.notice && (
        <p role="status" class="text-sm text-[var(--text-primary)]" data-testid="instructions-notice">
          {s.notice}
        </p>
      )}
      {s.trouble && (
        <p role="alert" class="text-sm text-red-500" data-testid="instructions-trouble">
          {s.trouble}
        </p>
      )}

      {s.putBack !== null && s.whole === null && (
        <p role="status" class="flex items-center gap-4 text-sm text-[var(--text-secondary)]" data-testid="instructions-put-back">
          Done. This is what the file says now.
          <button type="button" class={LINK} data-testid="instructions-put-back-undo" onClick$={putBack}>
            Undo
          </button>
        </p>
      )}
      {deletedAlone && (
        <p role="status" class="flex items-center gap-4 text-sm text-[var(--text-secondary)]" data-testid="instruction-deleted">
          Instruction deleted.
          <button type="button" class={LINK} data-testid="instruction-undo" onClick$={undo}>
            Undo
          </button>
        </p>
      )}

      {now.news && s.whole === null && <ChangedNotice news={now.news} readOnly={!open.editable} busy={s.busy || s.editing >= 0 || s.adding >= 0} onAnswer$={answer} />}

      {s.whole !== null ? (
        <div>
          <textarea
            ref={field}
            aria-label="The whole file"
            data-testid="instructions-text"
            spellcheck={false}
            class={`${FIELD} min-h-[60vh] font-mono text-sm`}
            value={s.whole}
            onInput$={(_, el) => (s.whole = el.value)}
          />
          <div class="mt-3 flex justify-between gap-3">
            <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="instructions-text-cancel" onClick$={() => ((s.whole = null), (s.notice = ""), (s.trouble = ""))}>
              Cancel
            </LiquidMetalButton>
            <LiquidMetalButton class="px-4 py-2 text-sm" testId="instructions-text-save" disabled={s.busy} onClick$={() => apply({ do: "whole", text: s.whole ?? "" }, { heading: "", was: null })}>
              {s.isDraft ? "Keep in the draft" : "Save"}
            </LiquidMetalButton>
          </div>
        </div>
      ) : empty && s.adding < 0 ? (
        <NothingYet writing={s.writing} canDraft={!!s.drafter && open.editable} onWrite$={() => startAdd(0)} onDraft$={draft} onStop$={$(() => cancelDraft(props.folder))} />
      ) : (
        (groups.length ? groups : [{ heading: "", at: 0, pieces: [] } as InstructionGroup]).map((g, gi) => (
          <section key={`${gi}-${g.heading}`} class={`${CARD} px-6 py-5`} data-testid="instruction-group">
            {g.heading && <h3 class="mb-2 font-semibold text-[var(--text-primary)]">{g.heading}</h3>}
            <ul class="m-0 list-none p-0">
              {g.pieces.map((p, pi) => (
                <li key={`${p.start}-${p.text}`} class="border-b border-[var(--border-subtle)] last:border-b-0">
                  {s.deleted && s.deleted.heading === g.heading && s.deleted.at === pi && (
                    <div class="flex items-center gap-4 border-b border-[var(--border-subtle)] py-3 text-sm text-[var(--text-secondary)]" data-testid="instruction-deleted">
                      Instruction deleted.
                      <button type="button" class={LINK} data-testid="instruction-undo" onClick$={undo}>
                        Undo
                      </button>
                    </div>
                  )}
                  {s.editing === p.start ? (
                    <div class="py-3">
                      <textarea
                        ref={field}
                        aria-label="Instruction"
                        data-testid="instruction-field"
                        rows={Math.min(12, Math.max(2, p.text.split("\n").length + 1))}
                        class={`${FIELD} ${p.kind === "code" ? "font-mono text-sm" : ""}`}
                        value={s.draft}
                        onInput$={(_, el) => (s.draft = el.value)}
                        onKeyDown$={onKeys}
                      />
                      <div class="mt-3 flex justify-between gap-3">
                        <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="instruction-cancel" onClick$={close}>
                          Cancel
                        </LiquidMetalButton>
                        <LiquidMetalButton
                          class="px-4 py-2 text-sm"
                          testId="instruction-save"
                          disabled={s.busy || !s.draft.trim()}
                          onClick$={() => apply({ do: "edit", start: p.start, end: p.end, text: s.draft }, { heading: g.heading, was: p.text })}
                        >
                          Save
                        </LiquidMetalButton>
                      </div>
                    </div>
                  ) : (
                    <div class="flex items-start gap-3 py-3" data-testid="instruction">
                      <span class={`min-w-0 flex-1 whitespace-pre-wrap break-words text-[var(--text-primary)] ${p.kind === "code" ? "font-mono text-[13px]" : "text-[15px]"}`}>{p.text}</span>
                      {open.editable && (
                        <span class="-my-1 flex shrink-0">
                          <button type="button" class={ICON} aria-label={`Edit: ${p.text.slice(0, 60)}`} title="Edit" data-testid="instruction-edit" onClick$={() => startEdit(p)}>
                            <LuPencil class="h-4 w-4" aria-hidden="true" />
                          </button>
                          <button type="button" class={ICON} aria-label={`Delete: ${p.text.slice(0, 60)}`} title="Delete" data-testid="instruction-delete" disabled={s.busy} onClick$={() => remove(g, p)}>
                            <LuTrash2 class="h-4 w-4" aria-hidden="true" />
                          </button>
                        </span>
                      )}
                    </div>
                  )}
                </li>
              ))}
            </ul>
            {s.deleted && s.deleted.heading === g.heading && s.deleted.at >= g.pieces.length && (
              <div class="flex items-center gap-4 py-3 text-sm text-[var(--text-secondary)]" data-testid="instruction-deleted">
                Instruction deleted.
                <button type="button" class={LINK} data-testid="instruction-undo" onClick$={undo}>
                  Undo
                </button>
              </div>
            )}
            {open.editable &&
              (s.adding === g.at ? (
                <div class="pt-3">
                  <textarea
                    ref={field}
                    aria-label="New instruction"
                    data-testid="instruction-field"
                    rows={2}
                    placeholder="For example: Run the tests before you finish"
                    class={FIELD}
                    value={s.draft}
                    onInput$={(_, el) => (s.draft = el.value)}
                    onKeyDown$={onKeys}
                  />
                  <div class="mt-3 flex justify-between gap-3">
                    <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="instruction-cancel" onClick$={close}>
                      Cancel
                    </LiquidMetalButton>
                    <LiquidMetalButton
                      class="px-4 py-2 text-sm"
                      testId="instruction-save"
                      disabled={s.busy || !s.draft.trim()}
                      onClick$={() => apply({ do: "add", at: g.at, text: s.draft }, { heading: g.heading, was: null })}
                    >
                      Add
                    </LiquidMetalButton>
                  </div>
                </div>
              ) : (
                <button type="button" class={`${LINK} mt-3`} data-testid="instruction-add" onClick$={() => startAdd(g.at)}>
                  <LuPlus class="h-4 w-4" aria-hidden="true" />
                  Add instruction
                </button>
              ))}
          </section>
        ))
      )}

      {s.isDraft && s.whole === null && (
        <div class="flex flex-wrap justify-between gap-3" data-testid="instructions-draft-foot">
          <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="instructions-draft-discard" disabled={s.busy} onClick$={discard}>
            Discard
          </LiquidMetalButton>
          <LiquidMetalButton class="px-4 py-2 text-sm" testId="instructions-draft-save" disabled={s.busy || s.editing >= 0 || s.adding >= 0} onClick$={saveDraft}>
            Save instructions
          </LiquidMetalButton>
        </div>
      )}

      {s.whole === null && isMain && !s.isDraft && <KeptRules folder={props.folder} inFile={open.groups.flatMap((g) => g.pieces.map((p) => p.text))} />}

      {s.whole === null && others.length > 0 && isMain && !s.isDraft && (
        <section class={`${CARD} px-6 py-5`} data-testid="instructions-others">
          <p class="text-sm text-[var(--text-secondary)]">Your AIs also follow {others.length === 1 ? "another file" : "other files"} here:</p>
          <ul class="m-0 mt-2 list-none p-0">
            {others.map((f) => (
              <li key={f.path} class="flex items-center gap-4 py-1.5">
                <span class="min-w-0 truncate font-mono text-sm text-[var(--text-primary)]">{f.name}</span>
                <button type="button" class={`${LINK} ml-auto shrink-0`} data-testid="instructions-open-other" onClick$={() => openOther(f.path)}>
                  Open
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
});
