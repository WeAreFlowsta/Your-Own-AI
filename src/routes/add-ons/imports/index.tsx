/**
 * Add-ons > Imports - conversations from other AI tools, brought into Your
 * Own AI. A tool that keeps its sessions on this computer has a row with
 * two choices, "Import once" and "Realtime sync"; export files from the web
 * products come in through the card below. Nothing is read until the
 * person chooses.
 */
import { component$, useSignal, useStore, useVisibleTask$, $ } from "@builder.io/qwik";
import { useNavigate, type DocumentHead } from "@builder.io/qwik-city";
import { BackButton } from "../../../components/BackButton";
import { LuChevronDown, LuChevronRight, LuDownload } from "@qwikest/icons/lucide";
import AppHeader from "../../../components/AppHeader";
import { useHeaderWorkspace } from "../../../hooks/useHeaderWorkspace";
import LiquidMetalButton from "../../../components/LiquidMetalButton";
import { ThemedSelect } from "../../../components/ThemedSelect";
import ImportHistoryCard from "../../../components/ImportHistoryCard";
import { type ToolStatus, type ToolChoice, toolName, toolLine, folderChange } from "../../../utils/toolImports";

export default component$(() => {
  const nav = useNavigate();
  const headerWs = useHeaderWorkspace();
  const currentModel = useSignal<string | null>(null);
  const showModelWidget = useSignal(false);
  const store = useStore({
    tools: [] as ToolStatus[],
    ais: [] as { id: string; name: string }[],
    /** The AI picked for each tool before a choice is made. */
    pick: {} as Record<string, string>,
    /** Whose options are open. */
    open: "" as string,
    error: "",
    loaded: false,
  });

  const refresh = $(async () => {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      store.tools = await invoke<ToolStatus[]>("tool_import_status");
    } catch (e) {
      store.error = String(e);
    }
    store.loaded = true;
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    const { getLocalCustomAis } = await import("../../../utils/localAiStorage");
    store.ais = (await getLocalCustomAis())
      .filter((ai) => ai.status === "active" && ai.agentPubKey)
      .map((ai) => ({ id: ai.agentPubKey as string, name: ai.name }));
    await refresh();
    const { listen } = await import("@tauri-apps/api/event");
    const unlisten = await listen("tool-import-progress", () => { refresh(); });
    // The counts move while a pass is at work.
    const timer = setInterval(() => { if (store.tools.some((t) => t.running || t.choice.mode !== "off")) refresh(); }, 5000);
    cleanup(() => { unlisten(); clearInterval(timer); });
  });

  const set = $(async (choice: ToolChoice) => {
    store.error = "";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      store.tools = await invoke<ToolStatus[]>("tool_import_set", { choice });
    } catch (e) {
      store.error = String(e);
    }
  });

  const handleNewQuestion = $(() => { nav("/chat"); });
  const handleModelsClick = $(() => { nav("/setup"); });

  return (
    <div class="flex flex-col h-screen bg-[var(--bg-main)]">
      <div class="relative z-20">
        <AppHeader
          handleNewQuestion$={handleNewQuestion}
          handleModelsClick$={handleModelsClick}
          currentModel={currentModel.value}
          folderPath={headerWs.folderPath.value}
          folderStatus={headerWs.folderStatus.value}
          onCloseFolder$={headerWs.closeFolder$}
          buildInstalled={headerWs.buildInstalled.value}
          recentFolders={headerWs.recentFolders.value}
          onOpenFolder$={headerWs.openFolder$}
          onBrowseFolder$={headerWs.browseFolder$}
          onOpenConversations$={headerWs.openConversations$}
          showModelWidget={showModelWidget.value && currentModel.value !== null}
        />
      </div>

      <div class="flex-1 overflow-y-auto">
        <div class="max-w-4xl mx-auto px-4 py-8">
          <div class="flex items-center gap-3">
            <BackButton />
            <h1 class="flex items-center gap-2 text-2xl font-semibold text-[var(--text-primary)]">
              <LuDownload class="h-6 w-6 text-[var(--text-secondary)]" /> Imports
            </h1>
          </div>
          <p class="mt-1 text-[var(--text-secondary)]">
            Bring your conversations from other AI tools into Your Own AI. They go to the AI you pick, all your AIs can find them in memory, and they follow you to your other devices.
          </p>

          <h2 class="mt-8 text-lg font-semibold text-[var(--text-primary)]">On this computer</h2>
          <div class="mt-3 flex flex-col gap-3" data-testid="tool-imports">
            {store.loaded && store.tools.filter((t) => t.found).length === 0 && (
              <p class="rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-card)] p-4 text-sm text-[var(--text-secondary)]" data-testid="tool-imports-none">
                No sessions from Claude Code, Codex, Cursor or OpenCode were found on this computer.
              </p>
            )}
            {store.tools.filter((t) => t.found).map((t) => {
              const tool = t.tool;
              const choice = t.choice;
              const on = choice.mode === "realtime";
              const busy = t.running || choice.mode === "once";
              const ai = choice.aiId || store.pick[tool] || store.ais[0]?.id || "";
              const aiName = store.ais.find((a) => a.id === ai)?.name ?? choice.aiName;
              const picked = { ...choice, aiId: ai, aiName };
              const opened = store.open === tool;
              return (
                <div key={tool} class="rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-card)] p-4" data-testid={`tool-import-${tool}`} data-mode={choice.mode}>
                  <div class="flex flex-wrap items-center gap-3">
                    <div class="min-w-0 flex-1">
                      <h3 class="text-base font-semibold text-[var(--text-primary)]">{toolName(tool)}</h3>
                      <p class="mt-0.5 text-sm text-[var(--text-secondary)]" data-testid={`tool-import-line-${tool}`}>{toolLine(t)}</p>
                    </div>
                    {on ? (
                      <LiquidMetalButton variant="secondary" class="h-9 px-4 text-sm" testId={`tool-import-off-${tool}`} onClick$={() => set({ ...picked, mode: "off" })}>
                        Turn off
                      </LiquidMetalButton>
                    ) : (
                      <>
                        <LiquidMetalButton variant="secondary" class="h-9 px-4 text-sm" disabled={busy || !ai} testId={`tool-import-once-${tool}`} onClick$={() => set({ ...picked, mode: "once" })}>
                          Import once
                        </LiquidMetalButton>
                        <LiquidMetalButton class="h-9 px-4 text-sm" disabled={busy || !ai} testId={`tool-import-realtime-${tool}`} onClick$={() => set({ ...picked, mode: "realtime" })}>
                          Realtime sync
                        </LiquidMetalButton>
                      </>
                    )}
                  </div>

                  <button
                    type="button"
                    data-testid={`tool-import-options-${tool}`}
                    aria-expanded={opened}
                    onClick$={() => { store.open = opened ? "" : tool; }}
                    class="mt-3 inline-flex items-center gap-1 bg-transparent border-none p-0 text-xs text-[var(--text-muted)] cursor-pointer hover:text-[var(--text-secondary)]"
                  >
                    {opened ? <LuChevronDown class="h-3.5 w-3.5" /> : <LuChevronRight class="h-3.5 w-3.5" />} Options
                  </button>

                  {opened && (
                    <div class="mt-3 space-y-4 border-t border-[var(--border-subtle)] pt-3" data-testid={`tool-import-panel-${tool}`}>
                      <div>
                        <label class="block text-sm text-[var(--text-primary)]" for={`tool-import-ai-${tool}`}>Goes to</label>
                        {choice.aiId && t.taken > 0 ? (
                          <p class="mt-1 text-sm text-[var(--text-secondary)]">{choice.aiName}. What is already here stays with that AI.</p>
                        ) : (
                          <ThemedSelect
                            id={`tool-import-ai-${tool}`}
                            class="mt-1 w-64 max-w-full"
                            value={ai}
                            placeholder="Pick an AI"
                            options={store.ais.map((a) => ({ value: a.id, label: a.name }))}
                            onChange$={(value) => {
                              store.pick[tool] = value;
                              if (choice.mode !== "off") set({ ...choice, aiId: value, aiName: store.ais.find((a) => a.id === value)?.name ?? "" });
                            }}
                          />
                        )}
                      </div>

                      <label class="flex items-start gap-2 text-sm text-[var(--text-primary)]">
                        <input
                          type="checkbox"
                          class="mt-1"
                          data-testid={`tool-import-only-person-${tool}`}
                          checked={choice.onlyPerson}
                          onChange$={() => set({ ...picked, onlyPerson: !choice.onlyPerson })}
                        />
                        <span>
                          Only what I said
                          <span class="block text-xs text-[var(--text-muted)]">Leaves out the replies. Smaller, and memory then finds your questions and decisions but not the answers.</span>
                        </span>
                      </label>

                      {t.notes > 0 && (
                        <label class="flex items-start gap-2 text-sm text-[var(--text-primary)]">
                          <input
                            type="checkbox"
                            class="mt-1"
                            data-testid={`tool-import-memory-${tool}`}
                            checked={choice.memory}
                            onChange$={() => set({ ...picked, memory: !choice.memory })}
                          />
                          <span>
                            Project memory too
                            <span class="block text-xs text-[var(--text-muted)]">
                              {toolName(tool)} keeps {t.notes === 1 ? "1 note" : `${t.notes.toLocaleString("en-US")} notes`} about your projects. Each becomes an item in that project's memory here, for every AI that works in the project, and follows the note when it changes there.
                            </span>
                          </span>
                        </label>
                      )}

                      {t.folders.length > 0 && (
                        <div>
                          <p class="text-sm text-[var(--text-primary)]">Projects</p>
                          <ul class="mt-1 space-y-1">
                            {t.folders.map((f) => (
                              <li key={f.key}>
                                <label class="flex items-center gap-2 text-sm text-[var(--text-secondary)]" title={f.folder ?? undefined}>
                                  <input
                                    type="checkbox"
                                    data-testid={`tool-import-folder-${f.key}`}
                                    checked={f.on}
                                    onChange$={() => set({ ...picked, foldersOff: folderChange(choice.foldersOff, f.key, !f.on) })}
                                  />
                                  <span class="min-w-0 truncate">{f.name}</span>
                                  <span class="text-xs text-[var(--text-muted)]">{f.sessions === 1 ? "1 session" : `${f.sessions} sessions`}</span>
                                </label>
                              </li>
                            ))}
                          </ul>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
            {store.error && <p class="text-sm text-red-400" data-testid="tool-imports-error">{store.error}</p>}
          </div>

          <h2 class="mt-8 text-lg font-semibold text-[var(--text-primary)]">From a file or another tool</h2>
          <div class="mt-3">
            <ImportHistoryCard />
          </div>
        </div>
      </div>
    </div>
  );
});

export const head: DocumentHead = {
  title: "Imports - Your Own AI",
};
