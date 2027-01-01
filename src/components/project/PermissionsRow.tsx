/** "Permissions": how much the AI may do without asking here, what it always
 *  asks about all the same, and what was allowed for good. */
import { $, component$, useSignal, type QRL } from "@builder.io/qwik";
import { Link } from "@builder.io/qwik-city";
import { LuPlus } from "@qwikest/icons/lucide";
import LiquidMetalButton from "../LiquidMetalButton";
import { SettingRow } from "./SettingRow";
import { Switch } from "./Switch";
import type { AgentPermissionMode } from "../../utils/agentPermissions";
import { PERMISSION_HINTS, PERMISSION_NAMES } from "../../utils/projectContext";
import { ASK_FAMILIES, anythingListed, askFamily, keptShown, ownCommands, withCommand, withFamily, withoutCommand, type Allowed, type AskChoice, type Kept } from "../../utils/projectAsks";

interface Props {
  level: AgentPermissionMode | null;
  /** Nothing yet: still being read. */
  ask: AskChoice | undefined;
  allowed: Allowed | null;
  /** A folder of documents publishes and installs nothing. */
  documents: boolean;
  onLevel$: QRL<(level: AgentPermissionMode) => void>;
  onAsk$: QRL<(choice: AskChoice) => void>;
  onAskAgain$: QRL<(kept: Kept) => void>;
}

const PART = "mt-5 text-[15px] font-semibold text-[var(--text-primary)]";
const PART_SAYS = "mb-1 mt-0.5 text-sm text-[var(--text-secondary)]";
const LINE = "flex min-h-10 items-center gap-3 py-1";
const TECH = "font-mono text-xs text-[var(--text-muted)]";
const LINK = "shrink-0 cursor-pointer text-sm font-medium text-[var(--text-link)] hover:underline";

const KEPT = [
  { id: "allowed", title: "Allowed without asking", says: "What you chose to always allow in this project." },
  { id: "refused", title: "Refused without asking", says: "What you chose to never allow in this project." },
] as const;

export const PermissionsRow = component$<Props>(({ level, ask, allowed, documents, onLevel$, onAsk$, onAskAgain$ }) => {
  const adding = useSignal(false);
  const field = useSignal("");
  const add = $(() => {
    if (!field.value.trim()) return;
    onAsk$(withCommand(ask, field.value));
    field.value = "";
    adding.value = false;
  });
  const hint = level === "all" && anythingListed(ask) ? "Nothing asks, except what you list here." : level ? PERMISSION_HINTS[level] : "\u00a0";
  const switches = ASK_FAMILIES.filter((id) => !documents || id === "delete" || ask?.[id]);

  return (
    <SettingRow title="Permissions" says={hint} testId="project-row-permissions">
      <div class="mt-3 flex overflow-hidden rounded-full border border-[var(--border-subtle)]" role="group" aria-label="Permissions">
        {(["ask", "auto", "all"] as const).map((l, i) => (
          <button
            key={l}
            type="button"
            data-testid={`project-level-${l}`}
            aria-pressed={level === l}
            onClick$={() => onLevel$(l)}
            class={`flex-1 py-2 text-sm ${i > 0 ? "border-l border-[var(--border-subtle)]" : ""} ${
              level === l
                ? "bg-[var(--bg-button-primary)] font-medium text-[var(--text-button-primary)]"
                : "cursor-pointer text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            }`}
          >
            {PERMISSION_NAMES[l]}
          </button>
        ))}
      </div>

      {allowed && !allowed.supported && (
        <p class="mt-4 text-sm text-[var(--text-secondary)]" data-testid="project-asks-update">
          Choosing what to always ask about needs the newest Your Own AI Build.{" "}
          <Link href="/add-ons/components/" class="text-[var(--text-link)] hover:underline">Get them in Components</Link>
        </p>
      )}

      {allowed?.supported && (
        <div data-testid="project-asks">
          <h4 class={PART}>Always ask me before</h4>
          <p class={PART_SAYS}>Even when permissions are set to Everything.</p>
          {switches.map((id) => (
            <div key={id} class={LINE}>
              <span class="min-w-0 flex-1 text-sm text-[var(--text-primary)]">
                {askFamily(id).name} <span class={`ml-2 ${TECH}`}>{askFamily(id).shown}</span>
              </span>
              <Switch on={!!ask?.[id]} label={askFamily(id).name} testId={`project-ask-${id}`} onFlip$={$((on: boolean) => onAsk$(withFamily(ask, id, on)))} />
            </div>
          ))}
          {ownCommands(ask).map((command) => (
            <div key={command} class={LINE} data-testid="project-ask-own">
              <span class="min-w-0 flex-1 truncate font-mono text-sm text-[var(--text-primary)]" title={command}>{command}</span>
              <button type="button" class={LINK} data-testid="project-ask-own-remove" onClick$={() => onAsk$(withoutCommand(ask, command))}>
                Remove
              </button>
            </div>
          ))}
          {adding.value ? (
            <div class="mt-2 flex items-center gap-2">
              <input
                type="text"
                aria-label="Command to ask about"
                data-testid="project-ask-field"
                placeholder="npm run deploy"
                autocomplete="off"
                autocapitalize="off"
                spellcheck={false}
                autoFocus
                class="min-w-0 flex-1 rounded-xl border border-[var(--border-input)] bg-[var(--bg-input)] px-3.5 py-2.5 font-mono text-sm text-[var(--text-primary)]"
                value={field.value}
                onInput$={(_, el) => (field.value = el.value)}
                onKeyDown$={(e) => {
                  if (e.key === "Enter") void add();
                  if (e.key === "Escape") adding.value = false;
                }}
              />
              <LiquidMetalButton variant="secondary" class="shrink-0 px-4 py-2 text-sm" testId="project-ask-cancel" onClick$={() => { adding.value = false; field.value = ""; }}>
                Cancel
              </LiquidMetalButton>
              <LiquidMetalButton class="shrink-0 px-4 py-2 text-sm" testId="project-ask-save" disabled={!field.value.trim()} onClick$={add}>
                Add
              </LiquidMetalButton>
            </div>
          ) : (
            <button type="button" class={`mt-1 inline-flex items-center gap-1.5 ${LINK}`} data-testid="project-ask-add" onClick$={() => (adding.value = true)}>
              <LuPlus class="h-4 w-4" /> Add a command
            </button>
          )}
        </div>
      )}

      {KEPT.filter(({ id }) => allowed?.[id].length).map(({ id, title, says }) => (
        <div key={id} data-testid={`project-${id}`}>
          <h4 class={PART}>{title}</h4>
          <p class={PART_SAYS}>{says}</p>
          {allowed![id].map((kept) => {
            const shown = keptShown(kept);
            return (
              <div key={`${kept.kind} ${kept.value}`} class={LINE} data-testid={`project-${id}-one`}>
                <span class="min-w-0 flex-1 truncate text-sm text-[var(--text-primary)]" title={shown.tech || shown.what}>
                  {shown.what}
                  {shown.tech && <span class={shown.what ? `ml-2 ${TECH}` : "font-mono"}>{shown.tech}</span>}
                </span>
                <button type="button" class={LINK} data-testid="project-ask-again" onClick$={() => onAskAgain$(kept)}>
                  Ask again
                </button>
              </div>
            );
          })}
        </div>
      ))}
    </SettingRow>
  );
});
