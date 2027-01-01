/**
 * The record of one conversation: every message as it was saved, signed,
 * and where each reply came from. The conversation is named by the page
 * that led here (the drawer, the Conversations page, the Map, a reply's
 * source); every conversation is listed on the Conversations page.
 */

import { ConversationUse } from "../../components/memory/ConversationUse";
import {
  component$,
  useSignal,
  useComputed$,
  useVisibleTask$,
  $,
  type Signal,
} from "@builder.io/qwik";
import { useNavigate, type DocumentHead } from "@builder.io/qwik-city";
import { BackButton } from "../../components/BackButton";
import { backTarget } from "../../utils/backStack";
import { LuMessageSquare, LuInfo, LuDownload, LuPencil, LuShieldCheck, LuUser, LuTrash2, LuCheckCircle } from "@qwikest/icons/lucide";
import LiquidMetalButton from "../../components/LiquidMetalButton";
import ConfirmModal from "../../components/ConfirmModal";
import AppHeader from "../../components/AppHeader";
import { useHeaderWorkspace } from "../../hooks/useHeaderWorkspace";
import { useAiData } from "../../contexts/AiDataContext";
import {
  getConversations,
  getTranscript,
} from "../../utils/holochainTranscripts";
import {
  sanitizeTitle,
  setConversationTitleOverride,
  getConversationTitleOverride,
} from "../../utils/conversationResume";
import type {
  HolochainConversation,
  HolochainTranscriptEntry,
} from "../../types";
import { renderMarkdown } from "../../utils/renderMarkdown";
import { exportConversation, describeSignError, type ExportOptions } from "../../utils/exportConversation";
import { ExportConversationModal } from "../../components/ExportConversationModal";
import { RememberEntryButton } from "../../components/RememberEntryButton";
import { Callout } from "../../components/Callout";
import { emptyMayBeWarmup, noteRecordsSeen, WARMUP_POLL_MS } from "../../utils/recordsWarmup";
import { copiesDeleted, copiesGoingToo } from "../../utils/projectCopy";

/**
 * Header subtitle in its own component so the signal reads get a clean
 * reactive scope — reading these directly in the page header left the text
 * node frozen at first render (showed "0" / "Loading…" forever) while the
 * content area updated normally.
 */
const MemorySubtitle = component$<{
  loading: Signal<boolean>;
  warming: Signal<boolean>;
  aiName: Signal<string>;
}>(({ loading, warming, aiName }) => {
  return (
    <p class="text-sm text-[var(--text-secondary)] flex items-center gap-1.5">
      <LuShieldCheck class="w-3.5 h-3.5 text-emerald-400 flex-shrink-0" />
      {loading.value
        ? "Loading…"
        : warming.value
          ? "Your records are warming up…"
          : `A tamper-proof conversation${aiName.value ? ` with ${aiName.value}` : ""}`}
    </p>
  );
});

