/** The rows of Project settings. A row says what it does and is filled in
 *  with how things are; one that does not apply to the project is absent. */
import { $, component$, useStore, useVisibleTask$ } from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import { invoke } from "@tauri-apps/api/core";
import LiquidMetalButton from "../LiquidMetalButton";
import { SettingRow } from "./SettingRow";
import { permissionModeForFolder, setPermissionModeForFolder, type AgentPermissionMode } from "../../utils/agentPermissions";
import { PERMISSION_HINTS, PERMISSION_NAMES } from "../../utils/projectContext";
import { choosePageProject, instructionsLine, readInstructions } from "../../utils/projectInstructions";

interface State {
  instructions: string;
  level: AgentPermissionMode | null;
  trouble: string;
}

export const ProjectSettings = component$<{ folder: string; openFolder: string | null }>((props) => {
  const nav = useNavigate();
  const s = useStore<State>({ instructions: "", level: null, trouble: "" });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const folder = track(() => props.folder);
    s.trouble = "";
    const [instructions, level] = await Promise.all([
      readInstructions(folder).then(instructionsLine, (e) => String(e)),
      permissionModeForFolder(folder),
    ]);
    if (props.folder !== folder) return;
    s.instructions = instructions;
    s.level = level;
  });

  const openInstructions = $(async () => {
    choosePageProject(props.folder);
    await nav("/project-instructions/");
  });

  const setLevel = $(async (level: AgentPermissionMode) => {
    if (s.level === level) return;
    const was = s.level;
    s.level = level;
    s.trouble = "";
    try {
      await setPermissionModeForFolder(props.folder, level);
    } catch (e) {
      s.level = was;
      s.trouble = String(e);
      return;
    }
    // The open session goes by it from its next action.
    if (props.openFolder === props.folder) {
      await invoke("set_agent_permission_mode", { mode: level }).catch((e) => console.warn("[Projects] the open session did not take the level:", e));
    }
  });

  return (
    <div class="flex flex-col gap-4">
      <SettingRow title="Project instructions" says="What your AIs should know and follow here." tech={s.instructions} testId="project-row-instructions">
        <LiquidMetalButton q:slot="control" variant="secondary" class="shrink-0 px-4 py-2 text-sm" testId="project-open-instructions" onClick$={openInstructions}>
          Open
        </LiquidMetalButton>
      </SettingRow>

      <SettingRow title="Permissions" says={s.level ? PERMISSION_HINTS[s.level] : "\u00a0"} testId="project-row-permissions">
        <div class="mt-3 flex overflow-hidden rounded-full border border-[var(--border-subtle)]" role="group" aria-label="Permissions">
          {(["ask", "auto", "all"] as const).map((level, i) => (
            <button
              key={level}
              type="button"
              data-testid={`project-level-${level}`}
              aria-pressed={s.level === level}
              onClick$={() => setLevel(level)}
              class={`flex-1 py-2 text-sm ${i > 0 ? "border-l border-[var(--border-subtle)]" : ""} ${
                s.level === level
                  ? "bg-[var(--bg-dropdown-hover)] font-medium text-[var(--text-primary)]"
                  : "cursor-pointer text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              {PERMISSION_NAMES[level]}
            </button>
          ))}
        </div>
      </SettingRow>
      {s.trouble && <p class="text-sm text-red-500" data-testid="project-settings-trouble">{s.trouble}</p>}
    </div>
  );
});
