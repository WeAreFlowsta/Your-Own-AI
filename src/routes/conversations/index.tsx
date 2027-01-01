/**
 * Conversations: every conversation of every AI in one place. Find one by
 * its title or by the words inside, narrow by AI or by where it came from,
 * select and delete. A row opens that conversation's record.
 */

import { component$, useSignal, useComputed$, useVisibleTask$, $ } from "@builder.io/qwik";
import { useNavigate, type DocumentHead } from "@builder.io/qwik-city";
import { BackButton } from "../../components/BackButton";
import { LuMessageSquare } from "@qwikest/icons/lucide";
import AppHeader from "../../components/AppHeader";
import ConfirmModal from "../../components/ConfirmModal";
import LiquidMetalButton from "../../components/LiquidMetalButton";
import ConversationSearch from "../../components/ConversationSearch";
import { useHeaderWorkspace } from "../../hooks/useHeaderWorkspace";
import { useAiData } from "../../contexts/AiDataContext";
import { lastActiveAt, type ConversationListItem } from "../../utils/conversationResume";
import { emptyMayBeWarmup, noteRecordsSeen, WARMUP_POLL_MS } from "../../utils/recordsWarmup";
import { snippetParts, type SearchHit } from "../../utils/transcriptSearch";
import type { SelectedAiModel } from "../../types";
import { copiesDeleted, copiesGoingToo } from "../../utils/projectCopy";

type SourceFilter = "all" | "app" | "api" | "imported";

/** Rows drawn at first, and how many more as the page scrolls. */
const ROWS_FIRST = 100;
const ROWS_MORE = 200;

/** What was typed, kept while a record is open so Back returns to the same list. */
const QUERY_KEY = "conversations-query";

function when(timestamp: number): string {
  const ms = timestamp > 1e15 ? timestamp / 1000 : timestamp;
  return new Date(ms).toLocaleString();
}

/** The rows the list shows: the source and the AI match, and the title or
 *  the words inside match what was typed. Select and delete work on this
 *  set, so "select all" never reaches past what is on screen. */
function conversationsShown(
  items: ConversationListItem[],
  text: string,
  source: SourceFilter,
  aiId: string | null,
  inside: Record<string, SearchHit>,
): ConversationListItem[] {
  const needle = text.trim().toLowerCase();
  return items.filter((i) => {
    const s = i.conversation.source;
    if (aiId && i.aiId !== aiId) return false;
    if (source === "app" && s) return false;
    if (source === "imported" && !s?.startsWith("import:")) return false;
    if (source === "api" && (!s || s.startsWith("import:") || s.startsWith("copy:"))) return false;
    if (!needle) return true;
    return i.title.toLowerCase().includes(needle) || !!inside[i.conversation.hash];
  });
}