export default component$(() => {
  const nav = useNavigate();
  const headerWs = useHeaderWorkspace();
  const aiData = useAiData();

  const aiId = useSignal("");
  const agentKey = useSignal("");
  const conversations = useSignal<HolochainConversation[]>([]);
  // "Warming": the records layer answered EMPTY inside the launch grace
  // window - not believable as zero yet (see utils/recordsWarmup). Shown
  // as its own state, never as "0" or "No memories yet".
  const warming = useSignal(false);
  const loading = useSignal(true);
  /** The conversation this page is the record of. */
  const wanted = useSignal("");
  /** The list has been asked for and has answered. */
  const listed = useSignal(false);
  const expandedHash = useSignal<string | null>(null);
  const transcriptEntries = useSignal<HolochainTranscriptEntry[]>([]);
  // Rename (client-side override until the zome gains a rename fn).
  const renamingHash = useSignal<string | null>(null);
  const renameDraft = useSignal("");
  // Bumped after a rename so the title expressions re-read the override.
  const titleBump = useSignal(0);
  const transcriptLoading = useSignal(false);
  const transcriptError = useSignal(false);

  // AI name and thumbnail — updated when aiData loads
  const aiName = useSignal("");
  const thumbUrl = useSignal<string | null>(null);

  // Read AI id and agent key from sessionStorage (query params are stripped in static builds)
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    aiId.value = sessionStorage.getItem("memory-ai-id") || "";
    agentKey.value = sessionStorage.getItem("memory-agent-key") || "";
    aiName.value = aiId.value;
    // Named by the page that led here; kept, so coming back (from
    // continuing it in the chat, say) shows the same conversation.
    try {
      wanted.value = sessionStorage.getItem("record-conversation") || sessionStorage.getItem("record-shown") || "";
      sessionStorage.removeItem("record-conversation");
      if (wanted.value) sessionStorage.setItem("record-shown", wanted.value);
    } catch {
      /* nothing was asked for */
    }
    if (!wanted.value) void nav("/conversations/");
  }, { strategy: 'document-ready' });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const id = track(() => aiId.value);
    const ais = track(() => aiData.userDefinedAis);
    const templates = track(() => aiData.archetypeTemplates);
    const thumbs = track(() => aiData.thumbnailObjectUrls);

    if (!id) return;

    const userAi = (ais || []).find((a: any) => a.id === id);
    if (userAi) {
      aiName.value = userAi.name;
      // If the user clicked Memory before provisioning finished,
      // sessionStorage holds an empty agent key ("agentPubKey || ''").
      // Resolve it from context once provisioning lands so the page
      // doesn't wait forever.
      if (!agentKey.value && (userAi as any).agentPubKey) {
        agentKey.value = (userAi as any).agentPubKey;
        sessionStorage.setItem("memory-agent-key", agentKey.value);
      }
    } else {
      const template = (templates || []).find((a: any) => a.id === id);
      aiName.value = template?.name || id;
    }
    thumbUrl.value = thumbs?.[id] || null;
  }, { strategy: 'document-ready' });

  // Load conversations — waits for agent key and AiDataContext
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const key = track(() => agentKey.value);
    const isReady = track(() => aiData.isInitialized);
    if (!isReady) return;
    if (!key) {
      // Context is initialized but no agent key could be resolved (AI
      // never provisioned) — show the empty state rather than spinning
      // forever. If the key resolves later, track() re-runs this task.
      loading.value = false;
      return;
    }

    loading.value = true;
    warming.value = false;
    // Cached-first: the last-known-good list shows instantly while the
    // live read below refreshes it (a big AI's live read can be slow).
    const { getConversationsCached } = await import(
      "../../utils/holochainTranscripts"
    );
    const cached = await getConversationsCached(key);
    if (cached.length > 0) {
      conversations.value = cached;
      loading.value = false;
    }
    // Retry a few times in case conductor is still starting - and keep
    // polling through the warmup window when the read SUCCEEDS but empty
    // (the cell is up before its records are; an early empty is "not
    // yet", not "none").
    for (let attempt = 0; ; attempt++) {
      try {
        // With a cached list on screen, a live read is only worth its
        // cost when the cache has aged: it is write-through for every
        // record, continue and delete the app makes.
        const result = await getConversations(key, cached.length > 0 ? 600 : undefined, "memory page");
        if (result.length > 0) noteRecordsSeen();
        // A live result never blanks a shown cached list - an AI whose
        // live read failed keeps its last-known-good rows.
        if (result.length > 0 || conversations.value.length === 0) {
          conversations.value = result;
        }
        loading.value = false;
        listed.value = true;
        if (result.length === 0 && emptyMayBeWarmup()) {
          warming.value = true;
          await new Promise((r) => setTimeout(r, WARMUP_POLL_MS));
          continue;
        }
        warming.value = false;
        return;
      } catch (e) {
        if (attempt < 4) {
          await new Promise((r) => setTimeout(r, 2000));
        } else {
          console.warn("[Memory] Failed to load conversations after retries:", e);
          loading.value = false;
          warming.value = false;
          return;
        }
      }
    }
  }, { strategy: 'document-ready' });

  const loadTranscript = $(async (hash: string, convAgentKey?: string) => {
    transcriptLoading.value = true;
    transcriptError.value = false;
    try {
      // Route the read to the agent generation that holds this
      // conversation (older conversations live on earlier agents).
      // Bound the wait — a busy/stuck conductor can otherwise leave the
      // zome read pending forever (infinite spinner).
      const entries = await Promise.race([
        getTranscript(convAgentKey || agentKey.value, hash),
        new Promise<never>((_, reject) =>
          setTimeout(() => reject(new Error("transcript read timed out")), 25000),
        ),
      ]);
      transcriptEntries.value = entries;
    } catch (e) {
      console.warn("[Memory] Failed to load transcript:", e);
      transcriptEntries.value = [];
      transcriptError.value = true;
    } finally {
      transcriptLoading.value = false;
    }
  });

  // The conversation is opened once the list is in.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const list = track(() => conversations.value);
    const hash = track(() => wanted.value);
    const conv = list.find((c) => c.hash === hash);
    if (!hash || !conv || expandedHash.value === hash) return;
    expandedHash.value = hash;
    // A message of it may be asked for too: the record opens at that message.
    const seq = sessionStorage.getItem("record-seq");
    sessionStorage.removeItem("record-seq");
    void loadTranscript(hash, conv.agent_key).then(() =>
      setTimeout(() => {
        const row = document.querySelector(`[data-record-conversation="${hash}"]`);
        const at = seq ? row?.querySelector(`[data-record-seq="${seq}"]`) : null;
        if (at) {
          at.scrollIntoView({ block: "center" });
          at.setAttribute("data-asked-for", "1");
          (at as HTMLElement).style.outline = "2px solid var(--bg-button-primary)";
          (at as HTMLElement).style.outlineOffset = "6px";
        }
      }, 300),
    );
  });

  const formatDate = (timestamp: number) => {
    // Holochain timestamps are in microseconds
    const ms = timestamp > 1e15 ? timestamp / 1000 : timestamp;
    return new Date(ms).toLocaleString();
  };

  const shortHash = (h: string) =>
    h && h.length > 16 ? `${h.slice(0, 8)}…${h.slice(-6)}` : h;

  // Brief inline status for exports (saved path / errors).
  const exportStatus = useSignal<string | null>(null);
  // The file an export wrote, for "Show in folder"; null while it runs or
  // when it failed.
  const exportSavedPath = useSignal<string | null>(null);
  // Export-options modal: which conversation, and whether it's open.
  const exportModalConv = useSignal<HolochainConversation | null>(null);
  const deleteModalConv = useSignal<HolochainConversation | null>(null);
  /** How many memory items were made from the conversation about to be deleted. */
  const deleteModalItems = useSignal(0);
  /** Files changed in a copy of a project that go with it. */
  const deleteModalCopies = useSignal("");
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const conv = track(() => deleteModalConv.value);
    deleteModalItems.value = 0;
    deleteModalCopies.value = "";
    if (!conv) return;
    const { invoke } = await import("@tauri-apps/api/core");
    void copiesGoingToo([conv.hash]).then((line) => (deleteModalCopies.value = line));
    deleteModalItems.value = await invoke<number>("memory_delete_preview", { startedAt: conv.started_at }).catch(() => 0);
  });
  const deletingConv = useSignal(false);
  // A failed delete says so where the row was - never a silent no-op.
  const deleteError = useSignal<string | null>(null);
  /** The one conversation shown. */
  const shown = useComputed$(() => conversations.value.filter((c) => c.hash === wanted.value));

  const handleExport = $(async (conv: HolochainConversation, opts: ExportOptions, sign: boolean) => {
    exportSavedPath.value = null;
    exportStatus.value = sign
      ? "Signing in your Flowsta Vault - approve the request there…"
      : "Exporting conversation…";
    try {
      const entries =
        expandedHash.value === conv.hash && transcriptEntries.value.length
          ? transcriptEntries.value
          : await getTranscript(conv.agent_key || agentKey.value, conv.hash);
      const res = await exportConversation(conv, entries, aiName.value, opts, sign);
      if (res.signed) {
        exportStatus.value = `Saved to ${res.path} - signed and published to Sign It. Anyone can verify this exact file at flowsta.com/sign-it.`;
      } else if (res.signError) {
        exportStatus.value = `Saved to ${res.path} (unsigned) - signing failed: ${describeSignError(res.signError)}`;
      } else {
        exportStatus.value = `Saved to ${res.path}`;
      }
      exportSavedPath.value = res.path;
      // Seen wherever the page was scrolled to (a field report,
      // 2026-12-23: the line at the top went unnoticed).
      requestAnimationFrame(() => document.querySelector('[data-testid="export-status"]')?.scrollIntoView({ behavior: "smooth", block: "nearest" }));
    } catch (e) {
      exportStatus.value = `Export failed: ${e}`;
    }
  });

  return (
    <div class="flex flex-col h-screen bg-[var(--bg-main)]">
      <AppHeader
        currentModel={null}
        handleNewQuestion$={$(() => nav("/chat/"))}
        handleModelsClick$={$(() => nav("/setup/"))}
        folderPath={headerWs.folderPath.value}
        folderStatus={headerWs.folderStatus.value}
        onCloseFolder$={headerWs.closeFolder$}
        buildInstalled={headerWs.buildInstalled.value}
        recentFolders={headerWs.recentFolders.value}
        onOpenFolder$={headerWs.openFolder$}
        onBrowseFolder$={headerWs.browseFolder$}
        onOpenConversations$={headerWs.openConversations$}
      />

      <div class="flex-1 overflow-y-auto">
        <div class="max-w-5xl mx-auto px-5 py-8">
          {/* Header */}
          <div class="flex items-center gap-3 mb-6">
            <BackButton />

            {thumbUrl.value && thumbUrl.value !== "error" ? (
              <img
                src={thumbUrl.value}
                alt={aiName.value}
                class="w-11 h-11 rounded-full object-cover ring-1 ring-[var(--border-subtle)]"
                width={44}
                height={44}
              />
            ) : (
              <div class="w-11 h-11 rounded-full bg-gradient-to-br from-purple-500 to-indigo-600 flex items-center justify-center text-white font-bold text-lg">
                {aiName.value.charAt(0).toUpperCase()}
              </div>
            )}

            <div class="min-w-0 flex-1">
              <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela leading-tight">
                The record
              </h2>
              <MemorySubtitle loading={loading} warming={warming} aiName={aiName} />
            </div>
            <button
              type="button"
              data-testid="record-all-conversations"
              onClick$={() => nav("/conversations/")}
              class="flex-shrink-0 text-sm text-[var(--text-link)] hover:underline bg-transparent border-none cursor-pointer"
            >
              All conversations
            </button>

          </div>


          {/* Export status */}
          {exportStatus.value && (
            <div
              data-testid="export-status"
              data-saved={exportSavedPath.value ? "yes" : "no"}
              class={`mb-5 flex items-center justify-between gap-3 p-3 rounded-lg bg-[var(--bg-card)] border text-sm ${
                exportSavedPath.value
                  ? "border-emerald-500/50 text-[var(--text-primary)]"
                  : "border-[var(--border-subtle)] text-[var(--text-secondary)]"
              }`}
            >
              {exportSavedPath.value && <LuCheckCircle class="w-5 h-5 flex-shrink-0 text-emerald-500 dark:text-emerald-400" />}
              <span class="min-w-0 flex-1 break-all">{exportStatus.value}</span>
              {exportSavedPath.value && (
                <LiquidMetalButton
                  variant="secondary"
                  class="flex-shrink-0 px-3 py-1 text-xs"
                  testId="export-show-in-folder"
                  onClick$={async () => {
                    const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
                    await revealItemInDir(exportSavedPath.value!).catch((e) => console.warn("could not show the export in its folder:", e));
                  }}
                >
                  Show in folder
                </LiquidMetalButton>
              )}
              <button
                aria-label="Close"
                class="flex-shrink-0 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                onClick$={() => {
                  exportStatus.value = null;
                  exportSavedPath.value = null;
                }}
              >
                ✕
              </button>
            </div>
          )}

          {deleteError.value && (
            <div class="mb-5 flex items-start justify-between gap-3 p-3 rounded-lg bg-red-500/10 border border-red-500/25 text-xs text-[var(--text-secondary)]">
              <span>{deleteError.value}</span>
              <button
                class="flex-shrink-0 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                onClick$={() => (deleteError.value = null)}
              >
                ✕
              </button>
            </div>
          )}

          {(
            <Callout intent="info" title="The signed record" id="memory-tip-transcripts" class="mb-4">
              Every message of {aiName.value || "this AI"}'s conversations was signed as it was saved, so the
              record cannot be quietly changed or faked later. Open a reply to see where it came from: the
              model that made it and what it was given. It stays private and encrypted on your device.
            </Callout>
          )}


          {(loading.value ? (
            <div class="text-center py-16">
              <div class="inline-block w-8 h-8 border-4 border-[var(--border-subtle)] border-t-[var(--bg-button-primary)] rounded-full animate-spin"></div>
              <p class="mt-4 text-[var(--text-secondary)]">Loading the record...</p>
            </div>
          ) : warming.value && conversations.value.length === 0 ? (
            <div class="text-center py-16">
              <div class="inline-block w-8 h-8 border-4 border-[var(--border-subtle)] border-t-[var(--bg-button-primary)] rounded-full animate-spin"></div>
              <p class="mt-4 text-[var(--text-primary)]">Your records are warming up</p>
              <p class="mt-1 text-sm text-[var(--text-secondary)]">
                Just after launch, your conversations take a moment to be
                ready.
              </p>
            </div>
          ) : shown.value.length === 0 ? (
            <div class="text-center py-16 rounded-2xl border border-dashed border-[var(--border-subtle)]" data-testid="record-gone">
              <LuMessageSquare class="w-12 h-12 mx-auto mb-3 text-[var(--text-muted)]" />
              <p class="text-lg text-[var(--text-primary)]">{listed.value ? "This conversation is not in your records" : "Looking for this conversation..."}</p>
              {listed.value && (
                <p class="text-sm mt-1 text-[var(--text-secondary)]">It may have been deleted. Every conversation you have is under All conversations.</p>
              )}
            </div>
          ) : (
            <div class="space-y-3">
              {shown.value.map((conv) => (
                <div
                  key={conv.hash}
                  data-testid="record-conversation"
                  data-record-conversation={conv.hash}
                  data-open={expandedHash.value === conv.hash ? "1" : "0"}
                  class="rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-card)] overflow-hidden"
                >
                  {/* Conversation header */}
                  <div class="flex items-center gap-1 pr-2">
                    <div class="flex-1 flex items-center gap-3 min-w-0 p-4 text-left">
                      <div class="w-9 h-9 flex-shrink-0 rounded-lg bg-[var(--bg-main)] flex items-center justify-center">
                        <LuMessageSquare class="w-[18px] h-[18px] text-[var(--bg-button-primary)]" />
                      </div>
                      <div class="min-w-0">
                        <div class="font-medium text-[var(--text-primary)] truncate">
                          {renamingHash.value === conv.hash ? (
                            <input
                              type="text"
                              value={renameDraft.value}
                              autoFocus
                              onClick$={(e) => e.stopPropagation()}
                              onInput$={(_, el) => (renameDraft.value = el.value)}
                              onKeyDown$={(e) => {
                                if (e.key === "Enter" || e.key === "Escape") {
                                  if (e.key === "Enter" && renameDraft.value.trim()) {
                                    setConversationTitleOverride(conv.hash, renameDraft.value.trim());
                                    titleBump.value++;
                                  }
                                  renamingHash.value = null;
                                }
                              }}
                              onBlur$={() => {
                                if (renameDraft.value.trim()) {
                                  setConversationTitleOverride(conv.hash, renameDraft.value.trim());
                                  titleBump.value++;
                                }
                                renamingHash.value = null;
                              }}
                              class="w-full bg-[var(--bg-input)] border border-[var(--border-input)] rounded-lg px-2 py-1 text-sm"
                            />
                          ) : (
                            <>
                              {titleBump.value >= 0
                                ? getConversationTitleOverride(conv.hash) ??
                                  sanitizeTitle(conv.title)
                                : ""}
                            </>
                          )}
                        </div>
                        <div class="mt-0.5 flex items-center gap-2 flex-wrap text-[11px] text-[var(--text-muted)]">
                          <span>{formatDate(conv.started_at)}</span>
                          <span class="px-1.5 py-0.5 rounded bg-[var(--bg-main)] text-[var(--text-secondary)] font-mono">{conv.model_used}</span>
                          {conv.source && (
                            <span
                              title={
                                conv.source.startsWith("import:")
                                  ? `Imported from your ${conv.source.slice(7)} export`
                                  : `Via an external app: ${conv.source}`
                              }
                              class="px-1.5 py-0.5 rounded bg-[var(--text-link)]/15 text-[var(--text-link)] font-semibold tracking-wide"
                            >
                              {conv.source.startsWith("import:") ? "Imported" : "API"}
                            </span>
                          )}
                        </div>
                      </div>
                    </div>
                    <button
                      onClick$={() => {
                        renameDraft.value =
                          getConversationTitleOverride(conv.hash) ??
                          sanitizeTitle(conv.title);
                        renamingHash.value = conv.hash;
                      }}
                      title="Rename this conversation"
                      class="flex-shrink-0 p-2 rounded-lg text-[var(--text-muted)] hover:bg-[var(--bg-main)] hover:text-[var(--text-primary)] transition-colors"
                    >
                      <LuPencil class="w-4 h-4" />
                    </button>
                    <button
                      onClick$={() => (exportModalConv.value = conv)}
                      title="Export this conversation as a shareable receipt (Markdown, with grounded sources)"
                      class="flex-shrink-0 p-2 rounded-lg text-[var(--text-muted)] hover:bg-[var(--bg-main)] hover:text-[var(--text-primary)] transition-colors"
                    >
                      <LuDownload class="w-4 h-4" />
                    </button>
                    <button
                      onClick$={() => (deleteModalConv.value = conv)}
                      data-testid="record-delete"
                      title="Delete this conversation from your records"
                      class="flex-shrink-0 p-2 rounded-lg text-[var(--text-muted)] hover:bg-[var(--bg-main)] hover:text-red-400 transition-colors"
                    >
                      <LuTrash2 class="w-4 h-4" />
                    </button>
                  </div>

                  {/* Expanded transcript */}
                  {expandedHash.value === conv.hash && (
                    <div class="border-t border-[var(--border-subtle)] px-4 py-4 space-y-5">
                      {/* Every view offers re-entry - a conversation is a
                          place, not a document. Handoff via sessionStorage
                          (query params are unreliable in the packaged app). */}
                      <div class="flex items-start justify-between gap-3">
                        <ConversationUse startedAt={conv.started_at} />
                        <button
                          onClick$={() => {
                            try {
                              sessionStorage.setItem(
                                "resume-conversation",
                                JSON.stringify({
                                  hash: conv.hash,
                                  agentKey: conv.agent_key,
                                  title: conv.title ?? undefined,
                                }),
                              );
                            } catch {
                              /* handoff unavailable */
                            }
                            nav("/chat/");
                          }}
                          class="px-3 py-1.5 rounded-lg text-xs text-[var(--text-secondary)] border border-[var(--border-subtle)] hover:bg-[var(--bg-card)] hover:text-[var(--text-primary)] transition-colors"
                        >
                          Continue this conversation
                        </button>
                      </div>
                      {transcriptLoading.value ? (
                        <div class="flex justify-center py-4">
                          <div class="w-5 h-5 border-2 border-[var(--bg-button-primary)] border-t-transparent rounded-full animate-spin" />
                        </div>
                      ) : transcriptError.value ? (
                        <div class="py-2 flex items-center justify-between gap-3">
                          <p class="text-sm text-[var(--text-muted)]">
                            Couldn't load this transcript — the conductor may still be starting or busy.
                          </p>
                          <button
                            onClick$={() => loadTranscript(conv.hash, conv.agent_key)}
                            class="flex-shrink-0 px-3 py-1.5 rounded-lg text-xs text-[var(--text-secondary)] border border-[var(--border-subtle)] hover:bg-[var(--bg-card)] hover:text-[var(--text-primary)] transition-colors"
                          >
                            Retry
                          </button>
                        </div>
                      ) : transcriptEntries.value.length === 0 ? (
                        <p class="text-sm text-[var(--text-muted)] py-2">No messages recorded.</p>
                      ) : (
                        transcriptEntries.value.map((entry, i) => (
                          <div key={`${conv.hash}-${i}`} class="text-sm rounded-lg" data-testid="record-entry" data-record-seq={entry.sequence}>
                            {/* Row header: who · when · verified hash */}
                            <div class="flex items-center gap-2 mb-1.5">
                              {entry.role === "user" ? (
                                <div class="w-6 h-6 rounded-full bg-[var(--bg-button-primary)]/15 flex items-center justify-center flex-shrink-0">
                                  <LuUser class="w-3.5 h-3.5 text-[var(--bg-button-primary)]" />
                                </div>
                              ) : thumbUrl.value && thumbUrl.value !== "error" ? (
                                <img src={thumbUrl.value} alt="" class="w-6 h-6 rounded-full object-cover flex-shrink-0" width={24} height={24} />
                              ) : (
                                <div class="w-6 h-6 rounded-full bg-gradient-to-br from-emerald-400 to-teal-500 flex-shrink-0" />
                              )}
                              <span class="font-medium text-[var(--text-primary)]">
                                {entry.role === "user" ? "You" : aiName.value}
                              </span>
                              <span class="text-[11px] text-[var(--text-muted)]">{formatDate(entry.timestamp)}</span>
                              <span
                                class="ml-auto flex items-center gap-1 text-[10px] text-emerald-400/80 font-mono"
                                title={`Holochain entry hash (tamper-proof anchor): ${entry.hash}`}
                              >
                                <LuShieldCheck class="w-3 h-3" />
                                {shortHash(entry.hash)}
                              </span>
                            </div>

                            {/* Content */}
                            <div
                              class="text-[var(--text-primary)] prose-sm pl-8"
                              dangerouslySetInnerHTML={renderMarkdown(entry.content)}
                            />

                            {entry.content && entry.content.trim() && (
                              <div class="pl-8 mt-1">
                                <RememberEntryButton aiId={aiId.value} conversation={conv.hash} role={entry.role} seq={entry.sequence} text={entry.content} />
                              </div>
                            )}

                            <div class="pl-8">
                              {/* Attached context (user turns) */}
                              {entry.role === "user" && entry.attachments && (
                                <details class="mt-2">
                                  <summary class="text-xs text-[var(--text-muted)] cursor-pointer hover:text-[var(--text-secondary)] flex items-center gap-1 select-none">
                                    <LuInfo class="w-3 h-3" />
                                    Attached context ({(entry.attachments.bytes / 1024).toFixed(0)} KB)
                                  </summary>
                                  <div class="mt-2 p-3 rounded-lg bg-[var(--bg-main)] text-xs space-y-2">
                                    <div class="text-[var(--text-muted)] break-all font-mono">sha256: {entry.attachments.sha256}</div>
                                    {entry.attachments.content ? (
                                      <pre class="p-2 rounded bg-[var(--bg-secondary)] text-[var(--text-secondary)] max-h-60 overflow-y-auto whitespace-pre-wrap text-[11px]">{entry.attachments.content}</pre>
                                    ) : (
                                      <div class="text-[var(--text-muted)]">Content too large to store inline — hash recorded for verification.</div>
                                    )}
                                  </div>
                                </details>
                              )}

                              {entry.role === "user" && entry.images && entry.images.length > 0 && (
                                <details class="mt-2">
                                  <summary class="text-xs text-[var(--text-muted)] cursor-pointer hover:text-[var(--text-secondary)] flex items-center gap-1 select-none">
                                    <LuInfo class="w-3 h-3" />
                                    Attached image{entry.images.length > 1 ? `s (${entry.images.length})` : ""}
                                  </summary>
                                  <div class="mt-2 p-3 rounded-lg bg-[var(--bg-main)] text-xs space-y-3">
                                    {entry.images.map((img, ii) => (
                                      <div key={ii} class="space-y-1">
                                        {img.content ? (
                                          <img
                                            src={img.content}
                                            alt={img.filename}
                                            width={120}
                                            height={120}
                                            class="max-h-32 w-auto rounded-md border border-[var(--border-subtle)]"
                                          />
                                        ) : (
                                          <div class="text-[var(--text-muted)]">Image too large to store inline — hash recorded for verification.</div>
                                        )}
                                        <div class="text-[var(--text-muted)] break-all font-mono">
                                          {img.mime} · {(img.bytes / 1024).toFixed(0)} KB · sha256: {img.sha256}
                                        </div>
                                      </div>
                                    ))}
                                  </div>
                                </details>
                              )}

                              {/* Assistant: compact chip row + Provenance expand */}
                              {entry.role === "assistant" && (
                                <div class="mt-2">
                                  <div class="flex flex-wrap items-center gap-1.5 text-[10px]">
                                    <span class="px-1.5 py-0.5 rounded bg-[var(--bg-main)] text-[var(--text-secondary)] font-mono">{entry.model}</span>
                                    {entry.runtime && (
                                      <span class="px-1.5 py-0.5 rounded bg-[var(--bg-main)] text-[var(--text-muted)]">{entry.runtime.online ? "online" : "local"}</span>
                                    )}
                                    {entry.mode && (
                                      <span class="px-1.5 py-0.5 rounded bg-[var(--bg-main)] text-[var(--text-muted)]">{entry.mode}</span>
                                    )}
                                    {entry.tokens && (
                                      <span class="px-1.5 py-0.5 rounded bg-[var(--bg-main)] text-[var(--text-muted)]">
                                        {entry.tokens.tokens_per_second ? `${entry.tokens.tokens_per_second.toFixed(0)} tok/s · ` : ""}{entry.tokens.total_tokens} tok
                                      </span>
                                    )}
                                    {entry.sources && entry.sources.length > 0 && (
                                      <span class="px-1.5 py-0.5 rounded bg-[var(--bg-main)] text-[var(--text-link)]">{entry.sources.length} source{entry.sources.length !== 1 ? "s" : ""}</span>
                                    )}
                                  </div>

                                  {(entry.thinking || entry.system_prompt || (entry.sources && entry.sources.length > 0) || (entry.grounded && entry.grounded.length > 0) || (entry.library && entry.library.length > 0) || entry.runtime) && (
                                    <details class="mt-2 group">
                                      <summary class="text-xs text-[var(--text-muted)] cursor-pointer hover:text-[var(--text-secondary)] flex items-center gap-1 select-none">
                                        <LuInfo class="w-3 h-3" />
                                        Where this reply came from
                                      </summary>
                                      <div class="mt-2 p-3 rounded-lg bg-[var(--bg-main)] text-xs space-y-3">
                                        {entry.runtime && (
                                          <div class="flex flex-wrap gap-x-3 gap-y-1 text-[var(--text-muted)]">
                                            <span>app {entry.runtime.app_version}</span>
                                            {entry.runtime.max_tokens != null && <span>max {entry.runtime.max_tokens} tok</span>}
                                            {entry.tokens && <span>{entry.tokens.completion_tokens} generated · {entry.tokens.total_tokens} total</span>}
                                          </div>
                                        )}
                                        {entry.system_prompt && (
                                          <details>
                                            <summary class="text-[var(--text-muted)] cursor-pointer hover:text-[var(--text-secondary)] select-none">System prompt</summary>
                                            <pre class="mt-1 p-2 rounded bg-[var(--bg-secondary)] text-[var(--text-secondary)] max-h-60 overflow-y-auto whitespace-pre-wrap text-[11px]">{entry.system_prompt}</pre>
                                          </details>
                                        )}
                                        {entry.thinking && (
                                          <details>
                                            <summary class="text-[var(--text-muted)] cursor-pointer hover:text-[var(--text-secondary)] select-none">Thinking</summary>
                                            <div class="mt-1 p-2 rounded bg-[var(--bg-secondary)] text-[var(--text-secondary)] max-h-60 overflow-y-auto prose-sm" dangerouslySetInnerHTML={renderMarkdown(entry.thinking)} />
                                          </details>
                                        )}
                                        {entry.sources && entry.sources.length > 0 && (
                                          <div>
                                            <div class="text-[var(--text-muted)] mb-1">Sources</div>
                                            <ul class="space-y-0.5">
                                              {entry.sources.map((s, si) => (
                                                <li key={si}>
                                                  <a href={s.url} target="_blank" rel="noreferrer" class="text-[var(--text-link)] hover:underline break-all">{s.title || s.url}</a>
                                                </li>
                                              ))}
                                            </ul>
                                          </div>
                                        )}
                                        {entry.grounded && entry.grounded.length > 0 && (
                                          <div>
                                            <div class="text-[var(--text-muted)] mb-1">Grounded sources</div>
                                            <ul class="space-y-2">
                                              {entry.grounded.map((g, gi) => (
                                                <li key={gi}>
                                                  {g.kind === "document" ? (
                                                    <>
                                                      {g.claim && <div class="text-[var(--text-secondary)]">{g.claim}</div>}
                                                      {g.quote && (
                                                        <blockquote class="mt-0.5 pl-2 border-l-2 border-[var(--border-subtle)] text-[var(--text-muted)] italic break-words">“{g.quote}”</blockquote>
                                                      )}
                                                      <div class="mt-0.5 text-[10px] text-[var(--text-muted)] font-mono break-all">
                                                        {g.doc_name || "document"}
                                                        {g.span ? ` · chars ${g.span[0]}–${g.span[1]}` : " · quote located by content"}
                                                        {" · "}{g.doc_sha256.slice(0, 12)}…
                                                      </div>
                                                    </>
                                                  ) : (
                                                    <div class="text-[10px] text-[var(--text-muted)] font-mono break-all">🖼 {g.doc_name || "image"} · sha256 {g.doc_sha256.slice(0, 12)}…</div>
                                                  )}
                                                </li>
                                              ))}
                                            </ul>
                                          </div>
                                        )}
                                        {entry.library && entry.library.length > 0 && (
                                          <div>
                                            <div class="text-[var(--text-muted)] mb-1">Documents given</div>
                                            <ul class="space-y-0.5">
                                              {entry.library.map((d) => (
                                                <li key={d.doc_id} class="text-[var(--text-secondary)]">
                                                  {d.name}
                                                  <span class="text-[10px] text-[var(--text-muted)]">
                                                    {" "}· {d.passages} {d.passages === 1 ? "passage" : "passages"}
                                                  </span>
                                                </li>
                                              ))}
                                            </ul>
                                          </div>
                                        )}
                                      </div>
                                    </details>
                                  )}
                                </div>
                              )}
                            </div>
                          </div>
                        ))
                      )}
                    </div>
                  )}
                </div>
              ))}
            </div>
          ))}
        </div>
      </div>

      <ExportConversationModal
        isOpen={exportModalConv.value !== null}
        conversationTitle={exportModalConv.value?.title || "this conversation"}
        onClose$={$(() => (exportModalConv.value = null))}
        onExport$={$((opts, sign) => {
          const conv = exportModalConv.value;
          exportModalConv.value = null;
          if (conv) handleExport(conv, opts, sign);
        })}
      />

      <ConfirmModal
        isOpen={deleteModalConv.value !== null}
        testId="conversation-delete-confirm"
        title="Delete this conversation?"
        message={`This removes the conversation and all its messages from your records, on this computer and on your other devices when they next connect. ${deleteModalItems.value > 0 ? `${deleteModalItems.value} memory ${deleteModalItems.value === 1 ? "item" : "items"} made from it will be deleted too. ` : ""}${deleteModalCopies.value}Replies in other conversations that quote it are not rewritten. This cannot be undone.`}
        confirmLabel="Delete conversation"
        cancelLabel="Cancel"
        variant="danger"
        busy={deletingConv.value}
        onConfirm$={$(async () => {
          const conv = deleteModalConv.value;
          if (!conv) return;
          deletingConv.value = true;
          deleteError.value = null;
          try {
            const { deleteConversation } = await import(
              "../../utils/holochainTranscripts"
            );
            await deleteConversation(conv.agent_key || agentKey.value, conv.hash);
            // What memory kept from it goes with it.
            const { invoke: call } = await import("@tauri-apps/api/core");
            await call("memory_conversation_deleted", { startedAt: conv.started_at }).catch(() => undefined);
            await copiesDeleted(conv.hash);
            conversations.value = conversations.value.filter(
              (c) => c.hash !== conv.hash,
            );
            sessionStorage.removeItem("record-shown");
            // Its record is gone: back to where the person came from.
            await nav(backTarget());
          } catch (e) {
            console.warn("[Memory] delete conversation failed:", e);
            deleteError.value =
              "This conversation couldn't be deleted. Restart the app and try again - if it still fails, save a diagnostic report from Settings > Help & diagnostics.";
          } finally {
            deletingConv.value = false;
            deleteModalConv.value = null;
          }
        })}
        onCancel$={$(() => (deleteModalConv.value = null))}
      />

    </div>
  );
});

export const head: DocumentHead = {
  title: "The record - Your Own AI",
};
