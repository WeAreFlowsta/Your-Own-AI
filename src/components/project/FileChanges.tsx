/** One file: each change to it, who did it, for whom, and what was asked,
 *  given, allowed and checked. */
import { $, component$, useSignal, useVisibleTask$ } from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import { LuChevronDown, LuInfo } from "@qwikest/icons/lucide";
import LiquidMetalButton from "../LiquidMetalButton";
import { ExportChangeModal } from "./ExportChangeModal";
import { exportChange, type ChangeExport } from "../../utils/exportChange";
import { describeSignError } from "../../utils/exportConversation";
import { choosePageProject, projectName } from "../../utils/projectInstructions";
import { formatModelDisplayName } from "../../utils/modelNameFormatter";
import { keptReview, reviewTitle } from "../../utils/review";
import {
  allowedBy, changesSeen, checkAfter, checkWords, doneWhile, gapLine, howLine, instructionsGivenLine, largeFile, readChanges, readTurn, stateLine, whenDone, workedBy,
  type FileChanged, type FileHistory, type TurnShown,
} from "../../utils/projectHistory";


export const FileChanges = component$<{ folder: string; path: string }>(({ folder, path }) => {
  const nav = useNavigate();
  const file = useSignal<FileHistory | null>(null);
  const looked = useSignal(false);
  const trouble = useSignal(false);
  /** The one that is open, by its reply. */
  const open = useSignal("");
  const turns = useSignal<Record<string, TurnShown | null>>({});
  /** The one whose export is being chosen, and what came of the last. */
  const exporting = useSignal<FileChanged | null>(null);
  const exported = useSignal<{ reply: string; says: string } | null>(null);

  const readIn = $(async (c: FileChanged) => {
    const turn = await readTurn(c).catch((e) => {
      console.warn("[changes] the turn could not be read:", e);
      return null;
    });
    turns.value = { ...turns.value, [c.reply]: turn };
  });
  const show = $(async (c: FileChanged) => {
    open.value = open.value === c.reply ? "" : c.reply;
    if (!turns.value[c.reply]) await readIn(c);
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(
    async ({ track, cleanup }) => {
      let here = true;
      cleanup(() => (here = false));
      const [at, name] = [track(() => folder), track(() => path)];
      const take = (all: FileHistory[] | null) => {
        file.value = all?.find((f) => f.path === name) ?? null;
        const newest = file.value?.changes[0];
        if (newest && !open.value) void show(newest);
      };
      take(changesSeen(at));
      const now = await readChanges(at).catch((e) => {
        console.warn("[changes] not read:", e);
        return null;
      });
      if (!here) return;
      if (now) take(now);
      trouble.value = !now;
      looked.value = true;
      // What was asked stands on the closed ones too.
      for (const c of file.value?.changes.slice(1, 50) ?? []) {
        if (!here) return;
        if (!(c.reply in turns.value)) await readIn(c);
      }
    },
    { strategy: "document-ready" },
  );

  const openConversation = $(async (c: FileChanged) => {
    sessionStorage.setItem("resume-conversation", JSON.stringify({ hash: c.conversation, agentKey: c.agentKey, seq: c.seq }));
    await nav("/chat/");
  });
  const openInstructions = $(async () => {
    choosePageProject(folder);
    await nav("/project-instructions/");
  });

  const save = $(async (options: ChangeExport, sign: boolean) => {
    const c = exporting.value;
    const turn = c && turns.value[c.reply];
    exporting.value = null;
    if (!c || !turn) return;
    exported.value = { reply: c.reply, says: sign ? "Waiting for your Vault" : "Saving" };
    const says = await exportChange(c, turn, projectName(folder), formatModelDisplayName, options, sign).then(
      (res) => (res.signed ? `Signed and saved to ${res.path}` : res.signError ? `Saved to ${res.path}, not signed. ${describeSignError(res.signError)}` : `Saved to ${res.path}`),
      (e) => `It could not be saved. ${String(e)}`,
    );
    exported.value = { reply: c.reply, says };
  });

  const f = file.value;
  if (!f) {
    return (
      <p role="status" class="text-sm text-[var(--text-secondary)]" data-testid="file-changes-none">
        {!looked.value ? "Reading this file's changes" : trouble.value ? "This file's changes could not be read just now. Open this page again in a moment." : "No change to this file is known here."}
      </p>
    );
  }
  const line = stateLine(f);
  return (
    <div class="flex flex-col gap-3.5">
      {line && (
        <p class={`flex items-center gap-3 text-sm ${f.state === "undone" ? "text-[var(--text-secondary)]" : "text-amber-700 dark:text-amber-400"}`} data-testid="file-changes-state">
          <LuInfo class="h-4 w-4 shrink-0" />
          {line}
        </p>
      )}
      {f.changes.map((c) => {
        const isOpen = open.value === c.reply;
        const turn = turns.value[c.reply];
        const allowed = turn ? allowedBy(turn, path, c.mine) : "";
        const check = turn ? checkAfter(turn) : null;
        const large = largeFile(c.now ?? c.was);
        const gap = turn ? gapLine(turn.record) : "";
        const review = turn ? keptReview(turn.review) : undefined;
        const given = turn ? instructionsGivenLine(turn.record) : "";
        const aside = c.undone ? "Undone" : c.fromBefore ? "From before changes were recorded one by one" : (turn?.asked ?? "").split("\n")[0];
        const row = "flex gap-3.5 py-1.5 text-sm";
        const name = "w-40 shrink-0 text-[var(--text-secondary)]";
        const value = "min-w-0 flex-1 break-words text-[var(--text-primary)]";
        const link = "shrink-0 font-medium text-[var(--highlight-solid)] hover:underline";
        return (
          <section key={c.reply} class="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-card)] px-5 py-4" data-testid="file-change" data-open={isOpen}>
            <button type="button" aria-expanded={isOpen} class="flex w-full items-center gap-3.5 text-left" onClick$={() => show(c)} data-testid="file-change-head">
              <h2 class="shrink-0 text-base font-semibold text-[var(--text-primary)]">
                {doneWhile(c)}, {whenDone(c.at)}
              </h2>
              <span class="min-w-0 flex-1 truncate text-right text-sm text-[var(--text-secondary)]">{!isOpen || c.undone || c.fromBefore ? aside : ""}</span>
              <LuChevronDown class={`h-4 w-4 shrink-0 text-[var(--text-secondary)] transition-transform ${isOpen ? "rotate-180" : ""}`} />
            </button>
            {isOpen && turn && (
              <div class="mt-2.5" data-testid="file-change-facts">
                <div class={row}>
                  <span class={name}>{c.mine ? "You asked" : "Asked by another person"}</span>
                  <span class={`${value} line-clamp-3 whitespace-pre-line`} data-testid="change-asked">{turn.asked || "Not known"}</span>
                  <button type="button" class={link} onClick$={() => openConversation(c)} data-testid="change-open-conversation">
                    Open
                  </button>
                </div>
                <div class={row}>
                  <span class={name}>What changed</span>
                  <span class={value} data-testid="change-what">
                    {c.how === "edited" && c.lines ? (
                      <>
                        <span class="text-green-700 dark:text-green-400">+{c.lines[0]}</span> <span class="text-red-600 dark:text-red-400">-{c.lines[1]}</span> lines
                      </>
                    ) : (
                      howLine(c)
                    )}
                    {c.copy ? ". Done in a copy, then brought in" : ""}
                    {large ? `. ${large}` : ""}
                  </span>
                </div>
                {allowed && (
                  <div class={row}>
                    <span class={name}>Allowed by</span>
                    <span class={value} data-testid="change-allowed">{allowed}</span>
                  </div>
                )}
                {given && (
                  <div class={row}>
                    <span class={name}>Instructions given</span>
                    <span class={value} data-testid="change-instructions">{given}</span>
                    {!!turn.record?.instructions?.length && (
                      <button type="button" class={link} onClick$={openInstructions} data-testid="change-open-instructions">
                        Open
                      </button>
                    )}
                  </div>
                )}
                <div class={row}>
                  <span class={name}>The work was done by</span>
                  <span class={value} data-testid="change-model">{workedBy(turn, formatModelDisplayName)}</span>
                </div>
                {check && (
                  <div class={row}>
                    <span class={name}>Check afterward</span>
                    <span class={value} data-testid="change-check">
                      <code class="font-mono text-[13px]">{check.command}</code> {checkWords(check)}
                    </span>
                  </div>
                )}
                {review && (
                  <div class={row}>
                    <span class={name}>Review</span>
                    <span class={value} data-testid="change-review">
                      {reviewTitle(review.review)}, by {review.review.by.name ?? formatModelDisplayName(review.review.by.model)}
                    </span>
                  </div>
                )}
                {turn.record && (
                  <div class="mt-3 flex items-center justify-end gap-4">
                    {exported.value?.reply === c.reply && <p role="status" class="min-w-0 flex-1 break-words text-sm text-[var(--text-secondary)]" data-testid="change-exported">{exported.value.says}</p>}
                    <LiquidMetalButton variant="secondary" class="shrink-0 px-4 py-2 text-sm" testId="change-export" onClick$={() => (exporting.value = c)}>
                      Export this record
                    </LiquidMetalButton>
                  </div>
                )}
                {gap && <p class="mt-1.5 text-sm text-[var(--text-secondary)]" data-testid="change-gap">{gap}</p>}
                {c.newer && <p class="mt-1.5 text-sm text-[var(--text-muted)]">Recorded by a newer version of the app, so some of it may not be shown.</p>}
              </div>
            )}
            {isOpen && turn === null && <p class="mt-2.5 text-sm text-[var(--text-secondary)]">This one could not be read just now.</p>}
          </section>
        );
      })}
      {exporting.value && (
        <ExportChangeModal
          files={turns.value[exporting.value.reply]?.record?.files.length ?? 1}
          onClose$={$(() => {
            exporting.value = null;
          })}
          onExport$={save}
        />
      )}
    </div>
  );
});
