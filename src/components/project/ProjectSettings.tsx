/** The rows of Project settings. A row says what it does and is filled in
 *  with how things are; one that does not apply to the project is absent. */
import { $, component$, useStore, useVisibleTask$ } from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import { invoke } from "@tauri-apps/api/core";
import LiquidMetalButton from "../LiquidMetalButton";
import { BestModelRow } from "./BestModelRow";
import { BringsRow } from "./BringsRow";
import { CopyRow } from "./CopyRow";
import { CheckRow } from "./CheckRow";
import { PermissionsRow } from "./PermissionsRow";
import { SettingRow } from "./SettingRow";
import { permissionModeForFolder, setPermissionModeForFolder, type AgentPermissionMode } from "../../utils/agentPermissions";
import { said } from "../../utils/said";
import { resolveBinaryPath } from "../../utils/helperBinary";
import { askAgain, readAllowed, type Allowed, type AskChoice, type Kept } from "../../utils/projectAsks";
import { choosePageProject, instructionsLine, readInstructions } from "../../utils/projectInstructions";
import { checkShown, readProjectSetup, saveProjectChoice, withChoice, type CheckChoice, type CopyChoice, type ProjectSetup } from "../../utils/projectSetup";

interface State {
  instructions: string;
  level: AgentPermissionMode | null;
  setup: ProjectSetup | null;
  allowed: Allowed | null;
  /** A choice was made here: a slower read from the records does not replace it. */
  chose: boolean;
  trouble: string;
}

export const ProjectSettings = component$<{ folder: string; openFolder: string | null }>((props) => {
  const nav = useNavigate();
  const s = useStore<State>({ instructions: "", level: null, setup: null, allowed: null, chose: false, trouble: "" });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const folder = track(() => props.folder);
    s.trouble = "";
    s.chose = false;
    const [instructions, level, setup] = await Promise.all([
      readInstructions(folder).then(instructionsLine, (e) => String(e)),
      permissionModeForFolder(folder),
      readProjectSetup(folder).catch(() => null),
    ]);
    if (props.folder !== folder) return;
    s.instructions = instructions;
    s.level = level;
    s.setup = setup;
    void readAllowed(resolveBinaryPath(), folder).then((allowed) => { if (props.folder === folder) s.allowed = allowed; }, (e) => console.warn("[Projects] what is allowed here could not be read:", e));
    // What another device saved since.
    const fresh = await readProjectSetup(folder, true).catch(() => null);
    if (fresh && props.folder === folder && !s.chose) s.setup = fresh;
  });

  const choose = $(async (what: "check" | "ask" | "copy", value: CheckChoice | AskChoice | CopyChoice) => {
    const was = s.setup;
    if (!was) return;
    s.chose = true;
    s.trouble = "";
    s.setup = withChoice(was, what, value);
    try {
      const taken = await saveProjectChoice(was.id, what, Object.keys(value).length ? value : null, props.folder);
      if (!taken) s.trouble = "Saved, but the open project has not taken it. Close the project and open it again.";
      // Always asking about something takes back what was allowed of it before.
      if (what === "ask") s.allowed = await readAllowed(resolveBinaryPath(), props.folder);
    } catch (e) {
      s.setup = was;
      s.trouble = said("It could not be saved just now.", e);
    }
  });

  const again = $(async (kept: Kept) => {
    s.trouble = "";
    try {
      s.allowed = await askAgain(resolveBinaryPath(), props.folder, kept);
    } catch (e) {
      s.trouble = said("It could not be changed just now.", e);
    }
  });

  const openInstructions = $(async () => {
    choosePageProject(props.folder);
    await nav("/project-instructions/");
  });

  const openChanges = $(async () => {
    choosePageProject(props.folder);
    await nav("/project-changes/");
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
      await invoke("set_agent_permission_mode", { mode: level }).catch((e) => {
        s.trouble = String(e);
      });
    }
  });

  return (
    <div class="flex flex-col gap-4">
      <SettingRow title="Project instructions" says="What your AIs should know and follow here." tech={s.instructions} testId="project-row-instructions">
        <LiquidMetalButton q:slot="control" variant="secondary" class="shrink-0 px-4 py-2 text-sm" testId="project-open-instructions" onClick$={openInstructions}>
          Open
        </LiquidMetalButton>
      </SettingRow>

      {s.setup && checkShown(s.setup).applies && <CheckRow setup={s.setup} onChoose$={$((c: CheckChoice) => choose("check", c))} />}

      <PermissionsRow
        level={s.level}
        ask={s.setup?.choices.ask}
        allowed={s.setup ? s.allowed : null}
        documents={!!s.setup && !checkShown(s.setup).applies}
        onLevel$={setLevel}
        onAsk$={$((c: AskChoice) => choose("ask", c))}
        onAskAgain$={again}
      />
      <BringsRow folder={props.folder} open={props.openFolder === props.folder} />
      <BestModelRow />
      {s.setup?.git && (
        <CopyRow folder={props.folder} on={!!s.setup.choices.copy?.on} whyNot={s.setup.copy_why_not} onFlip$={$((on: boolean) => choose("copy", on ? { on } : {}))} />
      )}
      <SettingRow title="Changes" says="What your AIs changed here, file by file, and who did it." testId="project-row-changes">
        <LiquidMetalButton q:slot="control" variant="secondary" class="shrink-0 px-4 py-2 text-sm" testId="project-open-changes" onClick$={openChanges}>
          Open
        </LiquidMetalButton>
      </SettingRow>
      {s.trouble && <p role="alert" class="text-sm text-red-500" data-testid="project-settings-trouble">{s.trouble}</p>}
    </div>
  );
});
