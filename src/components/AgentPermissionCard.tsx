import {
  $,
  component$,
  useSignal,
  useVisibleTask$,
  type QRL,
} from "@builder.io/qwik";
import {
  LuAlertTriangle,
  LuCheck,
  LuX,
} from "@qwikest/icons/lucide";
import { invoke } from "@tauri-apps/api/core";
import LiquidMetalButton from "./LiquidMetalButton";
import { ActionIcon } from "./ActionIcon";
import { AgentDiffBlock } from "./AgentDiffBlock";
import type { AgentPermission } from "../types";
import { alwaysTick } from "../utils/alwaysLabel";
import { nextTimeOptions, wantsTo, type NextTime } from "../utils/projectAsks";
import { notInProject, pathsOf, sayCommand, sayEdit, sayPage, visible, type Found, type Place, type Said } from "../utils/requestWords";
import { NextTimeMenu } from "./NextTimeMenu";

interface AgentPermissionCardProps {
  permission: AgentPermission;
  /** Answer with a button. `next`: what was chosen for the next time, when
   *  that is not how it already is. */
  onRespond$?: QRL<(decision: "allow" | "reject", next?: NextTime) => void>;
  /** Reports when the PENDING card scrolls out of view (drives the jump pill). */
  onOffscreenChange$?: QRL<(offscreen: boolean) => void>;
}

function verbFor(kind?: string): string {
  switch (kind) {
    case "execute":
      return "Your AI wants to run a command";
    case "edit":
      return "Your AI wants to edit files";
    case "delete":
      return "Your AI wants to delete files";
    case "move":
      return "Your AI wants to move files";
    case "fetch":
      return "Your AI wants to fetch from the web";
    case "read":
      return "Your AI wants to read files";
    default:
      return "Your AI asks for permission";
  }
}

interface Looked {
  folder?: string | null;
  home?: string | null;
  copy: boolean;
  found: Record<string, Found>;
}

const placeOf = (l: Looked | null): Place => ({ folder: l?.folder ?? undefined, home: l?.home ?? undefined, copy: l?.copy, look: (p) => l?.found[p] });

/** What it does, in plain words. Nothing for an add-on's tool, which shows
 *  its name and exactly what it is given. */
function said(p: AgentPermission, at: Place): Said | undefined {
  const s = p.command
    ? sayCommand(p.command, at, wantsTo(p.command, p.askedFirst))
    : p.page
      ? sayPage(p.page)
      : p.kind === "edit" && (p.diff || p.locations?.length)
        ? sayEdit(p.diff?.path || p.locations?.[0], p.diff, at, !!p.inProject)
        : undefined;
  if (!s) return undefined;
  // The helper saw it reach outside where the words above did not.
  const full = !s.warn && p.promptReason === "auto_outside_workspace" ? { ...s, warn: "It reaches outside this project." } : s;
  return p.inProject ? full : notInProject(full);
}

/**
 * Inline permission card - the trust surface. Says what will happen in the
 * app's own words (requestWords.ts), then why in the AI's, and shows the
 * EXACT thing asked (command and changed lines whole, scrolling when long).
 * Two buttons plus "Next time", whose wording matches what is really kept.
 * Never a modal; collapses to a one-line receipt once answered. Typing a reply while pending also answers it
 * (handled by the composer, not this card).
 */
