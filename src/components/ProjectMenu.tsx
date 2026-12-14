/**
 * The open project's menu, under its name in the header: the project as a
 * thing (name, where it is, what it is doing), the way back into its most
 * recent conversations, what was kept for it, and the door to all of its
 * memory. What is set while working (permissions, how much to show, how
 * full the context is) lives under the composer and is not repeated here.
 */
import { component$, useSignal, useVisibleTask$, $, type QRL } from "@builder.io/qwik";
import { useLocation, useNavigate } from "@builder.io/qwik-city";
import { LuFolderOpen, LuRotateCw, LuChevronRight } from "@qwikest/icons/lucide";
import LiquidMetalButton from "./LiquidMetalButton";
import {
  RESUME_EVENT,
  displayPath,
  fileManagerName,
  leafName,
  loadOverview,
  memoryLine,
  overviewSeen,
  shortAgo,
  type OverviewConversation,
  type ProjectOverview,
} from "../utils/projectOverview";

interface ProjectMenuProps {
  folderPath: string;
  status?: "starting" | "ready" | "working" | "stopped";
  /** The skills this project brings, by name. */
  skills: string[];
  /** The rules file the project's AI reads, when it has one. */
  rulesFile?: string;
  onReopen$?: QRL<(path: string) => void>;
  onClose$?: QRL<() => void>;
  onDone$: QRL<() => void>;
}

const LABEL = "block px-4 pt-3 pb-1 text-[11px] text-[var(--text-muted)]";
const ROW =
  "flex w-full items-baseline gap-3 px-4 py-1.5 text-left text-sm text-[var(--text-dropdown)] hover:bg-[var(--bg-dropdown-hover)] cursor-pointer border-none bg-transparent";

