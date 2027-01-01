import { $, component$, useSignal, useVisibleTask$, type QRL } from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import { invoke } from "@tauri-apps/api/core";
import { choosePageProject } from "../utils/projectInstructions";
import { AGENT_VIEW_EVENT, getAgentView, setAgentView, type AgentView } from "../utils/agentView";
import {
  MANY_COMPACTIONS,
  PERMISSION_HINTS,
  PERMISSION_NAMES,
  compactLine,
  contextLevel,
  contextLine,
  type ProjectContext,
} from "../utils/projectContext";

/**
 * The row under the composer while a project is open: how full the
 * session's context is (a ring that fills, and warns as it gets close),
 * what the AI may do without asking, and how much of its work to show.
 * Each is a small control at rest; the ring and the permissions open a
 * panel above the row.
 */
export interface ProjectControlsProps {
  context: ProjectContext | null;
  /** The session is compacting now. */
  compacting: boolean;
  /** A turn is running: a compact waits for it. */
  busy: boolean;
  autoCompact: boolean;
  onAutoCompact$: QRL<(on: boolean) => void>;
  onCompactNow$: QRL<() => void>;
  /** The open project. */
  folder?: string | null;
  permissionMode: "ask" | "auto" | "all";
  onSetPermissionMode$?: QRL<(mode: "ask" | "auto" | "all") => void>;
  autoPermissionsSupported: boolean;
}

const RING = 18;
const R = 7;
const AROUND = 2 * Math.PI * R;
/** The ring's color for each level: the highlight while there is room. */
const LEVEL_COLOR = { room: "var(--highlight-solid)", close: "#f59e0b", full: "#ef4444" } as const;

const SEG =
  "rounded-full px-2.5 py-[3px] text-[11px] transition-colors";
const SEG_ON = `${SEG} bg-[var(--bg-dropdown-hover)] text-[var(--text-primary)] font-medium`;
const SEG_OFF = `${SEG} text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer`;
const PILL =
  "flex items-center gap-1.5 rounded-full border border-[var(--border-field)] px-2.5 py-[3px] text-[11px] text-[var(--btn-secondary-text)] hover:border-[var(--highlight-solid)] transition-colors";
const PANEL =
  "absolute bottom-full left-0 z-50 mb-2 w-72 max-w-[calc(100vw-2rem)] rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-dropdown)] p-3 text-left shadow-xl";

