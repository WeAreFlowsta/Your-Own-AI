import { component$, useSignal, useTask$, useVisibleTask$, $, type QRL } from "@builder.io/qwik";
import { LuEyeOff, LuFileCheck, LuFolderOpen, LuPencil, LuX } from "@qwikest/icons/lucide";
import { useNavigate } from "@builder.io/qwik-city";
import { CONV_USE_EVENT, conversationsNotUsed, setPrivate } from "../utils/memoryUse";
import { lastActiveAt, type ConversationListItem } from "../utils/conversationResume";
import { useTurns } from "../contexts/TurnsContext";
import { isLive } from "../utils/turns";
import { snippetParts, type SearchHit } from "../utils/transcriptSearch";

/** How many matches from the words inside the drawer lists; the page lists them all. */
const INSIDE_SHOWN = 5;

interface ConversationsDrawerProps {
  open: boolean;
  items: ConversationListItem[];
  loading: boolean;
  /** Records answered empty inside the launch grace window - "not yet", not "none". */
  warming?: boolean;
  /** History from another of the person's devices is still on its way: one
   *  quiet line saying so, so a conversation that is not ready has a reason. */
  arriving?: string | null;

  onClose$: QRL<() => void>;
  onResume$: QRL<(item: ConversationListItem) => void>;
  onRename$: QRL<(hash: string, title: string) => void>;
}

/** Rows drawn when the drawer opens, and how many more as it scrolls. */
const ROWS_FIRST = 80;
const ROWS_MORE = 200;

/** Timestamps arrive in microseconds. */
function toMs(us: number): number {
  return us > 1e14 ? us / 1000 : us;
}

function timeAgo(us: number): string {
  const mins = Math.max(1, Math.round((Date.now() - toMs(us)) / 60000));
  if (mins < 60) return `${mins}m`;
  const hours = Math.round(mins / 60);
  if (hours < 24) return `${hours}h`;
  const days = Math.round(hours / 24);
  return `${days}d`;
}

