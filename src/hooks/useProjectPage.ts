/** Which project a project's own pages are about: the one chosen on the way
 *  in (its menu, or a list of projects), else the open one. Choosing
 *  another while the page is open moves the page to it. */
import { useComputed$, useSignal, useVisibleTask$, type Signal } from "@builder.io/qwik";
import { PROJECT_PAGE_EVENT, projectPageFolder } from "../utils/projectInstructions";

export function useProjectPage(openFolder: Signal<string | null>) {
  const chosen = useSignal<string | null>(null);

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    const read = () => {
      chosen.value = projectPageFolder();
    };
    read();
    window.addEventListener(PROJECT_PAGE_EVENT, read);
    cleanup(() => window.removeEventListener(PROJECT_PAGE_EVENT, read));
  });

  return useComputed$(() => chosen.value ?? openFolder.value);
}