export default component$<ProjectControlsProps>((props) => {
  const nav = useNavigate();
  const open = useSignal<"context" | "permissions" | null>(null);
  // Sites the person ticked "don't ask again for downloads from" in this
  // project: read when the panel opens, each one removable.
  const sites = useSignal<string[]>([]);
  const readSites = $(async () => {
    try {
      sites.value = await invoke<string[]>("download_sites");
    } catch {
      sites.value = [];
    }
  });
  const forgetSite = $(async (host: string) => {
    try {
      sites.value = await invoke<string[]>("forget_download_site", { host });
    } catch {
      /* the list stays as it was */
    }
  });
  // The saved choice from the first paint, not Detailed and then a switch.
  const view = useSignal<AgentView>(() => getAgentView("project"));
  /** The choice was changed while this session was open. */
  const changed = useSignal(false);

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    view.value = getAgentView("project");
    const on = (e: Event) => {
      const d = (e as CustomEvent<{ surface: string; view: AgentView }>).detail;
      if (d?.surface === "project") view.value = d.view;
    };
    window.addEventListener(AGENT_VIEW_EVENT, on);
    cleanup(() => window.removeEventListener(AGENT_VIEW_EVENT, on));
  });

  const c = props.context;
  const percent = c ? Math.max(0, Math.min(100, c.percent)) : 0;
  const level = contextLevel(percent);
  const color = c ? LEVEL_COLOR[level] : "var(--border-field)";
  // While it compacts the ring turns, a third of it drawn.
  const drawn = props.compacting ? AROUND / 3 : (AROUND * percent) / 100;

  return (
    <div
      class="mx-auto flex w-full max-w-4xl items-center justify-between gap-3 px-1 pt-2 text-[11px] text-[var(--text-secondary)]"
      data-testid="project-controls"
    >
      {/* Closes whichever panel is open, from anywhere else on the page. */}
      {open.value && (
        <button
          type="button"
          class="fixed inset-0 z-40 cursor-default"
          aria-label="Close"
          onClick$={() => { open.value = null; }}
        />
      )}
      <div class="flex items-center gap-2">
        <div class="relative">
          <button
            type="button"
            class={PILL}
            data-testid="context-ring"
            data-level={c ? level : "unknown"}
            data-percent={c ? percent : ""}
            aria-expanded={open.value === "context"}
            title={props.compacting ? "Compacting the context" : contextLine(c)}
            onClick$={() => { open.value = open.value === "context" ? null : "context"; }}
          >
            <svg
              width={RING}
              height={RING}
              viewBox={`0 0 ${RING} ${RING}`}
              class={props.compacting ? "animate-spin" : ""}
              aria-hidden="true"
            >
              <circle cx={RING / 2} cy={RING / 2} r={R} fill="none" stroke="var(--border-field)" stroke-width="2.5" />
              <circle
                cx={RING / 2}
                cy={RING / 2}
                r={R}
                fill="none"
                stroke={color}
                stroke-width="2.5"
                stroke-linecap="round"
                stroke-dasharray={`${drawn} ${AROUND}`}
                transform={`rotate(-90 ${RING / 2} ${RING / 2})`}
                style={{ transition: "stroke-dasharray 400ms ease, stroke 400ms ease" }}
              />
            </svg>
            <span class="hidden sm:inline tabular-nums" style={{ color: c && level !== "room" ? color : undefined }}>
              {props.compacting ? "Compacting" : c ? `${percent}%` : "Context"}
            </span>
          </button>
          {open.value === "context" && (
            <div class={PANEL} data-testid="context-panel" role="dialog" aria-label="Context">
              <p class="text-xs font-medium text-[var(--text-primary)]">{contextLine(c)}</p>
              <p class="mt-1 text-[11px] leading-snug text-[var(--text-muted)]">{compactLine(c, props.autoCompact)}</p>
              {c && c.compactions > 0 && (
                <p class="mt-1 text-[11px] leading-snug text-[var(--text-muted)]" data-testid="context-compactions">
                  Compacted {c.compactions === 1 ? "once" : `${c.compactions} times`} in this session.
                  {c.compactions >= MANY_COMPACTIONS && " A new conversation may serve this work better."}
                </p>
              )}
              <div class="mt-3 flex items-center justify-between gap-3">
                <span class="text-xs text-[var(--text-primary)]">Compact by itself</span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.autoCompact}
                  aria-label="Compact by itself"
                  data-testid="context-auto"
                  class={`relative inline-block h-4 w-7 flex-shrink-0 rounded-full transition-colors ${props.autoCompact ? "bg-[var(--highlight-solid)]" : "bg-[var(--border-field)]"}`}
                  onClick$={() => {
                    changed.value = true;
                    props.onAutoCompact$(!props.autoCompact);
                  }}
                >
                  <span class={`absolute top-0.5 h-3 w-3 rounded-full bg-white shadow transition-all ${props.autoCompact ? "left-3.5" : "left-0.5"}`} />
                </button>
              </div>
              {changed.value && (
                <p class="mt-1 text-[11px] leading-snug text-[var(--text-muted)]">
                  This takes effect the next time this project is opened.
                </p>
              )}
              <button
                type="button"
                class="btn-liquid-metal btn-secondary-metal mt-3 w-full px-3 py-1.5 text-xs disabled:opacity-50"
                data-testid="context-compact-now"
                disabled={props.compacting || !c}
                onClick$={() => {
                  open.value = null;
                  props.onCompactNow$();
                }}
              >
                <div class="shader-inner-fill" />
                <span class="btn-content justify-center">
                  {props.compacting ? "Compacting…" : props.busy ? "Compact after this reply" : "Compact now"}
                </span>
              </button>
            </div>
          )}
        </div>

        {props.onSetPermissionMode$ && (
          <div class="relative">
            <button
              type="button"
              class={PILL}
              data-testid="project-permissions"
              data-mode={props.permissionMode}
              aria-expanded={open.value === "permissions"}
              title={PERMISSION_HINTS[props.permissionMode]}
              onClick$={() => {
                open.value = open.value === "permissions" ? null : "permissions";
                if (open.value) void readSites();
              }}
            >
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" style={{ color: props.permissionMode === "all" ? "#f59e0b" : undefined }}>
                <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
              </svg>
              <span class="hidden sm:inline">{PERMISSION_NAMES[props.permissionMode]}</span>
            </button>
            {open.value === "permissions" && (
              <div class={PANEL} data-testid="project-permissions-panel" role="dialog" aria-label="Permissions">
                <p class="mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-[var(--text-muted)]">Permissions</p>
                {props.autoPermissionsSupported ? (
                  <>
                    <div class="flex overflow-hidden rounded-full border border-[var(--border-subtle)]">
                      {(["ask", "auto", "all"] as const).map((mode, i) => (
                        <button
                          key={mode}
                          type="button"
                          data-testid={`project-permission-${mode}`}
                          aria-pressed={props.permissionMode === mode}
                          onClick$={() => props.onSetPermissionMode$!(mode)}
                          class={`flex-1 py-1.5 text-xs ${i > 0 ? "border-l border-[var(--border-subtle)]" : ""} ${
                            props.permissionMode === mode
                              ? "bg-[var(--bg-button-primary)] font-medium text-[var(--text-button-primary)]"
                              : "cursor-pointer text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                          }`}
                        >
                          {PERMISSION_NAMES[mode]}
                        </button>
                      ))}
                    </div>
                    <p class="mt-1.5 text-[11px] leading-snug text-[var(--text-muted)]">{PERMISSION_HINTS[props.permissionMode]}</p>
                  </>
                ) : (
                  <p class="text-[11px] leading-snug text-[var(--text-muted)]">
                    Ask is on. Auto needs a newer Your Own AI Build: update it under Add-ons, Components, then open the project again.
                  </p>
                )}
                {sites.value.length > 0 && (
                  <div class="mt-2 border-t border-[var(--border-subtle)] pt-2" data-testid="project-download-sites">
                    <p class="mb-1 text-[11px] leading-snug text-[var(--text-muted)]">Downloads always allowed from:</p>
                    {sites.value.map((host) => (
                      <div key={host} class="flex items-center justify-between gap-2 py-0.5 text-xs text-[var(--text-secondary)]">
                        <span class="truncate">{host}</span>
                        <button
                          type="button"
                          data-testid="project-download-site-remove"
                          class="shrink-0 cursor-pointer text-[11px] text-[var(--text-link)] hover:underline"
                          onClick$={() => forgetSite(host)}
                        >
                          Ask again
                        </button>
                      </div>
                    ))}
                  </div>
                )}
                <button
                  type="button"
                  data-testid="project-permissions-more"
                  class="mt-2 cursor-pointer border-t border-[var(--border-subtle)] pt-2 text-left text-xs text-[var(--text-link)] hover:underline"
                  onClick$={async () => {
                    open.value = null;
                    if (props.folder) choosePageProject(props.folder);
                    await nav("/project-settings/");
                  }}
                >
                  What to always ask about, and what is allowed
                </button>
              </div>
            )}
          </div>
        )}
      </div>

      <div
        class="flex items-center gap-[2px] rounded-full border border-[var(--border-field)] p-[2px]"
        role="group"
        aria-label="How much to show"
        title="Ctrl+O switches"
      >
        <button
          type="button"
          class={view.value === "simple" ? SEG_ON : SEG_OFF}
          aria-pressed={view.value === "simple"}
          data-testid="project-view-simple"
          onClick$={() => setAgentView("project", "simple")}
        >
          Simple
        </button>
        <button
          type="button"
          class={view.value === "detailed" ? SEG_ON : SEG_OFF}
          aria-pressed={view.value === "detailed"}
          data-testid="project-view-detailed"
          onClick$={() => setAgentView("project", "detailed")}
        >
          Detailed
        </button>
      </div>
    </div>
  );
});