export default component$<ProjectMenuProps>(({ folderPath, status, skills, rulesFile, onReopen$, onClose$, onDone$ }) => {
  const nav = useNavigate();
  const loc = useLocation();
  const overview = useSignal<ProjectOverview | null>(() => overviewSeen(folderPath));
  const trouble = useSignal("");

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async () => {
    const got = await loadOverview(folderPath);
    if (got) overview.value = got;
  });

  const openFolder = $(async () => {
    trouble.value = "";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("open_project_folder", { folder: folderPath });
      onDone$();
    } catch (e) {
      trouble.value = String(e);
    }
  });

  const openConversation = $(async (c: OverviewConversation) => {
    const target = { hash: c.hash, agentKey: c.agentKey, title: c.title ?? undefined };
    onDone$();
    if (loc.url.pathname.startsWith("/chat")) {
      window.dispatchEvent(new CustomEvent(RESUME_EVENT, { detail: target }));
    } else {
      sessionStorage.setItem("resume-conversation", JSON.stringify(target));
      await nav("/chat/");
    }
  });

  const openMemory = $(async () => {
    onDone$();
    const { openProjectMemory } = await import("../utils/memoryProject");
    await openProjectMemory(folderPath);
    await nav("/your-memory/");
  });

  const o = overview.value;
  const counts = memoryLine(o);
  const words =
    status === "stopped"
      ? "Stopped"
      : status === "starting"
        ? "Starting up"
        : status === "working"
          ? "Working"
          : "Ready";

  return (
    <span
      data-testid="project-menu"
      class="absolute right-0 top-full mt-2 w-[22.5rem] max-w-[92vw] rounded-2xl bg-[var(--bg-dropdown)] border border-[var(--border-subtle)] shadow-lg z-50 overflow-hidden block cursor-default text-left pb-1.5"
      onClick$={(e) => e.stopPropagation()}
    >
      <span class="block px-4 pt-4 pb-3">
        <span class="flex items-start gap-3">
          <span class="block min-w-0 flex-1">
            <span class="block truncate text-base font-semibold text-[var(--text-primary)]" data-testid="project-menu-name">
              {leafName(folderPath)}
            </span>
            <span dir="rtl" class="block truncate text-xs text-[var(--text-muted)]" title={folderPath} data-testid="project-menu-path">
              {"‎" + displayPath(folderPath)}
            </span>
          </span>
          <LiquidMetalButton
            variant="secondary"
            class="shrink-0 flex items-center gap-1.5 px-3 py-1.5 text-xs"
            title={`Open this folder in ${fileManagerName()}`}
            testId="project-open-folder"
            onClick$={openFolder}
          >
            <LuFolderOpen class="h-3.5 w-3.5" />
            Open folder
          </LiquidMetalButton>
        </span>
        <span class="mt-2 flex items-center gap-2 text-xs text-[var(--text-secondary)]" data-testid="project-menu-status">
          <span
            class={`w-2 h-2 rounded-full shrink-0 ${
              status === "stopped"
                ? "bg-red-500"
                : status === "starting"
                  ? "bg-orange-500 animate-pulse"
                  : status === "working"
                    ? "bg-green-500 animate-pulse"
                    : "bg-green-500"
            }`}
          />
          {words}
        </span>
        {trouble.value && <span class="block mt-2 text-xs text-red-500">{trouble.value}</span>}
        {status === "stopped" && onReopen$ && (
          <LiquidMetalButton
            class="mt-2.5 flex w-full items-center justify-center gap-1.5 px-3 py-1.5 text-xs"
            onClick$={() => {
              onDone$();
              onReopen$(folderPath);
            }}
          >
            <LuRotateCw class="h-3.5 w-3.5" />
            Reopen project
          </LiquidMetalButton>
        )}
      </span>

      {o && o.conversations.length > 0 && (
        <span class="block border-t border-[var(--border-subtle)]" data-testid="project-menu-conversations">
          <span class={LABEL}>Conversations</span>
          {o.conversations.map((c) => (
            <button key={c.hash} type="button" class={ROW} data-testid="project-menu-conversation" onClick$={() => openConversation(c)} title={`${c.title ?? "Conversation"} · with ${c.aiName}`}>
              <span class="min-w-0 flex-1 truncate">{c.title ?? "Conversation"}</span>
              <span class="shrink-0 text-xs text-[var(--text-muted)]">{shortAgo(c.lastAt)}</span>
            </button>
          ))}
        </span>
      )}

      {o && o.kept.length > 0 && (
        <span class="block" data-testid="project-menu-kept">
          <span class={LABEL}>Memory</span>
          {o.kept.map((k) => (
            <button key={k.id} type="button" class={ROW} data-testid="project-menu-kept-item" onClick$={openMemory} title={k.text}>
              <span class="min-w-0 flex-1 truncate">{k.text}</span>
            </button>
          ))}
        </span>
      )}

      <span class="block mt-1 border-t border-[var(--border-subtle)] pt-1.5">
        <button type="button" class={ROW} data-testid="open-project-memory" onClick$={openMemory}>
          <span class="min-w-0 flex-1 truncate">Project memory</span>
          {counts && <span class="shrink-0 text-xs text-[var(--text-muted)]">{counts}</span>}
          <LuChevronRight class="h-3.5 w-3.5 shrink-0 self-center opacity-60" />
        </button>
        {(rulesFile || skills.length > 0) && (
          <span class="block px-4 py-1.5 text-xs text-[var(--text-muted)] truncate" data-testid="project-menu-brings" title={[rulesFile && `Rules: ${rulesFile}`, skills.length > 0 && `Skills: ${skills.join(", ")}`].filter(Boolean).join(" · ")}>
            {[rulesFile && `Rules: ${rulesFile}`, skills.length > 0 && `Skills: ${skills.join(", ")}`].filter(Boolean).join("  ·  ")}
          </span>
        )}
        {onClose$ && (
          <button
            type="button"
            class={`${ROW} text-[var(--text-secondary)]`}
            data-testid="project-close"
            onClick$={() => {
              onDone$();
              onClose$();
            }}
          >
            Close project
          </button>
        )}
      </span>
    </span>
  );
});
