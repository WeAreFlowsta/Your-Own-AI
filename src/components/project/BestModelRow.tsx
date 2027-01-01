/** Best model for this project: names it, and uses or downloads it. */
import { $, component$, useSignal, useVisibleTask$ } from "@builder.io/qwik";
import LiquidMetalButton from "../LiquidMetalButton";
import { SettingRow } from "./SettingRow";
import { useAiDataActions } from "../../contexts/AiDataContext";
import { markAgentModelQueued } from "../../utils/firstModel";
import { said } from "../../utils/said";
import { readBestModel, type BestModel } from "../../utils/projectModel";

export const BestModelRow = component$(() => {
  const { updateCustomAi } = useAiDataActions();
  const row = useSignal<BestModel | null>(null);
  const trouble = useSignal("");

  const read = $(async () => {
    row.value = await readBestModel().catch((e) => {
      console.warn("[Projects] the best model could not be worked out:", e);
      return null;
    });
  });
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => read());

  const go = $(async () => {
    const act = row.value?.act;
    if (!act) return;
    trouble.value = "";
    try {
      // The download runs in the background, its row in the tray.
      if (act.kind === "get") markAgentModelQueued(act.file, act.name);
      else await updateCustomAi(act.ai.id, { model: act.file });
      await read();
    } catch (e) {
      trouble.value = said("It could not be changed just now.", e);
    }
  });

  if (!row.value) return null;
  return (
    <SettingRow title="Best model for this project" says={row.value.says} tech={row.value.tech} testId="project-row-model">
      {row.value.act && (
        <LiquidMetalButton q:slot="control" variant="secondary" class="shrink-0 px-4 py-2 text-sm" testId="project-model-go" onClick$={go}>
          {row.value.act.label}
        </LiquidMetalButton>
      )}
      {trouble.value && <p role="alert" class="mt-2 text-sm text-red-500">{trouble.value}</p>}
    </SettingRow>
  );
});
