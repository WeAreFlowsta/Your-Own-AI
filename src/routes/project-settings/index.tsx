/** Project settings: everything about one project that is set once, a row
 *  each, already filled in. Opened from the project's menu. */
import { component$ } from "@builder.io/qwik";
import { type DocumentHead } from "@builder.io/qwik-city";
import { ProjectPage } from "../../components/project/ProjectPage";
import { ProjectSettings } from "../../components/project/ProjectSettings";
import { useHeaderWorkspace } from "../../hooks/useHeaderWorkspace";
import { useProjectPage } from "../../hooks/useProjectPage";

export default component$(() => {
  const ws = useHeaderWorkspace();
  const folder = useProjectPage(ws.folderPath);
  return (
    <ProjectPage title="Project settings" folder={folder.value} ws={ws} testId="project-settings-page">
      {folder.value && <ProjectSettings folder={folder.value} openFolder={ws.folderPath.value} />}
    </ProjectPage>
  );
});

export const head: DocumentHead = { title: "Project settings" };
