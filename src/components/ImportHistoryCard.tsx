/**
 * "Bring your history" - import conversations exported from other AI apps
 * (ChatGPT, Claude, Perplexity) or coding assistants (Claude Code, Aider)
 * into an encrypted local archive.
 *
 * Stage 1: pick file/folder -> parse -> encrypted archive -> instant
 * summary. Memory reads an adopted archive like any other conversation.
 * Adoption writes an archive into a chosen AI's conversations. Coding
 * sources add a "What to bring" choice (user-only vs full) applied at
 * parse time.
 */
import { component$, useSignal, useVisibleTask$, $ } from "@builder.io/qwik";
import { Link } from "@builder.io/qwik-city";
import { LuDownload, LuTrash2, LuChevronDown } from "@qwikest/icons/lucide";
import LiquidMetalButton from "./LiquidMetalButton";
import { ThemedSelect } from "./ThemedSelect";

interface ImportSummary {
  archive_id: string;
  source: string;
  file_name: string;
  conversation_count: number;
  message_count: number;
  earliest_us: number | null;
  latest_us: number | null;
  imported_at_us: number;
  adopted_by: { ai_id: string; ai_name: string }[];
}

interface AiOption {
  id: string;
  name: string;
}

interface CodingDetect {
  found: boolean;
  path: string | null;
  project_count: number;
  session_count: number;
}

const SOURCE_NAMES: Record<string, string> = {
  chatgpt: "ChatGPT",
  claude: "Claude",
  perplexity: "Perplexity",
  "claude-code": "Claude Code",
  aider: "Aider",
  opencode: "OpenCode",
  codex: "Codex",
  cursor: "Cursor",
};

/** Coding tools the card offers. Tools with a detect command find their
 *  own session store; the rest need a folder pick. */
type CodingTool = "claude-code" | "opencode" | "codex" | "cursor" | "aider";
const CODING_TOOLS: CodingTool[] = [
  "claude-code",
  "opencode",
  "codex",
  "cursor",
  "aider",
];
const DETECT_COMMANDS: Partial<Record<CodingTool, string>> = {
  "claude-code": "import_detect_claude_code",
  opencode: "import_detect_opencode",
  codex: "import_detect_codex",
  cursor: "import_detect_cursor",
};

function sourceName(source: string): string {
  return SOURCE_NAMES[source] ?? source;
}

function yearOf(us: number | null): string | null {
  if (!us) return null;
  return new Date(us / 1000).getFullYear().toString();
}

function dateRange(s: ImportSummary): string {
  const from = yearOf(s.earliest_us);
  const to = yearOf(s.latest_us);
  if (!from) return "";
  return from === to ? from : `${from} - ${to}`;
}

