/** The result of "Review changes" under the reply it is about: what was not
 *  followed and what could not be told are open, what was followed is
 *  folded, then the mistakes. */
import { $, component$, useComputed$, useSignal, useVisibleTask$ } from "@builder.io/qwik";
import { LuCheck, LuChevronDown, LuHelpCircle, LuListChecks, LuX } from "@qwikest/icons/lucide";
import LiquidMetalButton from "./LiquidMetalButton";
import { formatModelDisplayName } from "../utils/modelNameFormatter";
import { allClear, closeReview, fixWords, openReview, placeWords, REVIEW_ASK_EVENT, REVIEW_EVENT, REVIEW_FIX_EVENT, reviewBy, reviewOf, reviewTitle, runningLine, seedReview, stopReview, toFix, waitWords, type KeptReview, type ReviewPlace, type ReviewState } from "../utils/review";

const nameOf = (model: string) => (/\.gguf$/i.test(model) ? formatModelDisplayName(model) : model.replace(/^(online|external):/, ""));
const RED = "text-red-600 dark:text-red-400";
const AMBER = "text-amber-700 dark:text-amber-400";

const Finding = component$<{ bad: boolean; word: string; text: string; why?: string; place: ReviewPlace | null }>(({ bad, word, text, why, place }) => (
  <div class="flex gap-3 border-t border-[var(--border-subtle)] py-3" data-testid="review-finding">
    <span class={`mt-0.5 shrink-0 ${bad ? RED : AMBER}`}>{bad ? <LuX class="h-4 w-4" /> : <LuHelpCircle class="h-4 w-4" />}</span>
    <div class="min-w-0 flex-1">
      <p class="text-sm text-[var(--text-primary)]">{text}</p>
      <p class="mt-0.5 text-sm text-[var(--text-secondary)]">
        <span class={`font-semibold ${bad ? RED : AMBER}`}>{word}.</span> {why}
        {place && <span class="ml-1.5 font-mono text-xs text-[var(--text-muted)]">{placeWords(place)}</span>}
      </p>
    </div>
  </div>
));

