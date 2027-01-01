/**
 * Project instructions: what the AIs should know and follow in one
 * project. Opened from the project's menu; the project is the one chosen
 * there, or the open one.
 */
import { component$, useSignal, useVisibleTask$ } from "@builder.io/qwik";
import { type DocumentHead, useNavigate } from "@builder.io/qwik-city";
import AppHeader from "../../components/AppHeader";
import { BackButton } from "../../components/BackButton";
import { InstructionsEditor } from "../../components/project/InstructionsEditor";
import { useHeaderWorkspace } from "../../hooks/useHeaderWorkspace";
import { projectName, projectPageFolder } from "../../utils/projectInstructions";

export default component$(() => {
  const nav = useNavigate();
  const headerWs = useHeaderWorkspace();
  const chosen = useSignal<string | null>(null);

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    chosen.value = projectPageFolder();
  });

  const folder = chosen.value ?? headerWs.folderPath.value;

  return (
    <div class="flex flex-col h-screen bg-[var(--bg-main)]">
      <AppHeader
        currentModel={null}
        handleNewQuestion$={() => nav("/chat/")}
        handleModelsClick$={() => nav("/setup/")}
        folderPath={headerWs.folderPath.value}
        folderStatus={headerWs.folderStatus.value}
        onCloseFolder$={headerWs.closeFolder$}
        buildInstalled={headerWs.buildInstalled.value}
        recentFolders={headerWs.recentFolders.value}
        onOpenFolder$={headerWs.openFolder$}
        onBrowseFolder$={headerWs.browseFolder$}
        onOpenConversations$={headerWs.openConversations$}
      />
      <div class="flex-1 overflow-y-auto">
        <div class="max-w-3xl mx-auto px-5 py-8">
          <div class="flex items-center gap-3 mb-6">
            <BackButton />
            <div class="min-w-0">
              <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela">Project instructions</h2>
              {folder && <p class="truncate text-sm text-[var(--text-secondary)]">{projectName(folder)}</p>}
            </div>
          </div>
          {folder && <InstructionsEditor folder={folder} />}
        </div>
      </div>
    </div>
  );
});

export const head: DocumentHead = { title: "Project instructions" };
