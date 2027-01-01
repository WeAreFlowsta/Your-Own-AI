/** Settings, Projects: the recent ones, each with its own settings; those
 *  that are on another of the person's devices; and how much the AI may do
 *  without asking in a new one. */
import { $, component$, useSignal, useStore, useVisibleTask$, type QRL } from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import { LuChevronRight } from "@qwikest/icons/lucide";
import { invoke } from "@tauri-apps/api/core";
import { readRecentFolders, recordRecentFolder } from "../../hooks/useAgentSession";
import { PERMISSION_MODE_COPY, type AgentPermissionMode } from "../../utils/agentPermissions";
import { said } from "../../utils/said";
import { displayPath } from "../../utils/projectOverview";
import { chooseProjectFolder, projectsElsewhere, type ProjectElsewhere } from "../../utils/projectFolder";
import { choosePageProject, projectName } from "../../utils/projectInstructions";

interface Props {
  openFolder: string | null;
  level: AgentPermissionMode;
  onLevel$: QRL<(level: AgentPermissionMode) => void>;
}

/** More than these wait behind "Show all". */
const SHOWN = 5;
const LINE = "flex min-h-12 w-full items-center gap-3 border-0 border-b border-[var(--border-subtle)] bg-transparent py-2 text-left";

export const ProjectsSection = component$<Props>(({ openFolder, level, onLevel$ }) => {
  const nav = useNavigate();
  const s = useStore<{ here: string[]; elsewhere: ProjectElsewhere[]; trouble: string; read: boolean }>({ here: [], elsewhere: [], trouble: "", read: false });
  const all = useSignal(false);

  const openSettings = $(async (folder: string) => {
    choosePageProject(folder);
    await nav("/project-settings/");
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const open = track(() => openFolder);
    const recent = [...new Set([open, ...readRecentFolders()].filter((f): f is string => !!f))];
    const there = await Promise.all(recent.map((path) => invoke<boolean>("path_is_dir", { path }).catch(() => true)));
    s.here = recent.filter((_, i) => there[i]);
    s.elsewhere = await projectsElsewhere(s.here);
    s.read = true;
    // With the page, not when it is scrolled to: nothing moves under the eye.
  }, { strategy: "document-ready" });

  const choose = $(async (p: ProjectElsewhere) => {
    s.trouble = "";
    try {
      const got = await chooseProjectFolder(p.id, p.name);
      if (!got) return;
      if (got.same) {
        recordRecentFolder(got.folder);
        await openSettings(got.folder);
      }
      else s.trouble = `${projectName(got.folder)} is another project, so it was not taken for ${p.name}. Choose the folder that holds ${p.name} on this computer.`;
    } catch (e) {
      s.trouble = said("The folder could not be chosen just now.", e);
    }
  });

  const elsewhere = all.value ? s.elsewhere : s.elsewhere.slice(0, SHOWN);
  return (
    <section id="settings-projects" class="scroll-mt-[9.5rem] rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-card)] p-6">
      <h2 class="mb-2 font-varela text-2xl font-bold text-[var(--text-primary)]">Projects</h2>
      {s.read && s.here.length + s.elsewhere.length === 0 && (
        <p class="mb-1 text-sm text-[var(--text-secondary)]" data-testid="settings-projects-none">Open a folder from the chat and your AI can work in it. The projects you open are listed here.</p>
      )}
      {s.here.map((folder) => (
        <button key={folder} type="button" class={`${LINE} cursor-pointer`} title={folder} data-testid="settings-project" onClick$={() => openSettings(folder)}>
          <span class="min-w-0 flex-1 truncate text-[15px] text-[var(--text-primary)]">
            {projectName(folder)}
            <span class="ml-2 font-mono text-xs text-[var(--text-muted)]">{displayPath(folder)}</span>
          </span>
          {folder === openFolder && <span class="shrink-0 text-sm text-green-600 dark:text-green-400">Open now</span>}
          <LuChevronRight class="h-4 w-4 shrink-0 text-[var(--text-secondary)]" aria-hidden="true" />
        </button>
      ))}
      {s.elsewhere.length > 0 && (
        <div data-testid="settings-projects-elsewhere">
          <h3 class="mt-5 text-sm font-semibold text-[var(--text-primary)]">On your other devices</h3>
          <p class="mt-0.5 text-sm text-[var(--text-secondary)]">Files do not travel between your devices yet. If you have one of these here too, choose its folder.</p>
          {elsewhere.map((p) => (
            <div key={p.id} class={LINE} data-testid="settings-project-elsewhere">
              <span class="min-w-0 flex-1 truncate text-[15px] text-[var(--text-primary)]">{p.name}</span>
              <button type="button" class="shrink-0 cursor-pointer text-sm font-medium text-[var(--text-link)] hover:underline" data-testid="settings-project-choose" onClick$={() => choose(p)}>
                Choose its folder
              </button>
            </div>
          ))}
          {!all.value && s.elsewhere.length > SHOWN && (
            <button type="button" class="mt-2 cursor-pointer text-sm font-medium text-[var(--text-link)] hover:underline" data-testid="settings-projects-all" onClick$={() => (all.value = true)}>
              Show all {s.elsewhere.length}
            </button>
          )}
        </div>
      )}
      {s.trouble && (
        <p role="alert" class="mt-3 text-sm text-[var(--text-primary)]" data-testid="settings-projects-trouble">
          {s.trouble}
        </p>
      )}
      <h3 class={`mb-2.5 text-sm font-semibold text-[var(--text-primary)] mt-5`}>Permissions for new projects</h3>
      <div class="grid grid-cols-1 gap-2 sm:grid-cols-3">
        {(["ask", "auto", "all"] as const).map((mode) => (
          <button
            key={mode}
            type="button"
            data-testid={`settings-level-${mode}`}
            onClick$={() => onLevel$(mode)}
            aria-pressed={level === mode}
            class={`flex flex-col items-start justify-start rounded-xl border border-[var(--border-subtle)] p-3 text-left transition-colors ${
              level === mode ? "bg-[var(--bg-button-primary)] text-[var(--text-button-primary)]" : "cursor-pointer bg-[var(--bg-main)] text-[var(--text-primary)] hover:opacity-90"
            }`}
          >
            <span class="block text-sm font-semibold">{PERMISSION_MODE_COPY[mode].label}</span>
            <span class={`mt-1 block text-xs ${level === mode ? "" : "text-[var(--text-secondary)]"}`}>{PERMISSION_MODE_COPY[mode].hint}</span>
          </button>
        ))}
      </div>
    </section>
  );
});
