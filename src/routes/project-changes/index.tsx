/** What was changed in a project, file by file, and who did it. Opened from
 *  the project's menu and its settings. */
import { component$ } from "@builder.io/qwik";
import { type DocumentHead } from "@builder.io/qwik-city";
import { ChangesList } from "../../components/project/ChangesList";
import { ProjectPage } from "../../components/project/ProjectPage";
import { useHeaderWorkspace } from "../../hooks/useHeaderWorkspace";
import { useProjectPage } from "../../hooks/useProjectPage";

export default component$(() => {
  const ws = useHeaderWorkspace();
  const folder = useProjectPage(ws.folderPath);
  return (
    <ProjectPage title="Changes" folder={folder.value} ws={ws} testId="project-changes-page">
      {folder.value && <ChangesList folder={folder.value} />}
    </ProjectPage>
  );
});

export const head: DocumentHead = { title: "Changes" };