export default component$(() => {
  const nav = useNavigate();
  const headerWs = useHeaderWorkspace();
  const aiData = useAiData();

  const items = useSignal<ConversationListItem[]>([]);
  const loading = useSignal(true);
  const warming = useSignal(false);
  const agentKeys = useSignal<string[]>([]);
  const filterText = useSignal("");
  const filterSource = useSignal<SourceFilter>("all");
  const filterAi = useSignal<string | null>(null);
  /** The conversations whose messages match what was typed, by hash. */
  const inside = useSignal<Record<string, SearchHit>>({});
  const selected = useSignal<string[]>([]);
  const drawn = useSignal(ROWS_FIRST);
  const bulkOpen = useSignal(false);
  const bulkItems = useSignal(0);
  /** Files changed in copies of a project that go with them. */
  const bulkCopies = useSignal("");
  const bulkProgress = useSignal<{ done: number; total: number } | null>(null);
  const trouble = useSignal<string | null>(null);

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    try {
      filterText.value = sessionStorage.getItem(QUERY_KEY) || "";
    } catch {
      /* nothing was typed before */
    }
  }, { strategy: "document-ready" });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const ready = track(() => aiData.isInitialized);
    const ais = track(() => aiData.userDefinedAis);
    const thumbs = track(() => aiData.thumbnailObjectUrls);
    if (!ready) return;
    const list = (ais || [])
      .filter((a: any) => a.agentPubKey)
      .map((a: any) => ({ id: a.id, label: a.name, imageUrl: thumbs?.[a.id] || null, aiConfig: { agentPubKey: a.agentPubKey } })) as unknown as SelectedAiModel[];
    agentKeys.value = list.map((a) => a.aiConfig.agentPubKey as string);
    if (list.length === 0) {
      loading.value = false;
      return;
    }
    const { listAllConversations, listAllConversationsCached } = await import("../../utils/conversationResume");
    // What was listed last time shows at once; the records are asked after.
    const cached = await listAllConversationsCached(list, true);
    if (cached.length > 0) {
      items.value = cached;
      loading.value = false;
    }
    for (let attempt = 0; ; attempt++) {
      try {
        const live = await listAllConversations(list, true);
        if (live.length > 0) noteRecordsSeen();
        // A live answer never blanks a list that is on screen.
        if (live.length > 0 || items.value.length === 0) items.value = live;
        loading.value = false;
        if (live.length === 0 && emptyMayBeWarmup()) {
          warming.value = true;
          await new Promise((r) => setTimeout(r, WARMUP_POLL_MS));
          continue;
        }
        warming.value = false;
        return;
      } catch (e) {
        if (attempt >= 4) {
          console.warn("[Conversations] the list could not be read:", e);
          loading.value = false;
          warming.value = false;
          return;
        }
        await new Promise((r) => setTimeout(r, 2000));
      }
    }
  }, { strategy: "document-ready" });

  const shown = useComputed$(() => conversationsShown(items.value, filterText.value, filterSource.value, filterAi.value, inside.value));
  const allShownSelected = useComputed$(() => shown.value.length > 0 && shown.value.every((i) => selected.value.includes(i.conversation.hash)));
  /** The AIs that have conversations, in list order: the faces to narrow by. */
  const faces = useComputed$(() => {
    const out: { id: string; label: string; imageUrl?: string | null }[] = [];
    for (const it of items.value) {
      if (!out.some((a) => a.id === it.aiId)) out.push({ id: it.aiId, label: it.aiLabel, imageUrl: it.aiImageUrl });
    }
    return out;
  });

  const openRecord = $(async (item: ConversationListItem, seq?: number) => {
    try {
      sessionStorage.setItem(QUERY_KEY, filterText.value);
      sessionStorage.setItem("memory-ai-id", item.aiId);
      sessionStorage.setItem("memory-agent-key", "");
      sessionStorage.setItem("record-conversation", item.conversation.hash);
      if (typeof seq === "number") sessionStorage.setItem("record-seq", String(seq));
      else sessionStorage.removeItem("record-seq");
    } catch {
      /* the record opens on the list's first conversation otherwise */
    }
    await nav("/memory/");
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

      <div
        class="flex-1 overflow-y-auto"
        onScroll$={(_, el) => {
          if (drawn.value < shown.value.length && el.scrollHeight - el.scrollTop - el.clientHeight < 800) drawn.value += ROWS_MORE;
        }}
      >
        <div class="max-w-5xl mx-auto px-5 py-8" data-testid="conversations-page">
          <div class="flex items-center gap-3 mb-6">
            <BackButton />
            <div class="min-w-0 flex-1">
              <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela leading-tight">Conversations</h2>
              <p class="text-sm text-[var(--text-secondary)]" data-testid="conversations-count">
                {loading.value
                  ? "Loading…"
                  : warming.value && items.value.length === 0
                    ? "Your records are warming up…"
                    : `${items.value.length.toLocaleString("en-US")} conversation${items.value.length === 1 ? "" : "s"}`}
              </p>
            </div>
            {/* The list is long and draws as it is scrolled: the way in for
                conversations from elsewhere is up here, not under it. */}
            {!loading.value && items.value.length > 0 && (
              <LiquidMetalButton variant="secondary" class="flex-shrink-0 px-4 py-2 text-sm" testId="conversations-bring-in" onClick$={() => nav("/add-ons/imports/")}>
                Import
              </LiquidMetalButton>
            )}
          </div>

          {trouble.value && (
            <div class="mb-5 flex items-start justify-between gap-3 p-3 rounded-lg bg-red-500/10 border border-red-500/25 text-xs text-[var(--text-secondary)]">
              <span>{trouble.value}</span>
              <button class="flex-shrink-0 text-[var(--text-muted)] hover:text-[var(--text-primary)]" onClick$={() => (trouble.value = null)}>
                ✕
              </button>
            </div>
          )}

          {loading.value ? (
            <div class="text-center py-16">
              <div class="inline-block w-8 h-8 border-4 border-[var(--border-subtle)] border-t-[var(--bg-button-primary)] rounded-full animate-spin"></div>
            </div>
          ) : items.value.length === 0 ? (
            <div class="text-center py-16 rounded-2xl border border-dashed border-[var(--border-subtle)]">
              <LuMessageSquare class="w-12 h-12 mx-auto mb-3 text-[var(--text-muted)]" />
              <p class="text-lg text-[var(--text-primary)]">{warming.value ? "Your records are warming up" : "No conversations yet"}</p>
              <p class="text-sm mt-1 text-[var(--text-secondary)]">
                {warming.value ? "Just after launch, your conversations take a moment to be ready." : "Every conversation you have gathers here."}
              </p>
              {!warming.value && (
                <LiquidMetalButton variant="secondary" class="mt-4 px-4 py-2 text-sm" testId="conversations-bring-in" onClick$={() => nav("/add-ons/imports/")}>
                  Bring in conversations from another AI tool
                </LiquidMetalButton>
              )}
            </div>
          ) : (
            <div class="space-y-3">
              <div class="flex flex-wrap items-center gap-2 text-xs">
                <input
                  type="text"
                  data-testid="conversations-find"
                  value={filterText.value}
                  placeholder="Find by title or by the words inside"
                  onInput$={(_, el) => {
                    filterText.value = el.value;
                    drawn.value = ROWS_FIRST;
                    if (el.value.trim().length < 3) inside.value = {};
                  }}
                  class="min-w-[12rem] flex-1 bg-[var(--bg-input)] border border-[var(--border-input)] rounded-lg px-3 py-1.5 text-sm text-[var(--text-primary)] placeholder:text-[var(--text-muted)]"
                />
                <div class="flex items-center gap-1">
                  {(
                    [
                      ["all", "All"],
                      ["app", "In the app"],
                      ["api", "API"],
                      ["imported", "Imported"],
                    ] as [SourceFilter, string][]
                  ).map(([key, label]) => (
                    <button
                      key={key}
                      type="button"
                      data-testid={`conversations-source-${key}`}
                      onClick$={() => (filterSource.value = key)}
                      class={`px-2.5 py-1 rounded-full border transition-colors ${
                        filterSource.value === key
                          ? "border-[var(--text-link)] text-[var(--text-link)] bg-[var(--text-link)]/10"
                          : "border-[var(--border-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              {faces.value.length > 1 && (
                <div class="flex items-center gap-2 overflow-x-auto" style={{ scrollbarWidth: "none" }}>
                  {faces.value.map((ai) => (
                    <button
                      key={ai.id}
                      type="button"
                      data-testid="conversations-ai"
                      data-on={filterAi.value === ai.id ? "1" : "0"}
                      onClick$={() => (filterAi.value = filterAi.value === ai.id ? null : ai.id)}
                      title={filterAi.value === ai.id ? `${ai.label}: show all` : `Only ${ai.label}`}
                      class={`shrink-0 rounded-full p-0.5 border-2 bg-transparent cursor-pointer transition-colors ${
                        filterAi.value === ai.id ? "border-[var(--text-secondary)]" : "border-transparent opacity-70 hover:opacity-100"
                      }`}
                    >
                      {ai.imageUrl ? (
                        <img src={ai.imageUrl} alt={ai.label} width={28} height={28} class="w-7 h-7 rounded-full object-cover block" />
                      ) : (
                        <span class="w-7 h-7 rounded-full bg-[var(--bg-card)] border border-[var(--border-subtle)] flex items-center justify-center text-xs font-semibold text-[var(--text-secondary)]">
                          {(ai.label || "?").charAt(0).toUpperCase()}
                        </span>
                      )}
                    </button>
                  ))}
                </div>
              )}

              <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-[var(--text-muted)]">
                <label class="inline-flex items-center gap-2 cursor-pointer select-none">
                  <input
                    type="checkbox"
                    data-testid="conversations-select-all"
                    checked={allShownSelected.value}
                    disabled={shown.value.length === 0}
                    onChange$={() => {
                      const hashes = shown.value.map((i) => i.conversation.hash);
                      selected.value = allShownSelected.value
                        ? selected.value.filter((h) => !hashes.includes(h))
                        : Array.from(new Set([...selected.value, ...hashes]));
                    }}
                  />
                  <span data-testid="conversations-shown">
                    {shown.value.length === items.value.length
                      ? `Select all ${shown.value.length}`
                      : `Select all ${shown.value.length} shown of ${items.value.length}`}
                  </span>
                </label>
                {selected.value.length > 0 && (
                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      onClick$={() => (selected.value = [])}
                      class="px-2.5 py-1 rounded-full border border-[var(--border-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    >
                      Clear
                    </button>
                    <button
                      type="button"
                      data-testid="conversations-delete-selected"
                      onClick$={async () => {
                        bulkItems.value = 0;
                        bulkCopies.value = "";
                        void copiesGoingToo([...selected.value]).then((line) => (bulkCopies.value = line));
                        bulkOpen.value = true;
                        const { invoke: call } = await import("@tauri-apps/api/core");
                        let made = 0;
                        for (const i of items.value.filter((x) => selected.value.includes(x.conversation.hash))) {
                          made += await call<number>("memory_delete_preview", { startedAt: i.conversation.started_at }).catch(() => 0);
                        }
                        bulkItems.value = made;
                      }}
                      class="px-3 py-1 rounded-full border border-red-500/40 text-red-400 hover:bg-red-500/10"
                    >
                      Delete {selected.value.length} selected
                    </button>
                  </div>
                )}
              </div>

              {/* The words half of the search: what it finds joins the rows
                  below, each with the line that matched. */}
              <ConversationSearch
                aiId=""
                agentKey=""
                agentKeys={agentKeys.value}
                query={filterText.value}
                listHits={false}
                onHits$={$((hits: SearchHit[]) => {
                  const by: Record<string, SearchHit> = {};
                  for (const h of hits) by[h.hash] = h;
                  inside.value = by;
                })}
                onOpen$={$(() => undefined)}
              />

              {shown.value.length === 0 && <p class="py-6 text-center text-sm text-[var(--text-muted)]">No conversations match.</p>}

              {shown.value.slice(0, drawn.value).map((item) => {
                const conv = item.conversation;
                const hit = filterText.value.trim().length >= 3 ? inside.value[conv.hash] : undefined;
                return (
                  <div
                    key={conv.hash}
                    data-testid="conversations-row"
                    data-hash={conv.hash}
                    class={`flex items-center gap-1 rounded-xl border bg-[var(--bg-card)] transition-colors ${
                      selected.value.includes(conv.hash)
                        ? "border-[var(--text-link)]/60"
                        : "border-[var(--border-subtle)] hover:border-[var(--border-primary)]/40"
                    }`}
                  >
                    <input
                      type="checkbox"
                      data-testid="conversations-select"
                      checked={selected.value.includes(conv.hash)}
                      title="Select this conversation"
                      onChange$={() => {
                        selected.value = selected.value.includes(conv.hash)
                          ? selected.value.filter((h) => h !== conv.hash)
                          : [...selected.value, conv.hash];
                      }}
                      class="ml-3 flex-shrink-0 cursor-pointer"
                    />
                    <button
                      type="button"
                      data-testid="conversations-open"
                      class="flex-1 flex items-center gap-3 min-w-0 px-3 py-3 text-left bg-transparent border-none cursor-pointer"
                      title="Open this conversation's record"
                      onClick$={() => openRecord(item, hit?.seq)}
                    >
                      {item.aiImageUrl ? (
                        <img src={item.aiImageUrl} alt={item.aiLabel} width={32} height={32} class="w-8 h-8 flex-shrink-0 rounded-full object-cover" />
                      ) : (
                        <span class="w-8 h-8 flex-shrink-0 rounded-full bg-[var(--bg-main)] flex items-center justify-center text-xs font-semibold text-[var(--text-secondary)]">
                          {(item.aiLabel || "?").charAt(0).toUpperCase()}
                        </span>
                      )}
                      <div class="min-w-0 flex-1">
                        <div class="font-medium text-[var(--text-primary)] truncate">{item.title}</div>
                        {hit && (
                          <p class="mt-0.5 text-sm text-[var(--text-secondary)] line-clamp-2" data-testid="conversations-line">
                            {snippetParts(hit.snippet).map(([text, marked], i) =>
                              marked ? (
                                <mark key={i} class="rounded bg-[var(--text-link)]/20 text-[var(--text-primary)] px-0.5">{text}</mark>
                              ) : (
                                <span key={i}>{text}</span>
                              ),
                            )}
                            {hit.more > 0 && <span class="text-xs text-[var(--text-muted)]"> · {hit.more} more</span>}
                          </p>
                        )}
                        <div class="mt-0.5 flex items-center gap-2 flex-wrap text-[11px] text-[var(--text-muted)]">
                          <span>{item.aiLabel}</span>
                          <span>{when(lastActiveAt(conv))}</span>
                          {conv.source && !conv.source.startsWith("copy:") && (
                            <span class="px-1.5 py-0.5 rounded bg-[var(--text-link)]/15 text-[var(--text-link)] font-semibold tracking-wide">
                              {conv.source.startsWith("import:") ? "Imported" : "API"}
                            </span>
                          )}
                        </div>
                      </div>
                    </button>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      <ConfirmModal
        isOpen={bulkOpen.value}
        testId="conversations-delete-confirm"
        title={`Delete ${selected.value.length} conversation${selected.value.length === 1 ? "" : "s"}?`}
        message={`This removes the selected conversations and all their messages from your records, on this computer and on your other devices when they next connect.${bulkItems.value > 0 ? ` ${bulkItems.value} memory ${bulkItems.value === 1 ? "item" : "items"} made from them will be deleted too.` : ""} ${bulkCopies.value}This cannot be undone.`}
        confirmLabel={
          bulkProgress.value
            ? `Deleting ${bulkProgress.value.done} of ${bulkProgress.value.total}...`
            : `Delete ${selected.value.length} conversation${selected.value.length === 1 ? "" : "s"}`
        }
        cancelLabel="Cancel"
        variant="danger"
        busy={bulkProgress.value !== null}
        onConfirm$={$(async () => {
          const targets = items.value.filter((i) => selected.value.includes(i.conversation.hash));
          if (targets.length === 0) {
            bulkOpen.value = false;
            return;
          }
          trouble.value = null;
          bulkProgress.value = { done: 0, total: targets.length };
          const failed: string[] = [];
          try {
            const { deleteConversation } = await import("../../utils/holochainTranscripts");
            const { invoke: call } = await import("@tauri-apps/api/core");
            for (const t of targets) {
              const conv = t.conversation;
              try {
                await deleteConversation(conv.agent_key, conv.hash);
                // What memory kept from it goes with it.
                await call("memory_conversation_deleted", { startedAt: conv.started_at }).catch(() => undefined);
                await copiesDeleted(conv.hash);
                items.value = items.value.filter((i) => i.conversation.hash !== conv.hash);
              } catch (e) {
                console.warn("[Conversations] delete failed for", conv.hash.slice(0, 12), e);
                failed.push(conv.hash);
              }
              bulkProgress.value = { done: bulkProgress.value!.done + 1, total: targets.length };
            }
          } finally {
            selected.value = failed;
            bulkProgress.value = null;
            bulkOpen.value = false;
          }
          if (failed.length > 0) {
            trouble.value = `${failed.length} of ${targets.length} conversation${targets.length === 1 ? "" : "s"} couldn't be deleted and ${failed.length === 1 ? "stays" : "stay"} selected. Restart the app and try again - if it still fails, save a diagnostic report from Settings > Help & diagnostics.`;
          }
        })}
        onCancel$={$(() => {
          if (bulkProgress.value === null) bulkOpen.value = false;
        })}
      />
    </div>
  );
});

export const head: DocumentHead = {
  title: "Conversations - Your Own AI",
};
