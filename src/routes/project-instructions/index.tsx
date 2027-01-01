/** Project instructions: what the AIs should know and follow in one
 *  project. Opened from its Project settings and from the work log. */
import { component$ } from "@builder.io/qwik";
import { type DocumentHead } from "@builder.io/qwik-city";
import { InstructionsEditor } from "../../components/project/InstructionsEditor";
import { ProjectPage } from "../../components/project/ProjectPage";
import { useHeaderWorkspace } from "../../hooks/useHeaderWorkspace";
import { useProjectPage } from "../../hooks/useProjectPage";

export default component$(() => {
  const ws = useHeaderWorkspace();
  const folder = useProjectPage(ws.folderPath);
  return (
    <ProjectPage title="Project instructions" folder={folder.value} ws={ws} testId="project-instructions-page">
      {folder.value && <InstructionsEditor folder={folder.value} />}
    </ProjectPage>
  );
});

export const head: DocumentHead = { title: "Project instructions" };
