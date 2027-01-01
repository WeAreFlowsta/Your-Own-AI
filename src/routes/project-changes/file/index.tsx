/** One file's changes, newest first. */
import { component$, useSignal, useVisibleTask$ } from "@builder.io/qwik";
import { type DocumentHead } from "@builder.io/qwik-city";
import { FileChanges } from "../../../components/project/FileChanges";
import { ProjectPage } from "../../../components/project/ProjectPage";
import { useHeaderWorkspace } from "../../../hooks/useHeaderWorkspace";
import { useProjectPage } from "../../../hooks/useProjectPage";
import { chosenFile } from "../../../utils/projectHistory";

export default component$(() => {
  const ws = useHeaderWorkspace();
  const folder = useProjectPage(ws.folderPath);
  const file = useSignal("");
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    file.value = chosenFile();
  }, { strategy: "document-ready" });
  const path = file.value;
  return (
    <ProjectPage title={path.split("/").pop() || "Changes"} under={path.includes("/") ? path : undefined} folder={folder.value} ws={ws} testId="file-changes-page">
      {folder.value && path && <FileChanges folder={folder.value} path={path} />}
    </ProjectPage>
  );
});

export const head: DocumentHead = { title: "Changes" };
