/** What the project brings along, and the answer that was given to it. Only
 *  where it brings something. */
import { $, component$, useSignal, useVisibleTask$ } from "@builder.io/qwik";
import { SettingRow } from "./SettingRow";
import { Switch } from "./Switch";
import { resolveBinaryPath } from "../../utils/helperBinary";
import { bringsWords, readBrings, saveBrings, type Brings } from "../../utils/projectBrings";
import { said } from "../../utils/said";

export const BringsRow = component$<{ folder: string; open: boolean }>(({ folder, open }) => {
  const brings = useSignal<Brings | null>(null);
  const line = useSignal("");
  const trouble = useSignal("");

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const at = track(() => folder);
    brings.value = null;
    line.value = "";
    trouble.value = "";
    const now = await readBrings(resolveBinaryPath(), at).catch((e) => void console.warn("[Projects] what it brings along could not be read:", e));
    if (folder === at) brings.value = now ?? null;
  }, { strategy: "document-ready" });

  const flip = $(async (on: boolean) => {
    line.value = "";
    trouble.value = "";
    try {
      brings.value = await saveBrings(resolveBinaryPath(), folder, on);
      if (open) line.value = `They are ${on ? "on" : "off"} from the next time you open this project.`;
    } catch (e) {
      trouble.value = said("It could not be saved just now.", e);
    }
  });

  if (!brings.value?.kinds.length) return null;
  return (
    <SettingRow
      title="Extras this project comes with"
      says={`It has ${bringsWords(brings.value.kinds)}. They can run programs on your computer. Turn them on only if you trust where this project came from.`}
      tech={brings.value.kinds.join(", ")}
      testId="project-row-brings"
    >
      <Switch q:slot="control" on={brings.value.used} label="Extras this project comes with" testId="project-brings-switch" onFlip$={flip} />
      {line.value && <p role="status" class="mt-2 text-sm text-[var(--text-secondary)]" data-testid="project-brings-line">{line.value}</p>}
      {trouble.value && <p role="alert" class="mt-2 text-sm text-red-500">{trouble.value}</p>}
    </SettingRow>
  );
});
