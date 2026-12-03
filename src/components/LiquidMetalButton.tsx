import { component$, type QRL, Slot } from "@builder.io/qwik";

/**
 * One liquid-metal button, three intents — all share the metal ring + rounded
 * pill shape, differing only by fill/text:
 * - `primary` (default) → full liquid-metal (the header / hero CTA).
 * - `secondary` → muted: bg-matched fill, dimmer ring, muted text.
 * - `danger` → the muted treatment but red text (destructive).
 * All light up to full metal on hover.
 */
export default component$<{
  onClick$?: QRL<() => void>;
  class?: string;
  disabled?: boolean;
  type?: 'button' | 'submit';
  variant?: 'primary' | 'secondary' | 'danger';
  title?: string;
  /** Stable hook for the UI tests (e2e/): rendered as data-testid. */
  testId?: string;
  /** What the button is called when its words are an icon alone, and
   *  whether the part it opens is open: both reach the page, for people
   *  who use a screen reader. */
  "aria-label"?: string;
  "aria-expanded"?: boolean;
}>(({ onClick$, class: className, disabled = false, type = "button", variant = "primary", title, testId, "aria-label": ariaLabel, "aria-expanded": ariaExpanded }) => {
  const variantClass =
    variant === "secondary" ? "btn-secondary-metal" :
    variant === "danger" ? "btn-danger-metal" :
    "";

  return (
    <button
      type={type}
      onClick$={onClick$}
      disabled={disabled}
      title={title}
      aria-label={ariaLabel}
      aria-expanded={ariaExpanded}
      data-testid={testId}
      class={`btn-liquid-metal ${variantClass} ${className || ""}${disabled ? " opacity-50 cursor-not-allowed" : ""}`}
    >
      <div class="shader-border" />
      <div class="shader-inner-fill" />
      <span class="btn-content">
        <Slot />
      </span>
    </button>
  );
});
