/** The frame of a project's own pages: the app's header, the way back, the
 *  page's name and the project it is about. */
import { $, component$, Slot } from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import AppHeader from "../AppHeader";
import LiquidMetalButton from "../LiquidMetalButton";
import { BackButton } from "../BackButton";
import type { useHeaderWorkspace } from "../../hooks/useHeaderWorkspace";
import { projectName, projectPageFolder } from "../../utils/projectInstructions";
import { displayPath } from "../../utils/projectOverview";

interface ProjectPageProps {
  title: string;
  folder: string | null;
  ws: ReturnType<typeof useHeaderWorkspace>;
  testId: string;
  /** In place of the project's name and folder. */
  under?: string;
}

export const ProjectPage = component$<ProjectPageProps>(({ title, folder, ws, testId, under }) => {
  const nav = useNavigate();
  // The project it was about was closed here: there is nothing left to show.
  const close = $(async () => {
    await ws.closeFolder$();
    if (!projectPageFolder()) await nav("/chat/");
  });
  return (
    <div class="flex flex-col h-screen bg-[var(--bg-main)]" data-testid={testId}>
      <AppHeader
        currentModel={null}
        handleNewQuestion$={() => nav("/chat/")}
        handleModelsClick$={() => nav("/setup/")}
        folderPath={ws.folderPath.value}
        folderStatus={ws.folderStatus.value}
        onCloseFolder$={close}
        buildInstalled={ws.buildInstalled.value}
        recentFolders={ws.recentFolders.value}
        onOpenFolder$={ws.openFolder$}
        onBrowseFolder$={ws.browseFolder$}
        onOpenConversations$={ws.openConversations$}
      />
      <div class="flex-1 overflow-y-auto">
        {/* Room under the last row for the notice in the corner. */}
        <div class="max-w-3xl mx-auto px-5 pt-8 pb-32">
          <div class="flex items-center gap-3 mb-6">
            <BackButton />
            <div class="min-w-0">
              <h1 class="text-2xl font-bold text-[var(--text-primary)] font-varela">{title}</h1>
              {under ? (
                <p class="break-all font-mono text-[13px] text-[var(--text-secondary)]" data-testid="project-page-under">{under}</p>
              ) : folder && (
                <p class="truncate text-sm text-[var(--text-secondary)]" title={folder} data-testid="project-page-name">
                  {projectName(folder)}
                  <span class="ml-2 font-mono text-xs text-[var(--text-muted)]">{displayPath(folder)}</span>
                </p>
              )}
            </div>
            {folder && ws.folderPath.value !== folder && ws.buildInstalled.value && (
              <LiquidMetalButton variant="secondary" class="ml-auto shrink-0 px-4 py-2 text-sm" testId="project-page-open" onClick$={() => ws.openFolder$(folder)}>
                Open project
              </LiquidMetalButton>
            )}
          </div>
          <Slot />
        </div>
      </div>
    </div>
  );
});
