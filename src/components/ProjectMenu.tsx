/**
 * The open project's menu, under its name in the header. Three levels,
 * read top to bottom: the project as a thing (its name largest, where it
 * is, what it is doing, Open folder); the way back into its most recent
 * conversations, each with the face of the AI it was held with; and the
 * things to do with the project as a whole, as buttons: close it, open its
 * memory, or open its settings. What is set while working (permissions, how
 * much to show, how full the context is) is under the composer too.
 */
import { component$, useSignal, useVisibleTask$, $, type QRL } from "@builder.io/qwik";
import { useLocation, useNavigate } from "@builder.io/qwik-city";
import { LuFolderOpen, LuRotateCw, LuBrain, LuHistory, LuSettings2, LuX } from "@qwikest/icons/lucide";
import LiquidMetalButton from "./LiquidMetalButton";
import { choosePageProject } from "../utils/projectInstructions";
import { useAiData } from "../contexts/AiDataContext";
import { getConversationTitleOverride, sanitizeTitle } from "../utils/conversationResume";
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

export default component$<ProjectMenuProps>(({ folderPath, status, skills, rulesFile, onReopen$, onClose$, onDone$ }) => {
  const nav = useNavigate();
  const loc = useLocation();
  const overview = useSignal<ProjectOverview | null>(() => overviewSeen(folderPath));
  const aiData = useAiData();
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

  const openSettings = $(async () => {
    onDone$();
    choosePageProject(folderPath);
    await nav("/project-settings/");
  });

  const openChanges = $(async () => {
    onDone$();
    choosePageProject(folderPath);
    await nav("/project-changes/");
  });

  const o = overview.value;
  // The face of each AI, by the key its conversations carry.
  const pictures: Record<string, string> = {};
  for (const ai of (aiData.userDefinedAis || []) as { id: string; agentPubKey?: string }[]) {
    const url = ai.agentPubKey ? aiData.thumbnailObjectUrls?.[ai.id] : null;
    if (ai.agentPubKey && url) pictures[ai.agentPubKey] = url;
  }
  const more = o ? o.conversationCount - o.conversations.length : 0;
  const brings = [rulesFile && `Instructions: ${rulesFile}`, skills.length > 0 && `Skills: ${skills.join(", ")}`].filter(Boolean) as string[];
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
      class="absolute right-0 top-full mt-2 w-[38rem] max-w-[94vw] rounded-2xl bg-[var(--bg-dropdown)] border border-[var(--border-subtle)] shadow-xl z-50 overflow-hidden block cursor-default text-left"
      onClick$={(e) => e.stopPropagation()}
    >
      {/* The project. */}
      <span class="block px-6 pt-6 pb-5">
        <span class="flex items-start gap-4">
          <span class="block min-w-0 flex-1">
            <span class="block truncate text-xl font-varela text-[var(--text-primary)]" data-testid="project-menu-name">
              {leafName(folderPath)}
            </span>
            <span dir="rtl" class="mt-1 block truncate text-left text-sm text-[var(--text-muted)]" title={folderPath} data-testid="project-menu-path">
              {"\u200e" + displayPath(folderPath)}
            </span>
          </span>
          <LiquidMetalButton
            variant="secondary"
            class="shrink-0 flex items-center gap-2 px-4 py-2 text-sm"
            title={`Open this folder in ${fileManagerName()}`}
            testId="project-open-folder"
            onClick$={openFolder}
          >
            <LuFolderOpen class="h-4 w-4" />
            Open folder
          </LiquidMetalButton>
        </span>
        <span class="mt-3 flex items-center gap-2 text-sm text-[var(--text-secondary)]" data-testid="project-menu-status">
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
        {trouble.value && <span class="block mt-3 text-sm text-red-500">{trouble.value}</span>}
        {status === "stopped" && onReopen$ && (
          <LiquidMetalButton
            class="mt-4 flex w-full items-center justify-center gap-2 px-4 py-2 text-sm"
            onClick$={() => {
              onDone$();
              onReopen$(folderPath);
            }}
          >
            <LuRotateCw class="h-4 w-4" />
            Reopen project
          </LiquidMetalButton>
        )}
      </span>

      {/* The way back into it. */}
      <span class="block border-t border-[var(--border-subtle)] pt-4 pb-3" data-testid="project-menu-conversations">
        <span class="flex items-baseline justify-between px-6 pb-2">
          <span class="text-sm font-semibold text-[var(--text-primary)]">Recent conversations</span>
          {more > 0 && <span class="text-xs text-[var(--text-muted)]" data-testid="project-menu-count">{o!.conversationCount} in all</span>}
        </span>
        {o && o.conversations.length > 0 ? (
          o.conversations.map((c) => (
            <button
              key={c.hash}
              type="button"
              data-testid="project-menu-conversation"
              onClick$={() => openConversation(c)}
              class="flex w-full items-center gap-3.5 px-6 py-2.5 text-left hover:bg-[var(--bg-dropdown-hover)] cursor-pointer border-none bg-transparent"
            >
              {pictures[c.agentKey] ? (
                <img src={pictures[c.agentKey]} alt={c.aiName} width={36} height={36} class="w-9 h-9 shrink-0 rounded-full object-cover" />
              ) : (
                <span class="w-9 h-9 shrink-0 rounded-full bg-[var(--bg-main)] flex items-center justify-center text-sm font-semibold text-[var(--text-secondary)]">
                  {(c.aiName || "?").charAt(0).toUpperCase()}
                </span>
              )}
              <span class="block min-w-0 flex-1">
                <span class="block truncate text-sm text-[var(--text-primary)]">{getConversationTitleOverride(c.hash) ?? sanitizeTitle(c.title)}</span>
                <span class="block truncate text-xs text-[var(--text-muted)]">
                  {c.aiName} · {shortAgo(c.lastAt)}
                </span>
              </span>
            </button>
          ))
        ) : (
          <span class="block px-6 py-2 text-sm text-[var(--text-muted)]" data-testid="project-menu-empty">
            {o ? "Conversations held in this project will gather here." : "\u00a0"}
          </span>
        )}
      </span>

      {brings.length > 0 && (
        <span class="block truncate border-t border-[var(--border-subtle)] px-6 py-3 text-xs text-[var(--text-muted)]" data-testid="project-menu-brings" title={brings.join(" · ")}>
          {brings.join("  ·  ")}
        </span>
      )}

      {/* The project as a whole: close it, its memory, its settings. */}
      <span class="flex flex-wrap items-center justify-between gap-3 whitespace-nowrap border-t border-[var(--border-subtle)] bg-[var(--bg-card)] px-6 py-4">
        {onClose$ ? (
          <LiquidMetalButton
            variant="secondary"
            class="flex items-center gap-2 px-4 py-2 text-sm"
            testId="project-close"
            onClick$={() => {
              onDone$();
              onClose$();
            }}
          >
            <LuX class="h-4 w-4" />
            Close project
          </LiquidMetalButton>
        ) : (
          <span />
        )}
        <span class="flex items-center gap-3">
          <LiquidMetalButton variant="secondary" class="flex items-center gap-2 px-4 py-2 text-sm" testId="open-project-changes" onClick$={openChanges}>
            <LuHistory class="h-4 w-4" />
            Changes
          </LiquidMetalButton>
          <LiquidMetalButton variant="secondary" class="flex items-center gap-2 px-4 py-2 text-sm" testId="open-project-memory" title={memoryLine(o) || undefined} onClick$={openMemory}>
            <LuBrain class="h-4 w-4" />
            Memory
          </LiquidMetalButton>
          <LiquidMetalButton class="flex items-center gap-2 px-4 py-2 text-sm" testId="open-project-settings" onClick$={openSettings}>
            <LuSettings2 class="h-4 w-4" />
            Project settings
          </LiquidMetalButton>
        </span>
      </span>
    </span>
  );
});