function whenText(us: number): string {
  return new Date(toMs(us)).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

/**
 * Conversations - the temporal lens on the Holochain store. Every
 * conversation is a place: click to re-enter and keep going. (The per-AI
 * Conversations tab on the Memory page is the reflective lens on the same
 * data.)
 */
export const ConversationsDrawer = component$<ConversationsDrawerProps>(
  ({ open, items, loading, warming, arriving, onClose$, onResume$, onRename$ }) => {
    const nav = useNavigate();
    const renamingHash = useSignal<string | null>(null);
    const renameDraft = useSignal("");
    /** Filter by AI - null = all. Cleared when the filtered AI has no rows. */
    const filterAiId = useSignal<string | null>(null);
    // Live dots: a conversation with a reply running at the root, and the
    // AIs with one (on their filter chips).
    const turnsState = useTurns();
    const liveHashes = new Set(turnsState.turns.filter((t) => isLive(t) && t.conversationHash).map((t) => t.conversationHash as string));
    const liveAis = new Set(turnsState.turns.filter((t) => isLive(t)).map((t) => t.aiId));
    const stripAtStart = useSignal(true);
    const stripAtEnd = useSignal(false);
    // Rows drawn so far: the first screens at once, more as the list scrolls
    // near its end. Drawing a thousand rows held the drawer for seconds.
    const drawn = useSignal(ROWS_FIRST);
    // The conversations kept out of memory, by their start.
    const keptOut = useSignal<number[]>([]);
    // What was typed in the find box: titles narrow at once, and the
    // words inside are searched a moment after the typing stops.
    const find = useSignal("");
    const insideHits = useSignal<SearchHit[]>([]);
    useTask$(({ track, cleanup }) => {
      const q = track(() => find.value).trim();
      if (q.length < 3) {
        insideHits.value = [];
        return;
      }
      const t = setTimeout(async () => {
        try {
          const { transcriptSearchAll } = await import("../utils/transcriptSearch");
          insideHits.value = (await transcriptSearchAll([], q, INSIDE_SHOWN)).hits;
        } catch {
          insideHits.value = [];
        }
      }, 300);
      cleanup(() => clearTimeout(t));
    });
    const allConversations = $(async () => {
      try {
        sessionStorage.setItem("conversations-query", find.value);
      } catch {
        /* the page opens with nothing typed */
      }
      await onClose$();
      await nav("/conversations/");
    });
    // eslint-disable-next-line qwik/no-use-visible-task
    useVisibleTask$(({ track, cleanup }) => {
      track(() => open);
      if (!open) return;
      const load = async () => {
        keptOut.value = (await conversationsNotUsed()).filter((u) => u.private).map((u) => u.started_at);
      };
      void load();
      window.addEventListener(CONV_USE_EVENT, load);
      cleanup(() => window.removeEventListener(CONV_USE_EVENT, load));
    });
    const togglePrivate = $(async (startedAt: number) => {
      const on = !keptOut.value.includes(startedAt);
      keptOut.value = on ? [...keptOut.value, startedAt] : keptOut.value.filter((s) => s !== startedAt);
      await setPrivate(startedAt, on).catch(() => {
        keptOut.value = on ? keptOut.value.filter((s) => s !== startedAt) : [...keptOut.value, startedAt];
      });
    });
    if (!open) return null;
    // The AIs that have conversations, in list order - the filter row.
    const ais: { id: string; label: string; imageUrl?: string | null }[] = [];
    for (const it of items) {
      if (!ais.some((a) => a.id === it.aiId)) {
        ais.push({ id: it.aiId, label: it.aiLabel, imageUrl: it.aiImageUrl });
      }
    }
    const activeFilter = ais.some((a) => a.id === filterAiId.value) ? filterAiId.value : null;
    const activeAi = ais.find((a) => a.id === activeFilter) ?? null;
    const needle = find.value.trim().toLowerCase();
    const shown = items.filter((i) => (!activeFilter || i.aiId === activeFilter) && (!needle || i.title.toLowerCase().includes(needle)));
    // Matches inside conversations whose titles are not already listed.
    const inside = needle.length >= 3 ? insideHits.value.filter((h) => !shown.some((i) => i.conversation.hash === h.hash)) : [];
    // ~8 avatars fit the drawer width; beyond that the strip scrolls and the
    // right edge fades until the user reaches the end.
    const mayOverflow = ais.length > 7;
    return (
      <div class="fixed inset-0 z-50">
        <div class="absolute inset-0 bg-black/40" onClick$={onClose$} />
        <aside class="absolute right-0 top-0 h-full w-[340px] max-w-[85vw] bg-[var(--bg-header-footer)] border-l border-[var(--border-subtle)] shadow-2xl flex flex-col">
          <div class="flex items-center justify-between px-4 py-3 border-b border-[var(--border-subtle)]">
            <h2 class="text-base font-semibold text-[var(--text-primary)] font-varela">
              Conversations
            </h2>
            <button
              onClick$={onClose$}
              class="text-[var(--text-muted)] hover:text-[var(--text-primary)]"
              title="Close"
            >
              <LuX class="h-4 w-4" />
            </button>
          </div>
          <div class="px-4 py-2 border-b border-[var(--border-subtle)]">
            <input
              type="text"
              data-testid="conversations-drawer-find"
              value={find.value}
              placeholder="Find a conversation"
              onInput$={(_, el) => {
                find.value = el.value;
                drawn.value = ROWS_FIRST;
              }}
              onKeyDown$={(e) => {
                if (e.key === "Enter") void allConversations();
              }}
              class="w-full bg-[var(--bg-input)] border border-[var(--border-input)] rounded-lg px-3 py-1.5 text-sm text-[var(--text-primary)] placeholder:text-[var(--text-muted)]"
            />
          </div>
          {ais.length > 1 && (
            <div class="relative border-b border-[var(--border-subtle)]">
              <div
                class="flex items-center gap-2 px-4 py-2 overflow-x-auto scroll-smooth"
                style={{ scrollbarWidth: "none" }}
                onScroll$={(_, el) => {
                  stripAtStart.value = el.scrollLeft <= 2;
                  stripAtEnd.value = el.scrollLeft + el.clientWidth >= el.scrollWidth - 2;
                }}
              >
                <button
                  onClick$={() => (filterAiId.value = null)}
                  title="All AIs"
                  class={`shrink-0 px-2 py-0.5 rounded-full text-xs border transition-colors cursor-pointer ${
                    activeFilter === null
                      ? "border-[var(--text-secondary)] text-[var(--text-primary)] bg-[var(--bg-dropdown-hover)]"
                      : "border-[var(--border-subtle)] text-[var(--text-muted)] bg-transparent hover:text-[var(--text-primary)]"
                  }`}
                >
                  All
                </button>
                {activeAi && (
                  <button
                    onClick$={() => (filterAiId.value = null)}
                    title={`Showing only ${activeAi.label} - click to show all`}
                    class="shrink-0 flex items-center gap-1 px-2 py-0.5 rounded-full text-xs border border-[var(--text-secondary)] text-[var(--text-primary)] bg-[var(--bg-dropdown-hover)] cursor-pointer max-w-[120px]"
                  >
                    <span class="truncate">{activeAi.label}</span>
                    <LuX class="h-3 w-3 shrink-0" />
                  </button>
                )}
                {ais.map((ai) => (
                  <button
                    key={ai.id}
                    onClick$={() => (filterAiId.value = activeFilter === ai.id ? null : ai.id)}
                    title={activeFilter === ai.id ? `${ai.label} - show all` : `Only ${ai.label}`}
                    data-live={liveAis.has(ai.id) ? "1" : "0"}
                    class={`relative shrink-0 rounded-full p-0.5 border-2 bg-transparent cursor-pointer transition-colors ${
                      activeFilter === ai.id
                        ? "border-[var(--text-secondary)]"
                        : "border-transparent opacity-70 hover:opacity-100"
                    }`}
                  >
                    {ai.imageUrl ? (
                      <img
                        src={ai.imageUrl}
                        alt={ai.label}
                        width={28}
                        height={28}
                        class="w-7 h-7 rounded-full object-cover block"
                      />
                    ) : (
                      <span class="w-7 h-7 rounded-full bg-[var(--bg-card)] border border-[var(--border-subtle)] flex items-center justify-center text-xs font-semibold text-[var(--text-secondary)]">
                        {(ai.label || "?").charAt(0).toUpperCase()}
                      </span>
                    )}
                    {liveAis.has(ai.id) && (
                      <span class="absolute -right-0.5 -bottom-0.5 h-2.5 w-2.5 rounded-full bg-[var(--bg-button-primary)] ring-2 ring-[var(--bg-header-footer)] animate-pulse" />
                    )}
                  </button>
                ))}
              </div>
              {/* Edge fades say "there's more" - the strip scrolls sideways. */}
              {!stripAtStart.value && (
                <div class="pointer-events-none absolute inset-y-0 left-0 w-8 bg-gradient-to-r from-[var(--bg-header-footer)] to-transparent" />
              )}
              {mayOverflow && !stripAtEnd.value && (
                <div class="pointer-events-none absolute inset-y-0 right-0 w-8 bg-gradient-to-l from-[var(--bg-header-footer)] to-transparent" />
              )}
            </div>
          )}
          <div
            class="flex-1 overflow-y-auto py-1"
            onScroll$={(_, el) => {
              if (drawn.value < shown.length && el.scrollHeight - el.scrollTop - el.clientHeight < 600) drawn.value += ROWS_MORE;
            }}
          >
            {arriving && (
              <div class="flex items-start gap-2 px-4 py-2 text-xs text-[var(--text-muted)]" data-testid="history-arriving">
                <span class="mt-0.5 inline-block h-3 w-3 flex-shrink-0 rounded-full border-2 border-[var(--border-subtle)] border-t-[var(--text-secondary)] animate-spin" />
                <span>{arriving}</span>
              </div>
            )}
            {loading && !warming && (
              <p class="px-4 py-3 text-sm text-[var(--text-muted)]">
                Loading your conversations..
              </p>
            )}
            {warming && items.length === 0 && (
              <div class="flex items-start gap-3 px-4 py-3 text-sm text-[var(--text-muted)]">
                <span class="mt-0.5 inline-block h-4 w-4 flex-shrink-0 rounded-full border-2 border-[var(--border-subtle)] border-t-[var(--text-secondary)] animate-spin" />
                <span>
                  Your records are warming up - just after launch, your
                  conversations take a moment to be ready.
                </span>
              </div>
            )}
            {!loading && !warming && items.length === 0 && (
              <p class="px-4 py-3 text-sm text-[var(--text-muted)]">
                Nothing yet - your conversations will gather here, ready to
                pick back up.
              </p>
            )}
            {shown.slice(0, drawn.value).map((item) => (
              <div
                key={item.conversation.hash}
                data-testid="conversation-item"
                data-copy={item.conversation.source?.startsWith("copy:") ? "1" : "0"}
                data-live={liveHashes.has(item.conversation.hash) ? "1" : "0"}
                class="group flex w-full items-center gap-3 px-4 py-2.5 hover:bg-[var(--bg-dropdown-hover)]"
                title={`Started ${whenText(item.conversation.started_at)} · last active ${whenText(lastActiveAt(item.conversation))}`}
              >
                <span class="relative shrink-0">
                  {item.aiImageUrl ? (
                    <img
                      src={item.aiImageUrl}
                      alt={item.aiLabel}
                      width={28}
                      height={28}
                      class="w-7 h-7 rounded-full object-cover block"
                    />
                  ) : (
                    <span class="block w-7 h-7 rounded-full bg-[var(--bg-card)] border border-[var(--border-subtle)]" />
                  )}
                  {liveHashes.has(item.conversation.hash) && (
                    <span class="absolute -right-0.5 -bottom-0.5 h-2.5 w-2.5 rounded-full bg-[var(--bg-button-primary)] ring-2 ring-[var(--bg-header-footer)] animate-pulse" title="A reply is running" />
                  )}
                </span>
                {renamingHash.value === item.conversation.hash ? (
                  <input
                    type="text"
                    value={renameDraft.value}
                    autoFocus
                    onInput$={(_, el) => (renameDraft.value = el.value)}
                    onKeyDown$={(e) => {
                      if (e.key === "Enter") {
                        if (renameDraft.value.trim()) {
                          onRename$(item.conversation.hash, renameDraft.value.trim());
                        }
                        renamingHash.value = null;
                      } else if (e.key === "Escape") {
                        renamingHash.value = null;
                      }
                    }}
                    onBlur$={() => {
                      if (renameDraft.value.trim()) {
                        onRename$(item.conversation.hash, renameDraft.value.trim());
                      }
                      renamingHash.value = null;
                    }}
                    class="min-w-0 flex-1 bg-[var(--bg-input)] border border-[var(--border-input)] rounded-lg px-2 py-1 text-sm text-[var(--text-primary)]"
                  />
                ) : (
                  <button
                    data-testid="conversation-open"
                    onClick$={() => onResume$(item)}
                    class="min-w-0 flex-1 text-left bg-transparent border-none cursor-pointer"
                  >
                    <span class="block truncate text-sm text-[var(--text-primary)]">
                      {item.title}
                    </span>
                    <span class="block truncate text-xs text-[var(--text-muted)]">
                      {item.aiLabel}
                      {item.folderPath &&
                        ` · ${item.folderPath.split("/").filter(Boolean).pop()}`}
                      {item.conversation.source?.startsWith("copy:") && " · from another of your devices"}
                    </span>
                  </button>
                )}
                <button
                  onClick$={() => {
                    renameDraft.value = item.title;
                    renamingHash.value = item.conversation.hash;
                  }}
                  title="Rename"
                  class="shrink-0 opacity-0 group-hover:opacity-60 hover:!opacity-100 text-[var(--text-muted)] hover:text-[var(--text-primary)] bg-transparent border-none cursor-pointer"
                >
                  <LuPencil class="h-3.5 w-3.5" />
                </button>
                <button
                  data-testid="conversation-private"
                  data-on={keptOut.value.includes(item.conversation.started_at) ? "1" : "0"}
                  onClick$={() => togglePrivate(item.conversation.started_at)}
                  title={
                    keptOut.value.includes(item.conversation.started_at)
                      ? "Kept out of memory. Press to let your AIs use this conversation again."
                      : "Keep this conversation out of memory: it is never searched and nothing is kept from it"
                  }
                  class={`shrink-0 bg-transparent border-none cursor-pointer hover:text-[var(--text-primary)] ${
                    keptOut.value.includes(item.conversation.started_at)
                      ? "text-[var(--text-secondary)]"
                      : "opacity-0 group-hover:opacity-60 hover:!opacity-100 text-[var(--text-muted)]"
                  }`}
                >
                  <LuEyeOff class="h-3.5 w-3.5" />
                </button>
                <button
                  data-testid="conversation-record"
                  onClick$={async () => {
                    // The signed record of this conversation: every message as it was saved, and where each reply came from.
                    sessionStorage.setItem("memory-ai-id", item.aiId);
                    sessionStorage.setItem("memory-agent-key", "");
                    sessionStorage.setItem("record-conversation", item.conversation.hash);
                    await onClose$();
                    await nav("/memory/");
                  }}
                  title="Show the record: every message as it was saved, and where each reply came from"
                  class="shrink-0 opacity-0 group-hover:opacity-60 hover:!opacity-100 text-[var(--text-muted)] hover:text-[var(--text-primary)] bg-transparent border-none cursor-pointer"
                >
                  <LuFileCheck class="h-3.5 w-3.5" />
                </button>
                {item.folderPath && (
                  <LuFolderOpen class="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" />
                )}
                <span class="shrink-0 text-xs text-[var(--text-muted)]">
                  {timeAgo(lastActiveAt(item.conversation))}
                </span>
              </div>
            ))}
            {inside.map((h) => {
              const item = items.find((i) => i.conversation.hash === h.hash);
              return (
                <button
                  key={`${h.hash}:${h.seq}`}
                  type="button"
                  data-testid="conversation-inside"
                  onClick$={async () => {
                    if (item) return onResume$(item);
                    // Not a conversation to pick back up (another program's, through the API): its record.
                    sessionStorage.setItem("memory-ai-id", h.ai_id);
                    sessionStorage.setItem("memory-agent-key", "");
                    sessionStorage.setItem("record-conversation", h.hash);
                    sessionStorage.setItem("record-seq", String(h.seq));
                    await onClose$();
                    await nav("/memory/");
                  }}
                  class="block w-full px-4 py-2 text-left bg-transparent border-none cursor-pointer hover:bg-[var(--bg-dropdown-hover)]"
                >
                  <span class="block truncate text-sm text-[var(--text-primary)]">{item?.title ?? h.title ?? "Conversation"}</span>
                  <span class="block text-xs text-[var(--text-muted)] line-clamp-2">
                    {snippetParts(h.snippet).map(([text, marked], i) =>
                      marked ? (
                        <mark key={i} class="rounded bg-[var(--text-link)]/20 text-[var(--text-primary)] px-0.5">{text}</mark>
                      ) : (
                        <span key={i}>{text}</span>
                      ),
                    )}
                  </span>
                </button>
              );
            })}
            {needle && shown.length === 0 && inside.length === 0 && !loading && (
              <p class="px-4 py-3 text-sm text-[var(--text-muted)]">No conversation matches.</p>
            )}
          </div>
          <button
            type="button"
            data-testid="conversations-all"
            onClick$={allConversations}
            class="px-4 py-3 text-left text-sm text-[var(--text-link)] hover:underline bg-transparent border-0 border-t border-solid border-[var(--border-subtle)] cursor-pointer"
          >
            All conversations
          </button>
        </aside>
      </div>
    );
  },
);