export const ReviewCard = component$<{ messageId: string; canFix: boolean; canRetry: boolean; kept?: KeptReview }>(({ messageId, canFix, canRetry, kept }) => {
  const state = useSignal<ReviewState | null>(null);
  const seconds = useSignal(0);
  const all = useSignal(false);

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track, cleanup }) => {
    const id = track(() => messageId);
    seedReview(id, track(() => kept));
    const read = () => {
      state.value = reviewOf(id);
    };
    const on = (e: Event) => (e as CustomEvent<string>).detail === id && read();
    read();
    window.addEventListener(REVIEW_EVENT, on);
    const tick = setInterval(() => {
      if (state.value?.kind === "running") seconds.value = Math.round((Date.now() - state.value.since) / 1000);
    }, 1000);
    cleanup(() => {
      window.removeEventListener(REVIEW_EVENT, on);
      clearInterval(tick);
    });
  }, { strategy: "document-ready" });

  const review = useComputed$(() => (state.value?.kind === "done" ? state.value.review : null));
  const fix = $(() => {
    if (review.value) window.dispatchEvent(new CustomEvent(REVIEW_FIX_EVENT, { detail: fixWords(review.value) }));
  });

  const s = state.value;
  if (!s) return null;
  const card = "!mt-4 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-card)] px-5 py-4 md:ml-10";
  if (s.kind === "running") {
    return (
      <section class={card} data-testid="review-running">
        <p class="text-sm text-[var(--text-primary)]" role="status">{runningLine(s.step, nameOf)}</p>
        <p class="mt-0.5 text-sm text-[var(--text-secondary)]">{waitWords(s.step, s.did)}</p>
        <div class="mt-4 flex items-center justify-between">
          <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="review-stop" onClick$={() => stopReview()}>Cancel</LiquidMetalButton>
          <span class="text-sm tabular-nums text-[var(--text-muted)]">{seconds.value < 60 ? `${seconds.value} s` : `${Math.floor(seconds.value / 60)} min ${seconds.value % 60} s`}</span>
        </div>
      </section>
    );
  }
  if (s.kind === "trouble") {
    return (
      <section class={card} data-testid="review-trouble">
        <p class="text-sm text-[var(--text-primary)]" role="alert">{s.words}</p>
        <div class="mt-3 flex justify-between gap-3">
          <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="review-close" onClick$={() => closeReview(messageId)}>Close</LiquidMetalButton>
          {canRetry && (
            <LiquidMetalButton class="px-4 py-2 text-sm" testId="review-again" onClick$={() => { window.dispatchEvent(new CustomEvent(REVIEW_ASK_EVENT, { detail: { id: messageId } })); }}>Try again</LiquidMetalButton>
          )}
        </div>
      </section>
    );
  }
  if (s.kind === "askOnline") {
    return (
      <section class={card} data-testid="review-ask-online">
        <p class="text-sm text-[var(--text-primary)]" role="alert">No model on this computer can check this. {s.name} can, online.</p>
        <p class="mt-0.5 text-sm text-[var(--text-secondary)]">The changed lines, your request and your project instructions would be sent to it.</p>
        <div class="mt-3 flex justify-between gap-3">
          <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="review-close" onClick$={() => closeReview(messageId)}>Cancel</LiquidMetalButton>
          {canRetry && (
            <LiquidMetalButton class="px-4 py-2 text-sm" testId="review-online" onClick$={() => { window.dispatchEvent(new CustomEvent(REVIEW_ASK_EVENT, { detail: { id: messageId, online: true } })); }}>Check online</LiquidMetalButton>
          )}
        </div>
      </section>
    );
  }
  const r = s.review;
  if (!s.open) {
    return (
      <button
        type="button"
        class="!mt-4 flex w-full items-center gap-2 text-left text-sm text-[var(--text-secondary)] hover:text-[var(--text-primary)] md:ml-10 md:w-auto"
        aria-expanded={false}
        data-testid="review-folded"
        onClick$={() => openReview(messageId)}
      >
        <LuListChecks class="h-4 w-4 shrink-0" />
        <span>{reviewTitle(r)}</span>
        <LuChevronDown class="h-4 w-4 shrink-0" />
      </button>
    );
  }
  if (allClear(r)) {
    return (
      <section class={`${card} flex items-start gap-3`} data-testid="review-card">
        <LuCheck class="mt-1 h-5 w-5 shrink-0 text-green-700 dark:text-green-400" />
        <div>
          <h3 class="text-base font-semibold text-[var(--text-primary)]" data-testid="review-title">{reviewTitle(r)}</h3>
          <p class="mt-0.5 text-sm text-[var(--text-secondary)]" data-testid="review-by">{reviewBy(r, s.did, nameOf)}</p>
        </div>
      </section>
    );
  }
  const not = r.instructions.filter((c) => c.verdict === "notFollowed");
  const unclear = r.instructions.filter((c) => c.verdict === "unclear");
  const followed = r.instructions.filter((c) => c.verdict === "followed");
  return (
    <section class={card} data-testid="review-card">
      <h3 class="text-lg font-semibold text-[var(--text-primary)]" data-testid="review-title">{reviewTitle(r)}</h3>
      <p class="mb-3 mt-0.5 text-sm text-[var(--text-secondary)]" data-testid="review-by">{reviewBy(r, s.did, nameOf)}</p>
      {not.map((c) => <Finding key={`n-${c.text}`} bad word="Not followed" text={c.text} why={c.why} place={c.place} />)}
      {unclear.map((c) => <Finding key={`u-${c.text}`} bad={false} word="Could not tell" text={c.text} why={c.why} place={c.place} />)}
      {followed.length > 0 && (
        <div class="border-t border-[var(--border-subtle)]">
          <button type="button" class="flex w-full items-center gap-3 py-3 text-left text-sm text-[var(--text-secondary)] hover:text-[var(--text-primary)]" aria-expanded={all.value} data-testid="review-followed" onClick$={() => { all.value = !all.value; }}>
            <LuCheck class="h-4 w-4 shrink-0 text-green-700 dark:text-green-400" />
            <span class="flex-1">{followed.length} followed</span>
            <LuChevronDown class={`h-4 w-4 transition-transform ${all.value ? "rotate-180" : ""}`} />
          </button>
          {all.value && (
            <ul class="pb-3 pl-7 text-sm text-[var(--text-primary)]">
              {followed.map((c) => <li key={c.text} class="py-1">{c.text}</li>)}
            </ul>
          )}
        </div>
      )}
      {r.mistakes.length > 0 && (
        <>
          {r.instructions.length > 0 && <h4 class="mb-2 mt-2 text-base font-semibold text-[var(--text-primary)]">Also found</h4>}
          {r.mistakes.map((m) => <Finding key={`m-${m.what}`} bad word="Mistake" text={m.what} place={m.place} />)}
        </>
      )}
      {r.unread.length > 0 && (
        <p class="border-t border-[var(--border-subtle)] py-3 text-sm text-[var(--text-secondary)]" data-testid="review-unread">
          Too much changed to read all of it. Not read: {r.unread.slice(0, 4).join(", ")}{r.unread.length > 4 ? ` and ${r.unread.length - 4} more` : ""}.
        </p>
      )}
      <div class="mt-3 flex items-center justify-between gap-3">
        <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="review-close" onClick$={() => closeReview(messageId)}>Close</LiquidMetalButton>
        {canFix && toFix(r) > 0 && (
          <LiquidMetalButton class="px-4 py-2 text-sm" testId="review-fix" onClick$={fix}>{toFix(r) === 1 ? "Fix this" : "Fix these"}</LiquidMetalButton>
        )}
      </div>
    </section>
  );
});