export const AgentPermissionCard = component$<AgentPermissionCardProps>(
  ({ permission, onRespond$, onOffscreenChange$ }) => {
    const picked = useSignal<NextTime | null>(null);
    const looked = useSignal<Looked | null>(null);
    const rootRef = useSignal<HTMLDivElement>();
    // Optimistic answer: the card collapses to its receipt the INSTANT the
    // button is pressed - the async respond path (chunk load + event round
    // trip) must never be what the user's click waits on. The authoritative
    // receipt from the hook replaces the provisional wording moments later.
    const localAnswer = useSignal<"allow" | "reject" | null>(null);

    // What only the disk knows: how many files a folder holds, and whether a
    // link leads out of the project. The card shows once it is known, or
    // says what it can without.
    // eslint-disable-next-line qwik/no-use-visible-task
    useVisibleTask$(async ({ track, cleanup }) => {
      const id = track(() => permission.requestId);
      let gone = false;
      const without = setTimeout(() => (looked.value ??= { copy: false, found: {} }), 900);
      cleanup(() => {
        gone = true;
        clearTimeout(without);
      });
      looked.value = null;
      if (permission.state !== "pending") return;
      const ask = (paths: string[]) => invoke<Looked>("request_look", { paths });
      try {
        const edits = permission.command ? [] : [permission.diff?.path || permission.locations?.[0]].filter((p): p is string => !!p);
        const first = await ask(edits);
        // Where a command's names start from depends on where it works.
        const paths = permission.command ? pathsOf(permission.command, placeOf(first)) : [];
        const all = paths.length ? await ask(paths) : first;
        if (!gone && id === permission.requestId) looked.value = all;
      } catch (e) {
        console.warn("[Permission] the places it names could not be looked at:", e);
        if (!gone) looked.value ??= { copy: false, found: {} };
      }
    }, { strategy: "document-ready" });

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
    // What the tick will really cover, said as it is (alwaysLabel.ts).
    const site = permission.downloadHost;
    const tick = alwaysTick({
      command: permission.command,
      downloadHost: site,
      sessionOnly: alwaysOption?.name.toLowerCase().includes("session"),
      coversMore: permission.coversMore,
    });
    const next = nextTimeOptions({
      always: (alwaysOption || site) && !tick.none ? tick.label : undefined,
      listed: !!permission.askedFirst,
      everything: permission.everything,
    });
    const now = picked.value ?? next.now;

    const expired = permission.state === "expired";
    const allowed =
      permission.receipt?.startsWith("Allowed") ??
      (localAnswer.value === "allow" || undefined);
    const settled = permission.state !== "pending" || localAnswer.value !== null;
    const provisionalReceipt = `${localAnswer.value === "allow" ? "Allowed" : "Declined"}: ${
      permission.command || permission.title
    }`;
    const diffLines = permission.diff?.lines ?? [];
    const tells = said(permission, placeOf(looked.value));
    const box = "max-h-64 overflow-y-auto text-sm rounded-lg bg-[var(--bg-input)] border border-[var(--border-subtle)] p-3 whitespace-pre-wrap font-mono text-[var(--text-secondary)]";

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
          <span class="truncate" title={permission.command}>
            {expired
              ? `This request expired - the agent stopped. (${permission.command || permission.title})`
              : permission.receipt || provisionalReceipt}
          </span>
        </div>
      </div>
    ) : (
      <div class={`max-w-4xl mx-auto w-full ${looked.value ? "" : "invisible"}`} ref={rootRef} data-agent-permission-card>
        <div class="rounded-xl border border-[var(--border-primary)] bg-[var(--bg-card)] p-4 space-y-3">
          <div class="flex items-center gap-2 text-base font-semibold text-[var(--text-primary)]">
            <ActionIcon kind={permission.kind} icon={tells?.icon} />
            <span data-testid="permission-title">{tells?.title ?? verbFor(permission.kind)}</span>
          </div>

          {tells && (
            <div class="space-y-1.5">
              <p class="break-words text-[var(--text-primary)]" data-testid="permission-does">
                {tells.does.map((part, i) => (typeof part === "string" ? <span key={i}>{part}</span> : <b key={i} class="font-semibold">{part.name}</b>))}
              </p>
              {tells.warn && (
                <p class="flex items-start gap-2 font-semibold text-amber-700 dark:text-amber-400" data-testid="permission-warn">
                  <LuAlertTriangle class="mt-1 h-4 w-4 shrink-0" />
                  <span class="min-w-0 break-words">{tells.warn}</span>
                </p>
              )}
              {permission.why && (
                <p class="break-words text-sm text-[var(--text-secondary)]" data-testid="permission-why">Why: “{permission.why}”</p>
              )}
            </div>
          )}

          {/* The exact ask, whole: a long one scrolls. The title alone is
              only for asks with no payload. */}
          {!tells && permission.title && !permission.command && (
            <p class="text-sm text-[var(--text-secondary)]">{permission.title}</p>
          )}
          {(permission.command || permission.page || permission.detail) && (
            <pre class={`${box} ${permission.command || permission.page ? "break-all" : "break-words"}`} data-testid="permission-exact">
              {visible(permission.command || permission.page || permission.detail || "")}
            </pre>
          )}

          {!tells && permission.locations && permission.locations.length > 0 && (
            <div class="text-xs text-[var(--text-muted)] space-y-0.5">
              {permission.locations.map((p) => (
                <div key={p} class="font-mono truncate">
                  {p}
                </div>
              ))}
            </div>
          )}

          {diffLines.length > 0 && (
            <div class="max-h-64 overflow-y-auto" data-testid="permission-lines">
              <AgentDiffBlock lines={diffLines} />
            </div>
          )}

          <div class="flex flex-wrap items-center justify-end gap-x-3 gap-y-3 pt-1">
            {next.options.length > 1 && (
              <div class="mr-auto min-w-0">
                <NextTimeMenu options={next.options} now={now} onPick$={$((id: NextTime) => { picked.value = id; })} />
              </div>
            )}
            <LiquidMetalButton
              variant="secondary"
              class="px-4 py-2 text-sm"
              testId="permission-deny"
              onClick$={() => {
                if (localAnswer.value) return;
                localAnswer.value = "reject";
                onRespond$?.("reject", now === next.now ? undefined : now);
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
                onRespond$?.("allow", now === next.now ? undefined : now);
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

