import { component$ } from "@builder.io/qwik";

/** What the mark is beside: thinking, writing (words or code coming), or a
 *  model loading. Each moves a little differently. */
export type MarkKind = "thinking" | "writing" | "loading";

/**
 * The small mark beside "is thinking..", "is working..": a filled dot with
 * two rings round it. Drawn here and moved by the stylesheet
 * (`thinking-mark` in index.css), in the highlight color the person chose.
 * No bigger than the `size` it is given.
 *
 * - thinking: the dot, then a ring, then a second ring, then the dot alone.
 * - writing: the rings ripple out from the dot one after the other, quicker.
 * - loading: the dot holds still and the outer ring, part drawn, goes round.
 */
export default component$<{ size?: number; kind?: MarkKind; class?: string }>(({ size = 16, kind = "thinking", class: className = "" }) => {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      class={`thinking-mark thinking-mark--${kind} ${className}`}
      data-testid="thinking-mark"
      data-kind={kind}
      aria-hidden="true"
    >
      {/* The attributes are what the mark is before the stylesheet is
          read (the startup screen); the stylesheet's rules outrank them. */}
      <circle class="thinking-mark-dot" cx="12" cy="12" r="3.2" fill="currentColor" />
      <circle class="thinking-mark-ring thinking-mark-ring-1" cx="12" cy="12" r="6.6" fill="none" stroke="currentColor" />
      <circle class="thinking-mark-ring thinking-mark-ring-2" cx="12" cy="12" r="10.4" fill="none" stroke="currentColor" />
    </svg>
  );
});