export default component$(() => {
  const archives = useSignal<ImportSummary[]>([]);
  const busy = useSignal(false);
  const error = useSignal("");
  const justImported = useSignal<ImportSummary | null>(null);
  const aiOptions = useSignal<AiOption[]>([]);
  const adoptPick = useSignal<Record<string, string>>({});
  /** The AI an import goes to: asked before the file is picked, so reading
   *  and adding are one step (a field report, 2026-12-23: a read import
   *  looked finished and the second button was missed). */
  const targetAi = useSignal("");
  /** The last import that reached an AI: said where the card is, with the
   *  two places to see it. */
  const landed = useSignal<{ count: number; source: string; aiName: string } | null>(null);
  const adoptBusyId = useSignal<string | null>(null);
  const adoptProgress = useSignal<{ done: number; total: number } | null>(null);
  /** Which archive's AI dropdown is open (custom menu - a native <select>
   *  popup is GTK-themed on Linux/webkit and ignores our theme). */
  const adoptMenuOpenId = useSignal<string | null>(null);
  /** One primary CTA opens a source chooser: an AI chat app vs a coding
   *  assistant. The coding branch adds the "What to bring" choice -
   *  full conversations by default (tool traffic is left out either way,
   *  and memory finds answers and decisions in the replies). The choice
   *  applies at parse time: a user-only archive never stores assistant
   *  text at all. */
  const chooserOpen = useSignal(false);
  const codingOpen = useSignal(false);
  const bringMode = useSignal<"user_only" | "full">("full");
  /** Which coding assistant the user picked, and what auto-detection
   *  found for it. Claude Code (~/.claude/projects) and OpenCode
   *  (~/.local/share/opencode) have ONE standard home each, so we find
   *  them ourselves - nobody should have to unhide dotfolders in a
   *  picker dialog. */
  const codingTool = useSignal<CodingTool | null>(null);
  const detects = useSignal<Record<string, CodingDetect>>({});

  const refresh = $(async () => {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      archives.value = await invoke<ImportSummary[]>("import_archives_list");
    } catch {
      // Non-fatal: the card still offers the import button.
    }
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    refresh();
    // Active provisioned AIs for the adoption picker; default = last used.
    const { getLocalCustomAis } = await import("../utils/localAiStorage");
    const ais = await getLocalCustomAis();
    aiOptions.value = ais
      .filter((ai) => ai.status === "active" && ai.agentPubKey)
      .map((ai) => ({ id: ai.id, name: ai.name }));
    const lastAi = typeof localStorage !== "undefined" ? localStorage.getItem("lastAiId") : null;
    targetAi.value = (aiOptions.value.find((o) => o.id === lastAi) ?? aiOptions.value[0])?.id ?? "";
    const { listen } = await import("@tauri-apps/api/event");
    const unlisten = await listen<{
      archiveId: string;
      done: number;
      total: number;
    }>("import-adopt-progress", (e) => {
      adoptProgress.value = { done: e.payload.done, total: e.payload.total };
      // Re-attach: if this page was remounted mid-adoption, the events
      // are the only sign a backend loop is running - show it and keep
      // the buttons disabled.
      if (adoptBusyId.value === null) adoptBusyId.value = e.payload.archiveId;
    });
    const unlistenDone = await listen<{
      archiveId: string;
      aiId: string;
      written: number;
      aiName?: string;
    }>("import-adopt-done", async (e) => {
      const { clearPending } = await import("../utils/importAdoption");
      clearPending(e.payload.archiveId, e.payload.aiId);
      if (adoptBusyId.value === e.payload.archiveId) {
        adoptBusyId.value = null;
        adoptProgress.value = null;
      }
      await refresh();
      const done = archives.value.find((x) => x.archive_id === e.payload.archiveId);
      const aiName = e.payload.aiName || done?.adopted_by.find((x) => x.ai_id === e.payload.aiId)?.ai_name;
      if (done && aiName) {
        landed.value = { count: done.conversation_count, source: done.source, aiName };
        justImported.value = null;
      }
      import("../utils/importSummaries")
        .then((m) => m.summarizeAdoptedConversations(e.payload.aiId))
        .catch(() => {});
    });
    cleanup(() => {
      unlisten();
      unlistenDone();
    });
    // Re-attach to an adoption already running in the backend - events
    // alone can be minutes apart during a long conversation, so ask.
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const running = await invoke<
        { archive_id: string; ai_id: string; done: number; total: number }[]
      >("import_adopt_status");
      if (running.length > 0 && adoptBusyId.value === null) {
        adoptBusyId.value = running[0].archive_id;
        if (running[0].total > 0) {
          adoptProgress.value = {
            done: running[0].done,
            total: running[0].total,
          };
        }
      }
    } catch {
      // Older backend without the status command - events still cover it.
    }
    // Catch-up pass: any adopted archive whose summaries were interrupted
    // (or waiting on models) finishes here. Idempotent per conversation.
    const adoptedAiIds = new Set(
      archives.value.flatMap((a) => (a.adopted_by ?? []).map((x) => x.ai_id)),
    );
    if (adoptedAiIds.size > 0) {
      const { summarizeAdoptedConversations } = await import(
        "../utils/importSummaries"
      );
      for (const aiId of adoptedAiIds) {
        summarizeAdoptedConversations(aiId).catch(() => {});
      }
    }
  });

  const adopt = $(async (archiveId: string, toAi?: string) => {
    // Same resolution as the dropdown label: explicit pick, else last-used
    // AI, else the first AI that hasn't already adopted this archive.
    const adopted =
      archives.value.find((x) => x.archive_id === archiveId)?.adopted_by ?? [];
    const avail = aiOptions.value.filter(
      (o) => !adopted.some((x) => x.ai_id === o.id),
    );
    const lastAiId =
      typeof localStorage !== "undefined" ? localStorage.getItem("lastAiId") : null;
    // An import names its AI: that one or none (never another AI because
    // this one already has the archive).
    const ai = toAi
      ? avail.find((o) => o.id === toAi)
      : (avail.find((o) => o.id === adoptPick.value[archiveId]) ??
        avail.find((o) => o.id === lastAiId) ??
        avail[0]);
    if (!ai) return;
    error.value = "";
    landed.value = null;
    adoptBusyId.value = archiveId;
    adoptProgress.value = null;
    try {
      // Marker first: if the app dies mid-write, the next launch finds it
      // and finishes the job (backend dedup makes the re-run safe).
      const { markPending, clearPending } = await import(
        "../utils/importAdoption"
      );
      markPending({ archiveId, aiId: ai.id, aiName: ai.name });
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke<number>("import_archive_adopt", {
        archiveId,
        aiId: ai.id,
        aiName: ai.name,
      });
      clearPending(archiveId, ai.id);
      await refresh();
      // Give the adopting AI recall over its new history - background,
      // idempotent, quietly retried by the next card mount if models
      // aren't ready yet.
      import("../utils/importSummaries")
        .then((m) => m.summarizeAdoptedConversations(ai.id))
        .catch(() => {});
    } catch (e) {
      error.value = String(e);
      // The loop ended, so the crash marker no longer applies - EXCEPT
      // when the error says another run is still writing; that run's
      // completion (or crash) owns the marker.
      if (!String(e).includes("already being added")) {
        const { clearPending } = await import("../utils/importAdoption");
        clearPending(archiveId, ai.id);
      }
    } finally {
      adoptBusyId.value = null;
      adoptProgress.value = null;
    }
  });

  const runImport = $(
    async (
      path: string,
      mode: "user_only" | "full",
      sourceHint?: CodingTool,
    ) => {
    busy.value = true;
    landed.value = null;
    let summary: ImportSummary | null = null;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      summary = await invoke<ImportSummary>("import_conversations_scan", {
        path,
        mode: mode === "user_only" ? "user_only" : null,
        sourceHint: sourceHint ?? null,
      });
      justImported.value = summary;
      chooserOpen.value = false;
      codingOpen.value = false;
      await refresh();
      // Nothing goes through an import in bulk to guess what matters: its
      // conversations are read into the search index like any others, and
      // one is kept when it answers a question or Remember is pressed on it.
    } catch (e) {
      error.value = String(e);
    } finally {
      busy.value = false;
    }
    // Read: now into the AI that was chosen, in the same step. The same
    // file read again for an AI that has it already is said as it stands.
    const to = aiOptions.value.find((o) => o.id === targetAi.value);
    if (!summary || !to) return;
    if ((summary.adopted_by ?? []).some((x) => x.ai_id === to.id)) {
      landed.value = { count: summary.conversation_count, source: summary.source, aiName: to.name };
      justImported.value = null;
      return;
    }
    await adopt(summary.archive_id, to.id);
  });

  // Test aid: the UI tests import a file without the native picker.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    try {
      (window as any).__yoaiImport = (path: string) => runImport(path, "full");
    } catch { /* no window */ }
  });

  const pickAndImport = $(async () => {
    error.value = "";
    justImported.value = null;
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const selected = await open({
        multiple: false,
        filters: [{ name: "Chat export", extensions: ["zip", "json"] }],
      });
      if (!selected || Array.isArray(selected)) return;
      await runImport(selected, "full");
    } catch (e) {
      error.value = String(e);
    }
  });

  /** Pick a coding assistant: tools with a detect command find their own
   *  session stores; Aider needs the user's project folder (we find the
   *  hidden history file inside it ourselves). */
  const selectTool = $(async (tool: CodingTool) => {
    error.value = "";
    codingTool.value = codingTool.value === tool ? null : tool;
    const command = DETECT_COMMANDS[tool];
    if (codingTool.value === tool && command && !detects.value[tool]) {
      let result: CodingDetect;
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        result = await invoke<CodingDetect>(command);
      } catch {
        result = { found: false, path: null, project_count: 0, session_count: 0 };
      }
      detects.value = { ...detects.value, [tool]: result };
    }
  });

  /** One-click import of an auto-detected session store. */
  const importDetected = $(async (tool: CodingTool) => {
    const path = detects.value[tool]?.path;
    if (!path) return;
    error.value = "";
    justImported.value = null;
    await runImport(path, bringMode.value, tool);
  });

  /** Manual fallback: pick a folder yourself (a Claude Code project
   *  folder, another tool's data folder, or the repo you ran Aider in). */
  const pickCodingFolder = $(async (hint: CodingTool) => {
    error.value = "";
    justImported.value = null;
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const selected = await open({ multiple: false, directory: true });
      if (!selected || Array.isArray(selected)) return;
      await runImport(selected, bringMode.value, hint);
    } catch (e) {
      error.value = String(e);
    }
  });

  const remove = $(async (archiveId: string) => {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("import_archive_delete", { archiveId });
      if (justImported.value?.archive_id === archiveId) justImported.value = null;
      await refresh();
    } catch (e) {
      error.value = String(e);
    }
  });

  return (
    <div class="generic-container mt-6 rounded-2xl p-6">
      <div class="mb-2 flex items-center gap-2">
        <LuDownload class="h-5 w-5 text-[var(--text-secondary)]" />
        <h3 class="font-semibold text-base text-[var(--text-primary)]">
          Import your history
        </h3>
      </div>
      <p class="mb-4 text-sm text-[var(--text-secondary)]">
        Bring your conversations with you - from AI chat apps like ChatGPT,
        Claude, and Perplexity, or from coding assistants like Claude Code,
        OpenCode, Codex, Cursor, and Aider. Your history becomes an encrypted
        archive on this machine. Nothing is uploaded anywhere.
      </p>
      <LiquidMetalButton
        onClick$={() => {
          chooserOpen.value = !chooserOpen.value;
          if (!chooserOpen.value) {
            codingOpen.value = false;
            codingTool.value = null;
          }
        }}
        disabled={busy.value}
        class="px-4 py-2 text-sm"
      >
        {busy.value ? "Reading your history…" : "Import your history"}
      </LiquidMetalButton>

      {chooserOpen.value && (
        <div class="mt-3">
          {aiOptions.value.length > 1 && (
            <div class="mb-3" data-testid="import-target">
              <p class="mb-1 text-xs font-medium text-[var(--text-primary)]">
                Which AI should have them?
              </p>
              <ThemedSelect
                id="import-target-ai"
                class="w-64 max-w-full"
                value={targetAi.value}
                placeholder="Pick an AI"
                options={aiOptions.value.map((o) => ({ value: o.id, label: o.name }))}
                onChange$={(value) => (targetAi.value = value)}
              />
            </div>
          )}
          {aiOptions.value.length === 1 && (
            <p class="mb-3 text-xs text-[var(--text-secondary)]" data-testid="import-target">
              They go into {aiOptions.value[0].name}{"'"}s conversations.
            </p>
          )}
          <p class="mb-2 text-xs font-medium text-[var(--text-primary)]">
            Where is your history coming from?
          </p>
          <div class="flex flex-col gap-2 sm:flex-row">
            <button
              onClick$={pickAndImport}
              disabled={busy.value}
              class="flex-1 rounded-xl border border-[var(--border-subtle)] p-3 text-left transition-colors hover:border-[var(--bg-button-primary)] disabled:opacity-60"
            >
              <span class="block text-sm font-medium text-[var(--text-primary)]">
                An AI chat app
              </span>
              <span class="mt-1 block text-xs text-[var(--text-secondary)]">
                ChatGPT, Claude, or Perplexity - pick the export file they
                give you.
              </span>
            </button>
            <button
              onClick$={() => (codingOpen.value = !codingOpen.value)}
              disabled={busy.value}
              class={`flex-1 rounded-xl border p-3 text-left transition-colors hover:border-[var(--bg-button-primary)] disabled:opacity-60 ${
                codingOpen.value
                  ? "border-[var(--bg-button-primary)]"
                  : "border-[var(--border-subtle)]"
              }`}
            >
              <span class="block text-sm font-medium text-[var(--text-primary)]">
                A coding assistant
              </span>
              <span class="mt-1 block text-xs text-[var(--text-secondary)]">
                Claude Code, OpenCode, Codex, Cursor, or Aider sessions
                already on this machine.
              </span>
            </button>
          </div>
        </div>
      )}

      {chooserOpen.value && codingOpen.value && (
        <div class="mt-3 rounded-lg border border-[var(--border-subtle)] p-3">
          <p class="mb-2 text-xs font-medium text-[var(--text-primary)]">
            Which coding assistant?
          </p>
          <div class="flex flex-wrap items-center gap-2">
            {CODING_TOOLS.map((tool) => (
              <LiquidMetalButton
                key={tool}
                variant="secondary"
                onClick$={() => selectTool(tool)}
                disabled={busy.value}
                class={`px-3 py-1.5 text-xs ${
                  codingTool.value === tool ? "btn-amber-accent" : ""
                }`}
              >
                {SOURCE_NAMES[tool]}
              </LiquidMetalButton>
            ))}
          </div>

          {codingTool.value && (
          <>
          <p class="mb-2 mt-4 text-xs font-medium text-[var(--text-primary)]">
            What to bring
          </p>
          <div class="space-y-1.5">
            <label class="flex cursor-pointer items-start gap-2 text-xs text-[var(--text-secondary)]">
              <input
                type="radio"
                name="bring-mode"
                checked={bringMode.value === "full"}
                onChange$={() => (bringMode.value = "full")}
                class="mt-0.5 accent-[var(--bg-button-primary)]"
              />
              <span>
                <span class="font-medium text-[var(--text-primary)]">
                  Full conversations
                </span>{" "}
                - your messages and the assistant's replies. The usual pick:
                memory then finds the answers and decisions too.
              </span>
            </label>
            <label class="flex cursor-pointer items-start gap-2 text-xs text-[var(--text-secondary)]">
              <input
                type="radio"
                name="bring-mode"
                checked={bringMode.value === "user_only"}
                onChange$={() => (bringMode.value = "user_only")}
                class="mt-0.5 accent-[var(--bg-button-primary)]"
              />
              <span>
                <span class="font-medium text-[var(--text-primary)]">
                  Just what you said
                </span>{" "}
                - only your own messages. Smaller, without the replies.
              </span>
            </label>
          </div>
          <p class="mt-2 text-xs text-[var(--text-muted)]">
            Commands, file contents, and other tool output are never imported
            with either choice.
          </p>

          {codingTool.value !== null &&
            codingTool.value in DETECT_COMMANDS &&
            (() => {
              const tool = codingTool.value as CodingTool;
              const d = detects.value[tool];
              const name = SOURCE_NAMES[tool];
              return (
                <div class="mt-4">
                  {!d ? (
                    <p class="text-xs text-[var(--text-secondary)]">
                      Looking for your {name} sessions…
                    </p>
                  ) : d.found ? (
                    <>
                      <p class="text-xs text-[var(--text-secondary)]">
                        Found your {name} sessions:{" "}
                        <span class="font-medium text-[var(--text-primary)]">
                          {d.session_count > 0
                            ? `${d.session_count} session${
                                d.session_count === 1 ? "" : "s"
                              }`
                            : "sessions"}
                          {d.project_count > 0
                            ? ` across ${d.project_count} project${
                                d.project_count === 1 ? "" : "s"
                              }`
                            : ""}
                        </span>
                        .
                      </p>
                      <div class="mt-2 flex flex-wrap items-center gap-2">
                        <LiquidMetalButton
                          variant="secondary"
                          onClick$={() => pickCodingFolder(tool)}
                          disabled={busy.value}
                          class="px-3 py-1.5 text-xs"
                        >
                          Choose a different folder
                        </LiquidMetalButton>
                        <LiquidMetalButton
                          onClick$={() => importDetected(tool)}
                          disabled={busy.value}
                          class="px-3 py-1.5 text-xs"
                        >
                          {busy.value ? "Reading sessions…" : "Import them"}
                        </LiquidMetalButton>
                      </div>
                    </>
                  ) : (
                    <>
                      <p class="text-xs text-[var(--text-secondary)]">
                        {name}'s usual data folder wasn't found on this
                        machine. If your sessions live somewhere else, point
                        us at that folder.
                      </p>
                      <div class="mt-2">
                        <LiquidMetalButton
                          variant="secondary"
                          onClick$={() => pickCodingFolder(tool)}
                          disabled={busy.value}
                          class="px-3 py-1.5 text-xs"
                        >
                          {busy.value ? "Reading sessions…" : "Choose folder"}
                        </LiquidMetalButton>
                      </div>
                    </>
                  )}
                </div>
              );
            })()}

          {codingTool.value === "aider" && (
            <div class="mt-4">
              <p class="text-xs text-[var(--text-secondary)]">
                Pick the project folder you used Aider in - its chat history
                is found inside automatically.
              </p>
              <div class="mt-2">
                <LiquidMetalButton
                  variant="secondary"
                  onClick$={() => pickCodingFolder("aider")}
                  disabled={busy.value}
                  class="px-3 py-1.5 text-xs"
                >
                  {busy.value ? "Reading history…" : "Choose project folder"}
                </LiquidMetalButton>
              </div>
            </div>
          )}
          </>
          )}
        </div>
      )}

      {justImported.value && (
        <p class="mt-3 text-sm text-emerald-500" data-testid="import-read">
          Read {justImported.value.conversation_count} conversations (
          {justImported.value.message_count} messages) from{" "}
          {sourceName(justImported.value.source)}
          {dateRange(justImported.value) ? `, ${dateRange(justImported.value)}` : ""}.
          {/* Reading a file puts nothing in an AI: say what is left to do
              (a field report, 2026-12-23: "Imported N conversations" read
              as done, and the import was looked for on the Map). */}
          {adoptBusyId.value !== justImported.value.archive_id && !(archives.value.find((x) => x.archive_id === justImported.value!.archive_id)?.adopted_by ?? []).length && (
            <span class="text-[var(--text-primary)]" data-testid="import-read-next"> They are not in an AI yet: choose one below and add them.</span>
          )}
        </p>
      )}
      {landed.value && (
        <p class="mt-3 text-sm text-[var(--text-primary)]" data-testid="import-landed">
          <span class="text-emerald-500">
            {landed.value.count.toLocaleString("en-US")} conversation{landed.value.count === 1 ? "" : "s"} from{" "}
            {sourceName(landed.value.source)} {landed.value.count === 1 ? "is" : "are"} now in {landed.value.aiName}.
          </span>{" "}
          <Link href="/conversations/" class="text-[var(--text-link)] hover:underline" data-testid="import-see-conversations">
            See them in Conversations
          </Link>
          {" · "}
          <Link href="/your-memory/" class="text-[var(--text-link)] hover:underline" data-testid="import-see-map">
            See them on the Memory map
          </Link>
        </p>
      )}
      {error.value && <p class="mt-3 text-sm text-red-400">{error.value}</p>}

      {archives.value.length > 0 && (
        <div class="mt-4 space-y-2">
          {archives.value.map((a) => (
            <div
              key={a.archive_id}
              class="group rounded-lg border border-[var(--border-subtle)] px-3 py-2 text-sm"
            >
              <div class="flex items-center justify-between">
                <span class="text-[var(--text-secondary)]">
                  <span class="font-semibold text-[var(--text-primary)]">
                    {sourceName(a.source)}
                  </span>{" "}
                  · {a.conversation_count} conversations
                  {dateRange(a) ? ` · ${dateRange(a)}` : ""}
                </span>
                <div class="opacity-0 transition-opacity group-hover:opacity-100">
                  <LiquidMetalButton
                    variant="danger"
                    onClick$={() => remove(a.archive_id)}
                    title="Delete this imported archive"
                    class="p-1"
                  >
                    <LuTrash2 class="h-4 w-4" />
                  </LiquidMetalButton>
                </div>
              </div>

              {(a.adopted_by ?? []).length > 0 ? (
                <p class="mt-1 text-xs text-[var(--text-muted)]">
                  In {a.adopted_by.map((x) => x.ai_name).join(", ")}
                  {"'"}s conversations.
                </p>
              ) : (
                adoptBusyId.value !== a.archive_id && (
                  <p class="mt-1 text-xs text-[var(--text-secondary)]" data-testid="import-not-in-ai">
                    Not in an AI yet.
                  </p>
                )
              )}

              {adoptBusyId.value === a.archive_id ? (
                <p class="mt-2 text-xs text-[var(--text-secondary)]">
                  Adding to conversations
                  {adoptProgress.value
                    ? `: ${adoptProgress.value.done} of ${adoptProgress.value.total}`
                    : "…"}
                  {" "}- original dates preserved.
                </p>
              ) : (
                aiOptions.value.length > 0 && (
                  <div class="mt-2 flex flex-wrap items-center gap-2">
                    {/* Custom dropdown - a native <select> popup is
                        GTK-themed on Linux/webkit and ignores our theme. */}
                    <div class="relative">
                      <button
                        type="button"
                        onClick$={() =>
                          (adoptMenuOpenId.value =
                            adoptMenuOpenId.value === a.archive_id
                              ? null
                              : a.archive_id)
                        }
                        class="flex items-center justify-between gap-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-main)] px-2.5 py-1 text-xs text-[var(--text-primary)] focus:outline-none focus:border-[var(--bg-button-primary)]"
                      >
                        <span>
                          {(() => {
                            const avail = aiOptions.value.filter(
                              (o) =>
                                !(a.adopted_by ?? []).some((x) => x.ai_id === o.id),
                            );
                            const lastAiId =
                              typeof localStorage !== "undefined"
                                ? localStorage.getItem("lastAiId")
                                : null;
                            const picked =
                              avail.find((o) => o.id === adoptPick.value[a.archive_id]) ??
                              avail.find((o) => o.id === lastAiId) ??
                              avail[0];
                            return picked?.name ?? "No AI available";
                          })()}
                        </span>
                        <LuChevronDown class="h-3.5 w-3.5 flex-shrink-0 text-[var(--text-muted)]" />
                      </button>
                      {adoptMenuOpenId.value === a.archive_id && (
                        <>
                          <div
                            class="fixed inset-0 z-40"
                            onClick$={() => (adoptMenuOpenId.value = null)}
                          />
                          <div class="absolute left-0 top-full z-50 mt-1 max-h-60 w-full min-w-[150px] overflow-auto rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-dropdown)] py-1 shadow-xl">
                            {aiOptions.value
                              .filter(
                                (o) =>
                                  !(a.adopted_by ?? []).some((x) => x.ai_id === o.id),
                              )
                              .map((o) => (
                                <button
                                  key={o.id}
                                  type="button"
                                  onClick$={() => {
                                    adoptPick.value = {
                                      ...adoptPick.value,
                                      [a.archive_id]: o.id,
                                    };
                                    adoptMenuOpenId.value = null;
                                  }}
                                  class={`block w-full px-3 py-1.5 text-left text-xs transition-colors hover:bg-[var(--bg-card)] ${
                                    o.id === adoptPick.value[a.archive_id]
                                      ? "font-medium text-[var(--text-primary)]"
                                      : "text-[var(--text-secondary)]"
                                  }`}
                                >
                                  {o.name}
                                </button>
                              ))}
                          </div>
                        </>
                      )}
                    </div>
                    <LiquidMetalButton
                      variant="secondary"
                      onClick$={() => adopt(a.archive_id)}
                      disabled={adoptBusyId.value !== null}
                      class="px-2.5 py-1 text-xs"
                    >
                      {(a.adopted_by ?? []).length > 0
                        ? "Add to another AI's conversations"
                        : "Add to this AI's conversations"}
                    </LiquidMetalButton>
                  </div>
                )
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
});
