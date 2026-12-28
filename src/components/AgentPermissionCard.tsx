import {
  component$,
  useSignal,
  useVisibleTask$,
  type QRL,
} from "@builder.io/qwik";
import {
  LuCheck,
  LuX,
} from "@qwikest/icons/lucide";
import LiquidMetalButton from "./LiquidMetalButton";
import { ActionIcon } from "./ActionIcon";
import { AgentDiffBlock } from "./AgentDiffBlock";
import type { AgentPermission } from "../types";

interface AgentPermissionCardProps {
  permission: AgentPermission;
  /** Answer with a button. `always` = the "don't ask again" checkbox. */
  onRespond$?: QRL<(decision: "allow" | "reject", always: boolean) => void>;
  /** Reports when the PENDING card scrolls out of view (drives the jump pill). */
  onOffscreenChange$?: QRL<(offscreen: boolean) => void>;
}

const DIFF_PREVIEW_LINES = 8;

/** Why an ask reached the user while Auto permissions were on - the
 *  harness's prompt trigger, in the user's words. Undefined = no line. */
function autoStopReason(reason?: string): string | undefined {
  switch (reason) {
    case "auto_classifier_block":
      return "not on the routine list";
    case "auto_outside_workspace":
      return "reaches outside the project folder";
    case "policy_ask":
      return "your rules say ask";
    // "needs_user" is the helper's reason for every ordinary request, with
    // Ask on as well: it is no news about Auto, so it gets no line.
    default:
      return undefined;
  }
}

function verbFor(kind?: string): string {
  switch (kind) {
    case "execute":
      return "Wants to run a command";
    case "edit":
      return "Wants to edit files";
    case "delete":
      return "Wants to delete files";
    case "move":
      return "Wants to move files";
    case "fetch":
      return "Wants to fetch from the web";
    case "read":
      return "Wants to read files";
    default:
      return "Asks for permission";
  }
}

/**
 * Inline permission card - the trust surface. Shows the EXACT thing the
 * agent asked to do (command never truncated, diff expandable), two buttons
 * plus a deliberate "don't ask again" checkbox whose wording matches the
 * agent's real persistence scope. Never a modal; collapses to a one-line
 * receipt once answered. Typing a reply while pending also answers it
 * (handled by the composer, not this card).
 */
