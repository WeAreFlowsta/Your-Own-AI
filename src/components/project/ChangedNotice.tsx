/** Above the instructions: they are not what the person last saw here, or
 *  another of their devices has others. What is different, and two answers. */
import { $, component$, type QRL } from "@builder.io/qwik";
import LiquidMetalButton from "../LiquidMetalButton";
import { newsWords, type InstructionsNews } from "../../utils/projectInstructions";

interface Props {
  news: InstructionsNews;
  /** This text can be read here, not changed. */
  readOnly: boolean;
  busy: boolean;
  onAnswer$: QRL<(answer: "keep" | "other") => void>;
}

export const ChangedNotice = component$<Props>(({ news, readOnly, busy, onAnswer$ }) => {
  const words = newsWords(news);
  // The newer text is the one offered first: what is in the file here, or
  // what the other device has.
  const keep = { testId: "instructions-keep", label: words.keep, go: $(() => onAnswer$("keep")) };
  const other = { testId: "instructions-other", label: words.other, go: $(() => onAnswer$("other")) };
  const [second, first] = news.from === "device" ? [keep, other] : [other, keep];
  return (
    <section role="status" class="rounded-2xl border border-amber-500/70 bg-[var(--bg-card)] px-6 py-5" data-testid="instructions-changed" data-from={news.from}>
      <h3 class="font-semibold text-[var(--text-primary)]">{words.title}</h3>
      <p class="mt-1 text-sm text-[var(--text-secondary)]">{words.says}</p>
      {news.different.length > 0 && (
        <ul class="m-0 mt-3 flex max-h-96 list-none flex-col gap-2 overflow-y-auto p-0">
          {news.different.map((d, i) => (
            <li
              key={`${i}-${d.text}`}
              data-testid="instructions-difference"
              class={`flex gap-3 rounded-xl px-3.5 py-2 text-sm ${d.added ? "bg-green-500/10" : "bg-red-500/10"}`}
            >
              <span class={`w-20 shrink-0 font-semibold ${d.added ? "text-green-700 dark:text-green-400" : "text-red-700 dark:text-red-400"}`}>{d.added ? "Added" : "Removed"}</span>
              <span class={`min-w-0 whitespace-pre-wrap break-words text-[var(--text-primary)] ${d.code ? "font-mono text-[13px]" : ""}`}>{d.text}</span>
            </li>
          ))}
        </ul>
      )}
      <div class="mt-4 flex flex-wrap justify-between gap-3">
        {readOnly ? (
          <span />
        ) : (
          <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId={second.testId} disabled={busy} onClick$={second.go}>
            {second.label}
          </LiquidMetalButton>
        )}
        <LiquidMetalButton class="px-4 py-2 text-sm" testId={first.testId} disabled={busy} onClick$={first.go}>
          {first.label}
        </LiquidMetalButton>
      </div>
    </section>
  );
});
