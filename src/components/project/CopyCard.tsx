/** Above the message box while a conversation works in a copy of the
 *  project: what changed there, and the two ways it ends. */
import { $, component$, useSignal, useStore, useVisibleTask$, type QRL } from "@builder.io/qwik";
import { LuCheck } from "@qwikest/icons/lucide";
import LiquidMetalButton from "../LiquidMetalButton";
import ConfirmModal from "../ConfirmModal";
import { said } from "../../utils/said";
import {
  COPY_CHANGED_EVENT, bothLine, bothWords, bringIn, broughtLine, chooseVersion, copyNow, copyTrouble, putTogether, staysLine, togetherAsk, undoBringIn, undoneLine, waitingLine,
  type BroughtNote, type CopyChange, type WorkCopy,
} from "../../utils/projectCopy";

export interface CopyCardProps {
  copy: WorkCopy;
  /** A turn is running: the card waits for its end. */
  busy: boolean;
  /** The copy goes, and the conversation works in a new one. */
  onDiscard$: QRL<() => Promise<void>>;
  /** Ask the AI to make one of two versions. */
  onAsk$: QRL<(text: string) => void>;
  /** Changes came into the project, or went back out: kept with the
   *  conversation, so the project's changes name them. */
  onBrought$: QRL<(note: BroughtNote) => void>;
}

interface State {
  changes: CopyChange[];
  behind: string[];
  top: string;
  /** "both": the person pressed Bring changes in, and some were changed in both. */
  stage: "waiting" | "both" | "unfinished";
  /** Not text, or deleted in one of the two: one of them has to be chosen. */
  choose: string[];
  unfinished: string[];
  line: string;
  undo: boolean;
  trouble: string;
}

const Lines = component$<{ change: CopyChange }>(({ change: { kind, lines } }) => {
  if (kind === "new") return <span>New</span>;
  if (kind === "deleted") return <span class="text-red-600 dark:text-red-400">Deleted</span>;
  if (!lines) return <span>Changed</span>;
  return (
    <span class="whitespace-nowrap">
      <span class="text-green-700 dark:text-green-400">+{lines[0]}</span> <span class="text-red-600 dark:text-red-400">-{lines[1]}</span>
    </span>
  );
});