export const AgentPermissionCard = component$<AgentPermissionCardProps>(
  ({ permission, onRespond$, onOffscreenChange$ }) => {
    const always = useSignal(false);
    const showFullDiff = useSignal(false);
    const rootRef = useSignal<HTMLDivElement>();
    // Optimistic answer: the card collapses to its receipt the INSTANT the
    // button is pressed - the async respond path (chunk load + event round
    // trip) must never be what the user's click waits on. The authoritative
    // receipt from the hook replaces the provisional wording moments later.
    const localAnswer = useSignal<"allow" | "reject" | null>(null);

    // Jump-pill feed: watch our own visibility while pending.
    // eslint-disable-next-line qwik/no-use-visible-task
    useVisibleTask$(({ track, cleanup }) => {
      track(() => permission.state);
      const el = rootRef.value;
      if (!el || permission.state !== "pending" || !onOffscreenChange$) return;
      const observer = new IntersectionObserver(
        (entries) => onOffscreenChange$(!entries[0]?.isIntersecting),
        { threshold: 0.2 },
      );
      observer.observe(el);
      cleanup(() => {
        observer.disconnect();
        onOffscreenChange$(false);
      });
    });

    const alwaysOption = permission.options.find((o) => o.kind === "allow_always" && o.optionId !== "enable-always-approve");
    // What "don't ask again" will really cover, said as it is. A download
    // from one site is kept by site (the app keeps it); for any other
    // command the helper remembers the command, not everything like it.
    const site = permission.downloadHost;
    const alwaysLabel = site
      ? `Always allow downloads from ${site} in this project`
      : alwaysOption?.name.toLowerCase().includes("session")
        ? "Always allow edits this session"
        : permission.command
          ? "Always allow this exact command in this project"
          : "Always allow this in this project";

    const expired = permission.state === "expired";
    const allowed =
      permission.receipt?.startsWith("Allowed") ??
      (localAnswer.value === "allow" || undefined);
    const settled = permission.state !== "pending" || localAnswer.value !== null;
    const provisionalReceipt = `${localAnswer.value === "allow" ? "Allowed" : "Declined"}: ${
      permission.command || permission.title
    }`;
    const diffLines = permission.diff?.lines ?? [];
    const diffTruncated =
      !showFullDiff.value && diffLines.length > DIFF_PREVIEW_LINES;
    const shownDiff = diffTruncated
      ? diffLines.slice(0, DIFF_PREVIEW_LINES)
      : diffLines;

    // Single return, ternary on state (Qwik early-return + changing state =
    // branch may never visually switch). Answered/expired = the one-line
    // receipt in place, so the transcript stays an audit log of every grant.
    return settled ? (
      <div class="max-w-4xl mx-auto w-full">
        <div class="flex items-center gap-2 px-4 py-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-card)] text-sm text-[var(--text-muted)]">
          {expired ? (
            <LuX class="h-4 w-4 shrink-0 opacity-60" />
          ) : allowed ? (
            <LuCheck class="h-4 w-4 shrink-0 text-green-600 dark:text-green-400" />
          ) : (
            <LuX class="h-4 w-4 shrink-0 text-red-500 dark:text-red-400" />
          )}
          <span class="truncate">
            {expired
              ? `This request expired - the agent stopped. (${permission.command || permission.title})`
              : permission.receipt || provisionalReceipt}
          </span>
        </div>
      </div>
    ) : (
      <div class="max-w-4xl mx-auto w-full" ref={rootRef} data-agent-permission-card>
        <div class="rounded-xl border border-[var(--border-primary)] bg-[var(--bg-card)] p-4 space-y-3">
          <div class="flex items-center gap-2 text-sm font-medium text-[var(--text-primary)]">
            <ActionIcon kind={permission.kind} />
            {verbFor(permission.kind)}
            {autoStopReason(permission.promptReason) && (
              <span
                class="ml-auto shrink-0 rounded-full border border-[var(--border-subtle)] px-2 py-0.5 text-xs font-normal text-[var(--text-muted)]"
                title="Auto permissions are on for this project; this one still needs you"
              >
                Auto stopped here: {autoStopReason(permission.promptReason)}
              </span>
            )}
          </div>

          {/* The exact ask - a command (or tool payload) is NEVER
              truncated. The title alone is only for asks with no payload. */}
          {permission.command ? (
            <pre class="text-sm rounded-lg bg-[var(--bg-input)] border border-[var(--border-subtle)] p-3 whitespace-pre-wrap break-all font-mono text-[var(--text-primary)]">
              {permission.command}
            </pre>
          ) : permission.detail ? (
            <>
              {permission.title && (
                <p class="text-sm text-[var(--text-secondary)]">{permission.title}</p>
              )}
              <pre class="text-sm rounded-lg bg-[var(--bg-input)] border border-[var(--border-subtle)] p-3 whitespace-pre-wrap break-words font-mono text-[var(--text-primary)]">
                {permission.detail}
              </pre>
            </>
          ) : (
            permission.title && (
              <p class="text-sm text-[var(--text-secondary)]">{permission.title}</p>
            )
          )}

          {permission.locations && permission.locations.length > 0 && (
            <div class="text-xs text-[var(--text-muted)] space-y-0.5">
              {permission.locations.map((p) => (
                <div key={p} class="font-mono truncate">
                  {p}
                </div>
              ))}
            </div>
          )}

          {permission.diff && diffLines.length > 0 && (
            <div>
              <div class="flex items-center gap-2 mb-1 font-mono text-xs text-[var(--text-muted)]">
                <span class="truncate">{permission.diff.path.split("/").pop()}</span>
                <span class="shrink-0 text-green-600 dark:text-green-400">
                  +{permission.diff.added}
                </span>
                {permission.diff.removed > 0 && (
                  <span class="shrink-0 text-red-500 dark:text-red-400">
                    -{permission.diff.removed}
                  </span>
                )}
              </div>
              <div class="max-h-96 overflow-y-auto">
                <AgentDiffBlock lines={shownDiff} />
              </div>
              {diffTruncated && (
                <button
                  onClick$={() => (showFullDiff.value = true)}
                  class="mt-1 text-xs text-[var(--text-link)] hover:underline"
                >
                  Show all {diffLines.length} lines
                </button>
              )}
            </div>
          )}

          {(alwaysOption || site) && (
            // A real control, not a footnote: big box, full-row hit target,
            // and a visible checked state - the small default box was easy
            // to miss and hard to hit.
            <label
              class={`flex items-center gap-3 rounded-lg border px-3 py-2.5 text-sm cursor-pointer select-none transition-colors ${
                always.value
                  ? "border-[var(--text-link)]/60 bg-[var(--text-link)]/10 text-[var(--text-primary)]"
                  : "border-[var(--border-subtle)] text-[var(--text-primary)] hover:bg-[var(--bg-main)]"
              }`}
            >
              <input
                type="checkbox"
                data-testid="permission-always"
                checked={always.value}
                onChange$={(_, el) => (always.value = el.checked)}
                class="h-5 w-5 shrink-0 rounded accent-[var(--text-link)] cursor-pointer"
              />
              <span>{alwaysLabel}</span>
            </label>
          )}

          <div class="flex flex-col-reverse sm:flex-row sm:justify-end gap-2 pt-1">
            <LiquidMetalButton
              variant="secondary"
              class="px-4 py-2 text-sm"
              testId="permission-deny"
              onClick$={() => {
                if (localAnswer.value) return;
                localAnswer.value = "reject";
                onRespond$?.("reject", always.value);
              }}
            >
              Don't allow
            </LiquidMetalButton>
            <LiquidMetalButton
              class="px-4 py-2 text-sm"
              testId="permission-allow"
              onClick$={() => {
                if (localAnswer.value) return;
                localAnswer.value = "allow";
                onRespond$?.("allow", always.value);
              }}
            >
              Allow
            </LiquidMetalButton>
          </div>
        </div>
      </div>
    );
  },
);