export const CopyCard = component$<CopyCardProps>((props) => {
  const s = useStore<State>({ changes: [], behind: [], top: "", stage: "waiting", choose: [], unfinished: [], line: "", undo: false, trouble: "" });
  const working = useSignal(false);
  const sure = useSignal(false);

  const look = $(async () => {
    try {
      const now = await copyNow(props.copy.id);
      s.changes = now.changes;
      s.behind = now.staysBehind;
      s.top = now.top;
      if (!now.changes.some((c) => c.both) && s.stage === "both") s.stage = "waiting";
      // After a restart, what came in last can still be undone.
      if (!now.changes.length && now.cameIn && !s.line) {
        s.line = broughtLine(now.cameIn);
        s.undo = true;
      }
    } catch (e) {
      s.trouble = copyTrouble(e);
    }
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(
    ({ track, cleanup }) => {
      track(() => props.copy.id);
      if (track(() => props.busy)) {
        // The next turn began: what was said about the last one is over.
        Object.assign(s, { stage: "waiting", choose: [], unfinished: [], line: "", undo: false, trouble: "" });
        return;
      }
      void look();
      // The person may have changed a file in their own program meanwhile.
      window.addEventListener("focus", look);
      window.addEventListener(COPY_CHANGED_EVENT, look);
      cleanup(() => {
        window.removeEventListener("focus", look);
        window.removeEventListener(COPY_CHANGED_EVENT, look);
      });
    },
    { strategy: "document-ready" },
  );

  const act = $(async (what: () => Promise<void>) => {
    if (working.value) return;
    working.value = true;
    s.trouble = "";
    try {
      await what();
      await look();
    } catch (e) {
      await look();
      s.trouble = copyTrouble(e);
    }
    working.value = false;
  });

  const pick = $((path: string, mine: boolean) =>
    act(async () => {
      await chooseVersion(props.copy.id, path, mine);
      s.choose = s.choose.filter((p) => p !== path);
    }),
  );
  const bring = $(() =>
    act(async () => {
      const b = await bringIn(props.copy.id);
      if (b.is === "done") {
        // The card goes as the line comes, not when the copy was looked at again.
        Object.assign(s, { stage: "waiting", line: broughtLine(b.files), undo: b.files > 0, changes: [] });
        if (b.files) void props.onBrought$({ copy: props.copy.id, files: b.prints });
      }
      else if (b.is === "both") {
        // Which ones, before the card says so.
        await look();
        s.stage = "both";
      }
      else Object.assign(s, { stage: "unfinished", unfinished: b.files });
    }),
  );
  const together = $(() =>
    act(async () => {
      const t = await putTogether(props.copy.id);
      s.choose = t.choose;
      if (t.marked.length) props.onAsk$(togetherAsk(t.marked));
    }),
  );
  const finish = $(() => props.onAsk$(togetherAsk(s.unfinished)));
  const undo = $(() =>
    act(async () => {
      const u = await undoBringIn(props.copy.id);
      Object.assign(s, { line: undoneLine(u.files, u.left), undo: false });
      void props.onBrought$({ copy: props.copy.id, files: u.left.map((path) => [path, null]), undone: true });
    }),
  );

  const show = $(async () => {
    const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
    await revealItemInDir(`${s.top}/${s.behind[0].replace(/\/$/, "")}`).catch((e) => (s.trouble = said("The folder could not be opened.", e)));
  });

  const quiet = "px-1 text-sm text-[var(--text-muted)]";
  const plain = <p class={quiet} data-testid="copy-quiet">Working on a copy of the project. Your own files stay as they are.</p>;
  if (props.busy) return <div class="mx-auto mb-3 w-full max-w-3xl">{plain}</div>;
  const both = s.changes.filter((c) => c.both);
  const asking = s.stage === "both" && both.length > 0;
  const shown = asking ? both : s.changes;
  return (
    <div class="mx-auto mb-3 flex w-full max-w-3xl flex-col gap-3" data-testid="copy-area">
      {!s.line && !shown.length && !s.trouble && plain}
      {s.line && (
        <p role="status" class="flex flex-wrap items-center gap-x-3 gap-y-1 px-1 text-sm text-[var(--text-secondary)]" data-testid="copy-line">
          <LuCheck class="h-4 w-4 shrink-0 text-green-600 dark:text-green-400" />
          <span class="min-w-0 break-words">{s.line}</span>
          {s.undo && (
            <button type="button" class="font-medium text-[var(--highlight-solid)] hover:underline" disabled={working.value} onClick$={undo} data-testid="copy-undo">
              Undo
            </button>
          )}
        </p>
      )}
      {shown.length > 0 && (
        <section class={`rounded-2xl border bg-[var(--bg-card)] px-5 py-4 ${asking || s.stage === "unfinished" ? "border-amber-500/70" : "border-[var(--border-subtle)]"}`} data-testid="copy-card" data-stage={asking ? "both" : s.stage === "both" ? "waiting" : s.stage}>
          <h2 class="text-base font-semibold text-[var(--text-primary)]">
            {asking ? (both.length === 1 ? "You changed one of these files too" : "You changed some of these files too") : s.stage === "unfinished" ? "Not put together yet" : "Working on a copy"}
          </h2>
          <p class="mt-0.5 text-sm text-[var(--text-secondary)]" data-testid="copy-says">
            {asking
              ? bothLine(both.length, s.changes.length - both.length)
              : s.stage === "unfinished"
                ? `Nothing was brought in. ${s.unfinished.join(", ")} still ${s.unfinished.length === 1 ? "holds" : "hold"} both versions.`
                : waitingLine(s.changes.length)}
          </p>
          {s.stage !== "unfinished" && (
            <ul class="m-0 mt-3 max-h-44 list-none overflow-y-auto p-0">
              {shown.map((c) => (
                <li key={c.path} class="flex items-center gap-3 border-t border-[var(--border-subtle)] py-2 text-sm text-[var(--text-secondary)]" data-testid="copy-file">
                  <span class="min-w-0 flex-1 break-all font-mono text-[13px] text-[var(--text-primary)]">{c.path}</span>
                  {asking && s.choose.includes(c.path) ? (
                    <span class="flex shrink-0 gap-3">
                      <button type="button" class="font-medium text-[var(--highlight-solid)] hover:underline" disabled={working.value} onClick$={() => pick(c.path, true)} data-testid="copy-keep-mine">
                        {bothWords(c).mine}
                      </button>
                      <button type="button" class="font-medium text-[var(--highlight-solid)] hover:underline" disabled={working.value} onClick$={() => pick(c.path, false)} data-testid="copy-take-this">
                        {bothWords(c).here}
                      </button>
                    </span>
                  ) : asking ? (
                    <span class="shrink-0">{bothWords(c).says}</span>
                  ) : (
                    <Lines change={c} />
                  )}
                </li>
              ))}
            </ul>
          )}
          {asking && (
            <p class="mt-2 text-sm text-[var(--text-secondary)]">
              {s.choose.length ? "These cannot be put together. Choose which one to keep." : "Your AI can put the two together in the copy. You see the result before it comes in."}
            </p>
          )}
          <div class="mt-4 flex flex-wrap justify-between gap-3">
            <LiquidMetalButton
              variant="secondary"
              class="px-4 py-2 text-sm"
              testId={asking || s.stage === "unfinished" ? "copy-not-now" : "copy-discard"}
              disabled={working.value}
              onClick$={() => {
                if (asking || s.stage === "unfinished") Object.assign(s, { stage: "waiting", choose: [], unfinished: [] });
                else sure.value = true;
              }}
            >
              {asking || s.stage === "unfinished" ? "Not now" : "Discard"}
            </LiquidMetalButton>
            {asking
              ? !s.choose.length && (
                  <LiquidMetalButton class="px-4 py-2 text-sm" testId="copy-together" disabled={working.value} onClick$={together}>
                    Put them together
                  </LiquidMetalButton>
                )
              : s.stage === "unfinished"
                ? (
                  <LiquidMetalButton class="px-4 py-2 text-sm" testId="copy-together" disabled={working.value} onClick$={finish}>
                    Put them together
                  </LiquidMetalButton>
                )
                : (
                  <LiquidMetalButton class="px-4 py-2 text-sm" testId="copy-bring-in" disabled={working.value} onClick$={bring}>
                    Bring changes in
                  </LiquidMetalButton>
                )}
          </div>
        </section>
      )}
      {s.behind.length > 0 && (
        <p class="flex flex-wrap items-baseline gap-x-3 px-1 text-sm text-[var(--text-secondary)]" data-testid="copy-stays-behind">
          <span class="min-w-0 break-words">{staysLine(s.behind)}</span>
          <button type="button" class="font-medium text-[var(--highlight-solid)] hover:underline" onClick$={show} data-testid="copy-show-folder">
            Show in folder
          </button>
        </p>
      )}
      {s.trouble && <p role="alert" class="px-1 text-sm text-red-500" data-testid="copy-trouble">{s.trouble}</p>}
      <ConfirmModal
        isOpen={sure.value}
        testId="copy-discard-confirm"
        title="Discard these changes?"
        message={`What changed in the copy is deleted (${s.changes.length + s.behind.length} ${s.changes.length + s.behind.length === 1 ? "file" : "files"}). Your own files stay as they are. This cannot be undone.`}
        confirmLabel="Discard"
        cancelLabel="Keep them"
        variant="danger"
        busy={working.value}
        onConfirm$={$(async () => {
          working.value = true;
          try {
            await props.onDiscard$();
            s.changes = [];
            s.behind = [];
          } catch (e) {
            s.trouble = copyTrouble(e);
          }
          working.value = false;
          sure.value = false;
        })}
        onCancel$={$(() => {
          sure.value = false;
        })}
      />
    </div>
  );
});
