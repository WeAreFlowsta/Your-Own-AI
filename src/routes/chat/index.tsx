import { MEMORY_SHARED_EVENT, type MemorySharedDetail } from "../../components/memory/SentLine";
import { LOOK_FURTHER } from "../../utils/openOffer";
import { lastKnownEntitled } from "../../utils/entitlement";
import { toggleAgentView } from "../../utils/agentView";
import { RESUME_EVENT } from "../../utils/projectOverview";
/**
 * Chat Page (Qwik City route) - Main conversation interface
 * Migrated from React ChatPage.tsx
 */

import { useComputed$, component$, useSignal, useContext, useVisibleTask$, $, useTask$, useStore } from "@builder.io/qwik";
import { type DocumentHead, useNavigate } from "@builder.io/qwik-city";
import { invoke } from "@tauri-apps/api/core";
import { setMedicalOnlineAlways } from "../../utils/medicalModel";

import { ThemeContext } from "../layout";
import { useAiData, useAiDataActions } from "../../contexts/AiDataContext";
import { useChat, MAX_IMAGES_PER_MESSAGE } from "../../hooks/useChat";
import { useAgentSession, readRecentFolders, resolveBinaryPath } from "../../hooks/useAgentSession";
import { instructionsGiven, projectName } from "../../utils/projectInstructions";
import { chooseProjectFolder, conversationProject } from "../../utils/projectFolder";
import { copyPlace, type BroughtNote, type WorkCopy } from "../../utils/projectCopy";
import { REVIEW_ASK_EVENT, REVIEW_FIX_EVENT, startReview, type ReviewAsk } from "../../utils/review";
import { permissionModeForTools, setPermissionModeForTools, type AgentPermissionMode } from "../../utils/agentPermissions";
import { ConversationsDrawer } from "../../components/ConversationsDrawer";
import { useTurns } from "../../contexts/TurnsContext";
import { abortTurn, isLive, liveAgentTurn, engineHolder, noteOpenConversation, takePendingOpen, TURN_OPEN_EVENT, type Turn, allTurns, getTurn, dropTurn } from "../../utils/turns";
import OnlineModelsDoor from "../../components/OnlineModelsDoor";
import { loadModelBounded } from "../../utils/loadModelBounded";
import { uiLog } from "../../utils/uiLog";
import {
  listAllConversations,
  listAllConversationsCached,
  loadConversationMessages,
  loadConversationFromText,
  messagesFromText,
  LONG_FROM_TEXT,
  TEXT_PAGE,
  getConversationFolder,
  rememberConversationFolder,
  rememberReadWithoutFolder,
  readsWithoutFolder,
  rememberLastConversation,
  readLastConversation,
  initConversationNotes,
  sanitizeTitle,
  setConversationTitleOverride,
  getConversationTitleOverride,
  type ConversationListItem,
  type LastConversationPointer,
  lastActiveAt,
  withoutUnansweredPlaceholder,
} from "../../utils/conversationResume";
import { moveList } from "../../utils/viewFollow";
import { COMPACT_COMMAND, autoCompactOn, setAutoCompact, type ProjectContext } from "../../utils/projectContext";
import { emptyMayBeWarmup, noteRecordsSeen, WARMUP_POLL_MS } from "../../utils/recordsWarmup";
import { fillConversationText, getConversationArrival, getConversationNewest, getConversations, getConversationText, getConversationTextPage, getHistoryArrival, waitForHolochainReady } from "../../utils/holochainTranscripts";

/** How often a copy on screen (an item in the open drawer, or the
 *  conversation open read-only) asks whether its records have arrived. */
const COPY_RECHECK_MS = 20_000;
// A conversation waiting for its messages to arrive from another device: how
// often it looks again, when it adds the pointer for a computer that is
// gone, and when it stops looking (a later click starts it again).
const ARRIVAL_POLL_MS = 5_000;
const ARRIVAL_POLL_PARTIAL_MS = 20_000;
const ARRIVAL_GONE_HINT_MS = 10 * 60_000;
const ARRIVAL_MAX_MS = 2 * 60 * 60_000;
import ConfirmModal from "../../components/ConfirmModal";
import GpuSafeModeNotice from "../../components/GpuSafeModeNotice";
import { VisionDownloadCard } from "../../components/VisionDownloadCard";
import { OcrAttachStatus } from "../../components/OcrAttachStatus";
import { useVisionDownload } from "../../contexts/VisionDownloadContext";

import ChatContainer from "../../components/ChatContainer";
import CodePanel from "../../components/CodePanel";
import AppHeader from "../../components/AppHeader";
import {
  firstModelInFlight,
  firstModelWaitingPlaceholder,
  heldTurn,
  clearHeldTurn,
  FIRST_MODEL_CHANGED,
  FIRST_MODEL_READY,
  markAgentModelQueued,
} from "../../utils/firstModel";
import { offerOnceDownloading } from "../../utils/actionLabels";

import type { SelectedAiModel, ChatAction, AttachedFile, AttachedImage, UserDefinedAI, Message, LibraryDocGiven } from "../../types";
import { activeTools } from "../../utils/carry";
import LiquidMetalButton from "../../components/LiquidMetalButton";
import veeboThumb from "../../assets/veebo-thumb.jpg";

/** Module-level flag — survives Qwik dev-mode re-mounts */

/** SystemInfo shape returned by Tauri's get_system_info command */
interface SystemInfo {
  total_memory_gb: number;
  used_memory_gb: number;
  cpu_count: number;
  os_name: string;
  os_version: string;
  gpu_name: string | null;
  total_vram_gb: number | null;
}

/** The turn's answer is already on the page - by id, or by text when the
 *  records (which give resumed messages fresh ids) hold it. */
function turnShown(t: Turn, messages: Message[]): boolean {
  return messages.some(
    (m) => m.id === t.assistant.id || (m.role === "assistant" && !!t.assistant.content && m.content === t.assistant.content),
  );
}

export default component$(() => {
  const nav = useNavigate();
  const { theme } = useContext(ThemeContext);

  const aiDataState = useAiData();
  const { updateCustomAi } = useAiDataActions();

  // --- Signals (replace useState) ---
  const currentModel = useSignal<string | null>(null);
  const input = useSignal("");
  const selectedAction = useSignal<ChatAction>(null);
  const sidePanelContent = useSignal<{
    messageId: string;
    codeString: string;
    language: string;
  } | null>(null);
  const isSidePanelVisible = useSignal(true);
  const isModelLoading = useSignal(false);
  const modelLoadTime = useSignal<number | null>(null);
  const modelTooBig = useSignal(false);
  const modelIssue = useSignal("");
  const showModelWidget = useSignal(false);
  // Message-field text while the first model (welcome wizard) downloads.
  const firstModelPlaceholder = useSignal<string | null>(null);
  // A question held during the first download whose model landed while
  // this page was away - sent as soon as the AI list is real.
  const sendHeldWhenReady = useSignal(false);
  const systemInfo = useSignal<SystemInfo | null>(null);
  const attachedFiles = useSignal<AttachedFile[]>([]);
  const attachedImages = useSignal<AttachedImage[]>([]);
  /** Data URLs of attached pictures the document reader read into text. */
  const picturesReadAsText = useSignal<string[]>([]);
  // A scanned PDF the user attached while OCR isn't installed — drives the offer.
  const ocrNeeded = useSignal<{ filePath: string; filename: string } | null>(null);
  // A scanned PDF currently being OCR'd (installed path) — drives the "reading…"
  // notice, since OCR can take a while and scales with page count.
  const ocrProcessing = useSignal<string | null>(null);
  // Filename currently being read into context (any type) - drives the
  // reading notice so a big PDF drop never looks like nothing happened.
  const attachReading = useSignal<string | null>(null);
  const contextWindowSize = useSignal(8192);
  // The reading room's ceiling for the running model on this machine.
  const contextCeiling = useSignal(8192);

  // Refs (replace useRef)
  const messagesEndRef = useSignal<HTMLDivElement | undefined>();
  const hasCheckedForModels = useSignal(false);

  // Selected AI (placeholder until data loads from store)
  // Uses a non-matching ID so TASK B auto-switches to the real first active AI on hydration
  // A message sent before the AIs are read is waiting for them (handleSubmit).
  const sendWaitsForAi = useSignal(false);
  const selectedAi = useSignal<SelectedAiModel>({
    id: "__placeholder__",
    label: "",
    imageUrl: veeboThumb,
    aiConfig: {
      id: "__placeholder__",
      name: "",
      description: "",
      baseArchetypeId: "veebo",
      model: "",
      systemPrompt: "",
      status: "active",
      lengthDisposition: "balanced",
      defaultMode: "chat",
      useEmojis: false,
    },
  });

  const visionDownload = useVisionDownload();

  // useChat hook — pass signals directly
  const {
    state: chatState,
    sendMessage,
    stopGeneration,
    stopAtBoundary,
    resetChat,
    retry,
    groundMessage$,
  } = useChat({
    selectedAi,
    currentModel,
    isModelLoading,
    modelLoadTime,
    modelTooBig,
    modelIssue,
  });

  // A reply that kept going while this page was away (utils/turns.ts): the
  // live turn of the open conversation, unless this page already holds its
  // messages (it started it, or folded it in below). Rendered after the
  // records' messages; the composer shows Stop for it; when it ends, its two
  // messages are folded into the page's list so they stay when the turn is
  // pruned from the root.
  const turnsState = useTurns();
  const attached = useComputed$(() => {
    const hash = chatState.conversationHash;
    if (!hash) return null;
    // Records give resumed messages fresh ids, so a turn that ended and was
    // recorded before the records were read is matched by its text too -
    // otherwise the answer would show twice.
    const t = turnsState.turns.find((x) => x.conversationHash === hash && !turnShown(x, chatState.messages));
    return t ?? null;
  });
  useTask$(({ track }) => {
    const t = track(() => attached.value);
    if (!t || isLive(t)) return;
    if (!turnShown(t, chatState.messages)) {
      uiLog(`[turns] folding ended turn ${t.id.slice(0, 8)} into the page (conversation ${t.conversationHash?.slice(0, 12)})`);
      const base = withoutUnansweredPlaceholder(chatState.messages);
      // A bubble that never got anything (cancelled before output) is noise.
      const empty = t.assistant.content === "" && !(t.assistant.agentLog ?? []).length && !t.assistant.error;
      chatState.messages = [
        ...base,
        ...(base.some((m) => m.role === "user" && m.content === t.user.content) ? [] : [{ ...t.user }]),
        ...(empty ? [] : [{ ...t.assistant, isLoading: false }]),
      ];
    }
  });
  // The records' view of the open conversation plus the attached turn: the
  // resume's "never got an answer" bubble goes (the answer is on its way),
  // and the question is not shown twice.
  const shownMessages = useComputed$(() => {
    const t = attached.value;
    if (!t) return chatState.messages;
    const base = withoutUnansweredPlaceholder(chatState.messages);
    return [
      ...base,
      ...(base.some((m) => m.role === "user" && m.content === t.user.content) ? [] : [t.user]),
      t.assistant,
    ];
  });

  // Folder (Build agent) session - while a folder is open, every prompt goes
  // through the agent instead of the direct model call (one brain).
  const {
    agentState,
    openFolder$,
    discardCopy$,
    openToolsSession$,
    closeFolder$,
    sendPrompt$: sendAgentPrompt$,
    prepareTurn$: prepareAgentTurn$,
    discardPreparedTurn$: discardPreparedAgentTurn$,
    resendLast$: resendAgentLast$,
    cancelTurn$,
    respondPermission$,
    answerPermissionByReply$,
    acceptOverloadOffer$,
    dismissOverloadOffer$,
    setPermissionMode$,
    undoTurn$,
  } = useAgentSession({ chatState, selectedAi });

  // "Use online models for this AI" on a struggle notice: the AI's model
  // setting becomes Auto - Online and Offline (the person's click is the
  // consent, the same setting they would make in Edit) and the last
  // prompt goes again.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    const onGoOnline = async () => {
      const id = selectedAi.value.aiConfig?.id;
      if (!id) return;
      try {
        await updateCustomAi(id, { model: "auto:online-offline" });
      } catch {
        return;
      }
      await resendAgentLast$();
    };
    window.addEventListener("yoai-go-online", onGoOnline);
    // The memory switch, changed from the line under a reply: the open
    // chat uses it with the next message.
    const onMemoryShared = (e: Event) => {
      const d = (e as CustomEvent<MemorySharedDetail>).detail;
      const ai = selectedAi.value;
      if (d && ai?.aiConfig?.id === d.aiId) selectedAi.value = { ...ai, aiConfig: { ...ai.aiConfig, memoryOnline: d.on } };
    };
    window.addEventListener(MEMORY_SHARED_EVENT, onMemoryShared);
    // "Show the record", pressed on a reply: this conversation's signed record, at that message.
    const onShowRecord = (e: Event) => {
      const d = (e as CustomEvent<{ aiId?: string; seq?: number }>).detail;
      const hash = chatState.conversationHash;
      if (!hash) return;
      sessionStorage.setItem("memory-ai-id", d?.aiId || selectedAi.value.aiConfig?.id || "");
      sessionStorage.setItem("memory-agent-key", "");
      sessionStorage.setItem("record-conversation", hash);
      if (typeof d?.seq === "number") sessionStorage.setItem("record-seq", String(d.seq));
      void nav("/memory/");
    };
    window.addEventListener("yoai-show-record", onShowRecord);
    cleanup(() => {
      window.removeEventListener("yoai-go-online", onGoOnline);
      window.removeEventListener("yoai-show-record", onShowRecord);
      window.removeEventListener(MEMORY_SHARED_EVENT, onMemoryShared);
    });
  });

  // The permission the agent waits on right now, from the turn's own
  // record - shown above the input field by ChatContainer.
  const pendingPermission = useComputed$(() => {
    const id = agentState.pendingPermissionId;
    if (id === null) return null;
    for (let i = chatState.messages.length - 1; i >= 0; i--) {
      for (const it of chatState.messages[i].agentLog ?? []) {
        if (it.type === "permission" && it.permission.requestId === id) return it.permission;
      }
    }
    return null;
  });
  const showCloseFolderConfirm = useSignal(false);
  // The header workspace slot: exists only when Build is installed.
  const buildInstalled = useSignal(false);
  // Projects installing from the tools cue: progress on the line itself.
  const buildInstalling = useSignal(false);
  const buildInstallPercent = useSignal(0);
  const recentFolders = useSignal<string[]>([]);


  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    track(() => agentState.folderPath);
    recentFolders.value = readRecentFolders();
    if (!buildInstalled.value) {
      invoke<boolean>("path_is_file", { path: resolveBinaryPath() })
        .then(async (present) => {
          if (present) {
            buildInstalled.value = true;
            return;
          }
          // The saved path can go stale (cleared storage, moved data dir) -
          // the installer's own record is the fallback truth.
          try {
            const s = (await invoke("build_install_status")) as {
              installed: boolean;
              path: string | null;
            };
            if (s.installed && s.path) {
              localStorage.setItem("build-binary-path", s.path);
              buildInstalled.value = true;
            }
          } catch {
            buildInstalled.value = false;
          }
        })
        .catch(() => (buildInstalled.value = false));
    }
    // Install/uninstall can land while any page is open - flip the gate.
    import("@tauri-apps/api/event").then(({ listen }) => {
      listen("build-install-done", () => { buildInstalled.value = true; buildInstalling.value = false; });
      listen("build-install-failed", () => { buildInstalling.value = false; });
      listen("build-uninstalled", () => (buildInstalled.value = false));
      // Every model load, whichever path starts it (a project turn's
      // switch, the session pre-load, the vision sidecar): the chip pulses
      // with the name and the bar shows the load, as chat's own loads do.
      listen<{ state?: string; model?: string; error?: string }>("model-load", (e) => {
        const model = typeof e.payload?.model === "string" ? e.payload.model : "";
        if (e.payload?.state === "loading") {
          isModelLoading.value = true;
          if (model) currentModel.value = model;
          modelIssue.value = "";
        } else if (e.payload?.state === "ready") {
          isModelLoading.value = false;
          if (model) currentModel.value = model;
        } else if (e.payload?.state === "failed") {
          isModelLoading.value = false;
          if (typeof e.payload?.error === "string" && e.payload.error && !modelIssue.value) modelIssue.value = e.payload.error;
        } else if (e.payload?.state === "unloaded") {
          // The model the chip names is gone (it gave its memory back, or
          // its engine ended): the chip names the one still loaded, or goes.
          if (model && currentModel.value === model && !isModelLoading.value) {
            void import("../../utils/loadedModel").then(({ loadedModelNow }) => loadedModelNow()).then((m) => {
              if (currentModel.value === model) currentModel.value = m;
            });
          }
        }
      });
      listen<{ filename?: string; percent?: number }>("model-download-progress", (e) => {
        if (typeof e.payload?.filename === "string" && e.payload.filename.startsWith("your-own-ai-build-")) {
          buildInstalling.value = true;
          buildInstallPercent.value = Math.round(e.payload.percent ?? 0);
        }
      });
    });
    // The bridge owns the workspace: after navigating away and back (the
    // route remounts), pick the open folder back up from its status.
    if (!agentState.folderPath) {
      invoke<{ running: boolean; sessionId: string | null; folder: string | null; copy?: WorkCopy | null; tools?: boolean; permissionMode?: AgentPermissionMode }>(
        "build_agent_status",
      )
        .then((status) => {
          if (status.folder && !agentState.folderPath) {
            const isTools = status.tools ?? status.folder.includes("tool-sessions");
            const aiKnown = selectedAi.value.id !== "__placeholder__";
            if (isTools && aiKnown && !activeTools(selectedAi.value.aiConfig).length) {
              // Left over from an AI that carries tools; this one does not.
              invoke("stop_build_agent").catch(() => {});
              return;
            }
            agentState.folderPath = status.folder;
            agentState.copy = status.copy ?? null;
            agentState.mode = isTools ? "tools" : "project";
            agentState.sessionAiId = selectedAi.value.aiConfig?.id ?? null;
            // The level the session works with, which may have been changed
            // on another page.
            if (status.permissionMode) agentState.permissionMode = status.permissionMode;
            if (!isTools) {
              const folder = status.folder;
              instructionsGiven(folder).then((given) => { if (agentState.folderPath === folder) agentState.rulesFile = given; }).catch(() => {});
            }
            // Mid-startup remount keeps the starting state; the hook's own
            // agent-ready listener flips it live.
            // A turn adopted from the root already says "working".
            if (agentState.status !== "working") {
              agentState.status = status.running
                ? status.sessionId
                  ? "ready"
                  : "starting"
                : "stopped";
            }
          }
        })
        .catch(() => {});
    }
  });

  // Approvals for tools in chat: the open session's live mode when it is
  // this AI's, else the AI's remembered choice (what its next session opens with).
  const toolsPermMode = useSignal<AgentPermissionMode>("ask");
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const id = track(() => selectedAi.value.aiConfig?.id);
    const live = track(() => agentState.permissionMode);
    const mode = track(() => agentState.mode);
    const sessionAi = track(() => agentState.sessionAiId);
    toolsPermMode.value = mode === "tools" && sessionAi === id ? live : permissionModeForTools(id);
  });
  const setToolsPermission$ = $(async (mode: AgentPermissionMode) => {
    const id = selectedAi.value.aiConfig?.id;
    if (!id) return;
    setPermissionModeForTools(id, mode);
    toolsPermMode.value = mode;
    if (agentState.mode === "tools" && agentState.sessionAiId === id) await setPermissionMode$(mode);
  });

  // --- Build dynamic model options from unified AI list ---
  const dynamicModelOptions = useSignal<SelectedAiModel[]>([]);
  const currentSelectedOptionInListbox = useSignal<SelectedAiModel | undefined>(undefined);

  // Conversations: the temporal lens - every conversation is a place.
  const conversationsOpen = useSignal(false);
  const conversationsLoading = useSignal(false);

  const conversationsWarming = useSignal(false);
  const conversationItems = useSignal<ConversationListItem[]>([]);
  const lastConversation = useSignal<LastConversationPointer | null>(null);
  // A folder the resumed conversation worked in (ask before switching).
  const resumeFolderAsk = useSignal<string | null>(null);
  // A resumed conversation whose project folder is not on this computer.
  const folderElsewhere = useSignal<{ hash: string; path: string; device: string | null; project: string | null; wrong?: string } | null>(null);
  // A resume that is waiting out the records warmup (drives the hero
  // Continue line's state so the click never looks dead).
  /** Hero "Continue" line state. Set on the CLICK itself - the resume then
   *  waits on the conductor and a first transcript read, which on a slow
   *  machine can take ten seconds or more; a button that shows nothing for
   *  that long reads as broken. "warming" inside the launch records window
   *  (utils/recordsWarmup), "opening" otherwise; the poll loop below
   *  upgrades opening -> warming if reads come back empty in the window. */
  const resumeState = useSignal<"idle" | "opening" | "warming" | "arriving">("idle");
  // "arriving": the conversation is listed here and its messages are not -
  // they are on another of the person's devices (or in a locked Vault's
  // copy). What it waits for and what makes it open; the page keeps
  // checking and opens it without another click. Never a warning.
  const arrivalNote = useSignal<{ what: string; then: string; partial: boolean } | null>(null);
  // "Open what is here" on a partly arrived conversation: the resume
  // generation it was asked for.
  const openPartial = useSignal(0);
  // A long conversation opened from the words kept on this computer shows
  // its newest part: the conversation, the sequence of the first message
  // on the page, and whether earlier ones are still to show. They are put
  // above as the person goes up, and a first few by themselves.
  const earlier = useStore<{ hash: string | null; firstSeq: number; more: boolean; busy: boolean; reading: boolean; servedBy?: string }>({
    hash: null,
    reading: false,
    firstSeq: 0,
    more: false,
    busy: false,
  });
  // The drawer's line while history from another device is still on its way.
  const historyArriving = useSignal<string | null>(null);
  // A resume whose records read came back empty/failed - shown as a
  // banner, NEVER as a silently blank conversation (which reads as
  // data loss, the one message a records product must never send).
  const resumeWarning = useSignal<string | null>(null);
  // The open conversation is another device's, held here only as the
  // Vault's copy: read-only until its records arrive. Holds the device's
  // name (or id) for the line under the messages.
  const copiedFrom = useSignal<string | null>(null);
  // The title of the conversation being opened RIGHT NOW - the hero line
  // otherwise shows the last-conversation pointer's title, which is wrong
  // when resuming an older conversation from the drawer.
  const openingTitle = useSignal<string | null>(null);

  // Folder guard: opening a workspace with an AI whose model can't drive
  // agent work offers a switch - the folder still opens (workspace is
  // app-wide), and there is NEVER a silent model substitution. Auto-routing
  // AIs (score -1) pass: the router decides per turn.
  const folderGuard = useSignal<{
    offlineAuto?: boolean;
    offlineUncomfortable?: boolean;
    path: string;
    currentLabel: string;
    suggestion?: SelectedAiModel;
    /** Has a plan: the notice says how to use it. */
    planned?: boolean;
  } | null>(null);
  // Any attempt to open a project without the Build add-on funnels here -
  // one modal, one download, installs in the background.
  const installAsk = useSignal(false);
  // What the person was opening when the helper was not there yet: a
  // folder's path, or BROWSE for the folder picker. It opens by itself when
  // the helper is in place, so there is no second trip to the door.
  const BROWSE = "\u0000browse";
  const pendingProject = useSignal<string | null>(null);

  /** The copy's card asks the AI for something, as a message of its own. */
  const askInCopy$ = $((text: string) => {
    sendAgentPrompt$(text);
  });

  /** What the project brings along was turned on: a session has it from its start. */
  const withExtras$ = $(async () => {
    const folder = agentState.folderPath;
    if (folder && agentState.status !== "working") await openFolder$(folder);
  });

  const openFolderGuarded = $(async (path: string) => {
    if (!buildInstalled.value) {
      pendingProject.value = path;
      installAsk.value = true;
      return;
    }
    openFolder$(path);
    try {
      const aiModel = selectedAi.value.aiConfig?.model || "";
      const score = await invoke<number>("agent_capability", {
        model: aiModel,
      });
      // Auto modes score -1 (the router decides per turn) - but an
      // offline-only auto with nothing agentic downloaded fails on the
      // FIRST step, after the user has already typed. Warn now instead.
      if (score === -1 && (aiModel === "auto:offline" || aiModel === "auto:my-hardware")) {
        const ready = await invoke<{ capable: boolean; comfortable: boolean }>(
          "offline_agent_readiness",
        );
        if (!ready.capable) {
          folderGuard.value = {
            path,
            currentLabel: selectedAi.value.label,
            planned: lastKnownEntitled() === "yes",
            suggestion: undefined,
            offlineAuto: true,
          };
        } else if (!ready.comfortable) {
          // The defining low-spec case: an agentic model exists but only
          // fits partially - sessions crawl or time out at load.
          folderGuard.value = {
            path,
            currentLabel: selectedAi.value.label,
            planned: lastKnownEntitled() === "yes",
            suggestion: undefined,
            offlineUncomfortable: true,
          };
        }
        return;
      }
      if (score >= 0 && score < 6) {
        let suggestion: SelectedAiModel | undefined;
        for (const option of dynamicModelOptions.value) {
          if (option.id === selectedAi.value.id) continue;
          const s = await invoke<number>("agent_capability", {
            model: option.aiConfig?.model || "",
          });
          if (s >= 6) {
            suggestion = option;
            break;
          }
        }
        folderGuard.value = {
          path,
          currentLabel: selectedAi.value.label,
          planned: lastKnownEntitled() === "yes",
          suggestion,
        };
      }
    } catch {
      /* the guard is advisory - never block the folder on it */
    }
  });
  // Test aid: the UI tests open a project folder without the native picker
  // (the Build helper's path is set in storage by the test).
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    try {
      (window as any).__yoaiOpenFolder = (p: string) => openFolder$(p);
      (window as any).__yoaiCloseFolder = () => (agentState.folderPath ? closeFolder$() : Promise.resolve());
    } catch { /* no window */ }
  });

  /** Re-enter a conversation: rebuild the messages from its transcript and
   *  keep appending to the same hash. */
  /** Put the messages before the first one on the page above it, from the
   *  words kept on this computer, keeping what the person is looking at
   *  where it is. */
  const showEarlier = $(async () => {
    const hash = earlier.hash;
    if (!hash || hash !== chatState.conversationHash || !earlier.more || earlier.busy) return;
    earlier.busy = true;
    try {
      const page = await getConversationTextPage(hash, earlier.firstSeq, TEXT_PAGE);
      if (earlier.hash !== hash || chatState.conversationHash !== hash) return;
      if (page.length === 0) {
        earlier.more = false;
        return;
      }
      const container = messagesEndRef.value?.closest(".overflow-y-auto") as HTMLElement | null;
      const fromBottom = container ? container.scrollHeight - container.scrollTop : 0;
      const shown = container?.querySelectorAll('[data-testid="chat-message"]').length ?? 0;
      const first = page[0].sequence;
      chatState.messages = [...messagesFromText(page, selectedAi.value, earlier.servedBy), ...chatState.messages];
      earlier.firstSeq = first;
      earlier.more = first > 0;
      if (!container) return;
      // The new messages are drawn above over several frames. The view is
      // held at the same distance from the end through all of them, at
      // once and not animated: nothing moves under the person. It stops
      // holding when they are all on the page and the height has settled,
      // or the person scrolls.
      const wanted = shown + page.length;
      let settled = 0;
      let held = -1;
      for (let frame = 0; frame < 90 && settled < 4; frame++) {
        await new Promise((r) => requestAnimationFrame(() => r(null)));
        if (earlier.hash !== hash) return;
        // Moved by the person since it was last held: theirs to keep.
        if (held >= 0 && Math.abs(container.scrollTop - held) > 2) break;
        const to = container.scrollHeight - fromBottom;
        if (Math.abs(container.scrollTop - to) > 1) {
          moveList(container, to);
          settled = 0;
        } else if (container.querySelectorAll('[data-testid="chat-message"]').length >= wanted) {
          settled++;
        }
        held = container.scrollTop;
      }
    } finally {
      earlier.busy = false;
    }
  });

  // Earlier messages of a long conversation: a first few by themselves once
  // it has opened, and the rest as the person nears the top of what is here.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track, cleanup }) => {
    const hash = track(() => earlier.hash);
    // Also when earlier messages become ready to show (a first read ending).
    track(() => earlier.more);
    if (!hash) return;
    // Heard on the document as the list's own scroll passes down to it:
    // the list may not be on the page yet when the conversation opens.
    const near = () => {
      const container = messagesEndRef.value?.closest(".overflow-y-auto") as HTMLElement | null;
      if (container && container.scrollTop < 1500) void showEarlier();
    };
    document.addEventListener("scroll", near, { capture: true, passive: true });
    // By themselves, up to a few screens of them: more than that on the
    // page costs the page its speed, and is one scroll away.
    const filling = setInterval(() => {
      if (earlier.hash !== hash || !earlier.more || chatState.messages.length >= TEXT_PAGE * 3) {
        clearInterval(filling);
        return;
      }
      if (!chatState.isLoading) void showEarlier();
    }, 1200);
    cleanup(() => {
      document.removeEventListener("scroll", near, { capture: true });
      clearInterval(filling);
    });
  });

  /** Unconditional instant jump to the newest message - for OPENING a
   *  conversation, where "continue where I left off" lives at the bottom.
   *  Fires once per open, before the user starts reading, so it does not
   *  conflict with the deliberate-scroll rule (never yank a reader); the
   *  guarded follow below owns the viewport from then on. Two passes: one
   *  after render, one after late layout (thumbnails, code blocks). */
  const jumpToLatest = $(() => {
    // "auto" (non-animated) - the newer "instant" enum THROWS a TypeError on
    // webviews that predate it, silently killing the jump. Retry until the
    // end sentinel exists and the container has actually reached the bottom
    // (a long thread renders in waves on modest hardware), capped at ~2.5s.
    let tries = 0;
    const jump = () => {
      tries++;
      const end = messagesEndRef.value;
      if (end) {
        const container = end.closest(".overflow-y-auto") as HTMLElement | null;
        // The list itself is moved: `scrollIntoView` also moves what the
        // list sits in, and the top of the chat slides under the header.
        if (container) moveList(container, container.scrollHeight);
        const atBottom =
          !container ||
          container.scrollHeight - container.scrollTop - container.clientHeight < 40;
        if (atBottom && tries > 3) return; // settled across two passes
      }
      if (tries < 34) setTimeout(jump, 150);
    };
    setTimeout(jump, 0);
  });

  // A message sent while a reply was streaming (see handleSubmit).
  const queuedMessage = useSignal<string | null>(null);

  // A project's context: how full the session's own count says it is (the
  // ring under the composer), and whether the session compacts by itself.
  const projectContext = useSignal<ProjectContext | null>(null);
  const autoCompact = useSignal(true);
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track, cleanup }) => {
    const folder = track(() => agentState.folderPath);
    const mode = track(() => agentState.mode);
    // Read again when a turn starts and when it ends.
    const status = track(() => agentState.status);
    autoCompact.value = autoCompactOn();
    if (!folder || mode !== "project") {
      projectContext.value = null;
      return;
    }
    let stopped = false;
    const read = async () => {
      const c = await invoke<ProjectContext | null>("agent_context_info").catch(() => null);
      // An answer for a project that has since been closed is not shown.
      if (!stopped && agentState.folderPath === folder) projectContext.value = c ?? projectContext.value;
    };
    void read();
    // While it works the context grows with every step.
    const again = status === "working" ? setInterval(read, 6000) : null;
    cleanup(() => {
      stopped = true;
      if (again) clearInterval(again);
    });
  });
  const setAutoCompact$ = $((on: boolean) => {
    setAutoCompact(on);
    autoCompact.value = on;
  });
  // Through the same path as anything typed: it waits for a reply that is
  // still being written, then goes to the program as its own command.
  const compactNow$ = $(() => {
    queuedMessage.value = COMPACT_COMMAND;
  });
  // The key ask was answered for the session message about to be sent
  // again: it is not asked a second time.
  const sessionKeyAnswered = useSignal(false);

  const resumeGeneration = useSignal(0);
  const resumeConversation = $(
    async (target: { hash: string; agentKey: string; aiId?: string; title?: string; seq?: number; source?: string | null }) => {
      const who = `${target.agentKey.slice(0, 8)}../${target.hash.slice(0, 12)}..`;
      // A reply still running here stays at the app root (utils/turns.ts):
      // the reset below lets go of it, it finishes and records on its own.
      // A click while an earlier open is still reading (a slow records read
      // can take a minute) SUPERSEDES it - a second click must never be a
      // dead click. The older open checks its generation before applying.
      queuedMessage.value = null; // it belonged to the conversation being left
      const gen = ++resumeGeneration.value;
      const t0 = Date.now();
      // Visible state FIRST - everything below can take seconds.
      openingTitle.value = target.title ?? null;
      resumeState.value = emptyMayBeWarmup() ? "warming" : "opening";
      conversationsOpen.value = false;
      let loaded: Awaited<ReturnType<typeof loadConversationMessages>>;
      let stoppedWaiting = false;
      let ai = selectedAi.value;
      const turnHere = allTurns().find((x) => x.conversationHash === target.hash) ?? null;
      try {
        // Match the AI by agent key first (robust), then by id.
        ai =
          dynamicModelOptions.value.find(
            (o) => o.aiConfig?.agentPubKey === target.agentKey,
          ) ??
          dynamicModelOptions.value.find((o) => o.id === target.aiId) ??
          selectedAi.value;
        selectedAi.value = ai;
        uiLog(`resume ${who}: its AI is matched by ${
          ai.aiConfig?.agentPubKey === target.agentKey ? "agent key" : ai.id === target.aiId ? "AI id" : "current AI"
        }`);
        // AWAITED: resetChat is a lazy closure. Unawaited, its first call
        // after launch loads its chunk while the transcript read (tens of
        // ms) completes - the reset then lands AFTER the messages and wipes
        // them (Windows beta.1, 09-11: "2 messages in 17 ms", blank chat;
        // the next click, chunk cached, opened fine).
        await resetChat();
        copiedFrom.value = null;
        earlier.hash = null;
        earlier.reading = false;
        // A reply of this conversation still running at the root (or done
        // moments ago): show it NOW - setting the hash makes `attached`
        // render it - and read the records behind it. A records read while
        // the engine streams can take a minute (10-14: "Opening" for 70 s
        // with the answer sitting at the root the whole time).
        if (turnHere) {
          chatState.conversationHash = target.hash;
          chatState.cacheKey = target.hash;
          resumeState.value = "idle";
          openingTitle.value = null;
          uiLog(`resume ${who}: a reply is ${isLive(turnHere) ? "running" : "just done"} here - shown at once, records read behind it`);
          // No jump: the reply's bubble anchors its question to the top (the
          // same resting position as a send); a jump to the end lands on
          // the bubble's reserved space instead.
        }
        // A resume fired right after launch (the Memory-page handoff or the
        // hero Continue line) can outrun the conductor - reads would come
        // back empty and the conversation would look blank or unanswered.
        await waitForHolochainReady();
        // "Up" is not "warm": inside the launch grace window a read can
        // SUCCEED empty while the cell loads its records. Bailing silently
        // there made "Continue" a dead click - poll through the window with
        // a visible state instead (utils/recordsWarmup).
        // An imported conversation of many messages opens from the words
        // this computer keeps of it (it has nothing else: no sources, no
        // steps): its newest part at once, in place of a read of every
        // record, which takes minutes at that length.
        const imported = !!target.source?.startsWith("import:");
        const servedBy = imported ? "imported" : undefined;
        const kept = imported && !turnHere ? await getConversationText(target.hash) : null;
        if (kept && kept.whole && kept.held >= LONG_FROM_TEXT) {
          loaded = await loadConversationFromText(target.hash, ai, kept, servedBy, target.seq);
          uiLog(`resume ${who}: a long conversation, opened from the ${kept.held.toLocaleString()} messages kept here`);
        } else {
          loaded = await loadConversationMessages(target.agentKey, target.hash, ai, target.source);
        }
        // Nothing yet, and the records may still be loading (just after the
        // app starts), or the read ran out of time on a computer that is
        // busy: it is asked again, where the person can see it is still
        // opening, until it answers, they start something else, or ten
        // minutes pass. A read that was refused for the conversation's
        // length is not asked again: it opens from the kept words, below.
        const openingSince = Date.now();
        const ranOutOfTime = () => !!loaded.failed && !loaded.tooLong && Date.now() - openingSince < 600_000;
        const startedElse = () => chatState.messages.length > 0 || chatState.isLoading;
        while (
          loaded.messages.length === 0 && !loaded.tooLong && !loaded.copiedFrom && !turnHere &&
          (loaded.failed ? ranOutOfTime() : emptyMayBeWarmup()) &&
          resumeGeneration.value === gen && !startedElse()
        ) {
          resumeState.value = "warming";
          await new Promise((r) => setTimeout(r, WARMUP_POLL_MS));
          loaded = await loadConversationMessages(target.agentKey, target.hash, ai, target.source);
        }
        // Too long to read whole, and its words are not all kept here yet:
        // they are read now, a part at a time, where the person can see how
        // far it has got, and the conversation opens when they are in.
        if (loaded.tooLong && !turnHere) {
          const listed = loaded.tooLong;
          uiLog(`resume ${who}: ${listed.toLocaleString()} messages, too long to read whole - reading its words to this computer`);
          let filled: Awaited<ReturnType<typeof fillConversationText>> | undefined;
          // All of it kept here already: it opens now, and the read that
          // looks for anything newer goes on behind it.
          const have = await getConversationText(target.hash);
          const superseded = () => resumeGeneration.value !== gen || chatState.messages.length > 0 || chatState.isLoading;
          let newestFirst = false;
          if (have && have.whole && have.held >= listed) {
            filled = have;
            void fillConversationText(target.agentKey, target.hash);
          } else {
            // Not kept here yet. The records give a conversation oldest
            // first, so its newest messages are found on their own and it
            // opens on them; the rest is read behind, and earlier messages
            // can be shown once it is in.
            arrivalNote.value = { what: "Opening a long conversation…", then: `${listed.toLocaleString()} messages. Its newest ones come first.`, partial: false };
            resumeState.value = "arriving";
            const newest = await getConversationNewest(target.agentKey, target.hash);
            const read = fillConversationText(target.agentKey, target.hash);
            if (newest.length > 0 && !superseded()) {
              newestFirst = true;
              uiLog(`resume ${who}: opened on its newest ${newest.length} messages; the rest is being read`);
              loaded = {
                messages: messagesFromText(newest, ai, servedBy),
                nextSequence: newest[newest.length - 1].sequence + 1,
                fromText: { firstSeq: newest[0].sequence, more: false },
                earlierComing: read,
              };
            } else {
              void read.then((f) => { filled = f; });
            }
          }
          while (!newestFirst && filled === undefined && !superseded()) {
            const now = await getConversationText(target.hash);
            arrivalNote.value = {
              what: "Opening a long conversation…",
              then: `${(now?.held ?? 0).toLocaleString()} of ${(now?.listed || listed).toLocaleString()} messages read. It opens here by itself.`,
              partial: false,
            };
            resumeState.value = "arriving";
            await new Promise((r) => setTimeout(r, 1500));
          }
          if (!newestFirst && filled && !superseded()) {
            loaded = await loadConversationFromText(target.hash, ai, filled, servedBy, target.seq);
          }
        }
        // Not all of it is on this computer: its messages (all, or the
        // rest) are on another of the person's devices and arrive by
        // themselves, or it is the Vault's copy and the Vault is locked.
        // Wait where the person can see why, and open it when it is whole.
        // Starting anything else ends the wait; "Open what is here" opens
        // the part that has arrived.
        const movedOn = () => resumeGeneration.value !== gen || chatState.messages.length > 0 || chatState.isLoading;
        const waitingSince = Date.now();
        let waited = false;
        while (!turnHere && !movedOn() && openPartial.value !== gen && Date.now() - waitingSince < ARRIVAL_MAX_MS) {
          // A read that failed says nothing about where the messages are:
          // the plain "taking longer than usual" line below, never a wait
          // for another computer.
          if (loaded.failed || loaded.fromText) break;
          let note: { what: string; then: string; partial: boolean } | null = null;
          const none = loaded.messages.length === 0;
          if (loaded.copiedFrom) {
            let locked = false;
            if (none) {
              try {
                locked = await invoke<boolean>("vault_is_locked");
              } catch { /* no Vault: the plain message below */ }
            }
            if (locked) {
              note = (await invoke<string>("vault_lock_kind").catch(() => "locked")) === "stopped"
                ? { what: "Syncing is stopped on this computer", then: "Unlock Flowsta Vault to start it again. This conversation opens here by itself then.", partial: false }
                : { what: "Unlock Flowsta Vault on this computer to open this conversation", then: "It opens here by itself once the Vault is unlocked.", partial: false };
            }
          } else {
            const arrival = await getConversationArrival(target.agentKey, target.hash);
            // None of it is here and the Vault holds the other device's
            // copy: read that (read-only, as a conversation listed from the
            // copy alone opens) instead of waiting for the records.
            if (none && arrival.copy_label && arrival.copy_device) {
              const copy = await loadConversationMessages(target.agentKey, arrival.copy_label, ai, `copy:${arrival.copy_device}`);
              if (copy.messages.length > 0 || waited === false) {
                uiLog(`resume ${who}: its records are not here yet; the Vault's copy has ${copy.messages.length} message(s)`);
              }
              if (copy.messages.length > 0) {
                loaded = copy;
                break;
              }
              // An empty copy: a locked Vault says so on the next look.
              if (copy.copiedFrom) {
                let locked = false;
                try {
                  locked = await invoke<boolean>("vault_is_locked");
                } catch { /* no Vault */ }
                if (locked) {
                  note = (await invoke<string>("vault_lock_kind").catch(() => "locked")) === "stopped"
                ? { what: "Syncing is stopped on this computer", then: "Unlock Flowsta Vault to start it again. This conversation opens here by itself then.", partial: false }
                : { what: "Unlock Flowsta Vault on this computer to open this conversation", then: "It opens here by itself once the Vault is unlocked.", partial: false };
                }
              }
            }
            const from = arrival.device ?? "your other computer";
            const gone = Date.now() - waitingSince > ARRIVAL_GONE_HINT_MS;
            if (note) {
              // the locked Vault, above
            } else if (none && (arrival.listed > 0 || arrival.elsewhere)) {
              note = {
                what: `Getting this conversation from ${from}…`,
                then: gone
                  ? "No longer have that computer? Settings › Devices can restore its conversations here."
                  : "It opens here by itself when it arrives. Both computers need to be on.",
                partial: false,
              };
            } else if (!none && arrival.not_here > 0) {
              note = {
                what: `Getting the rest of this conversation from ${from}…`,
                then: `${arrival.not_here.toLocaleString()} message${arrival.not_here === 1 ? "" : "s"} still to arrive. It opens here by itself when it is whole.`,
                partial: true,
              };
            }
          }
          if (!note) break;
          if (!waited) uiLog(`resume ${who}: waiting - ${note.partial ? "part of it is here" : "nothing of it is here yet"}`);
          waited = true;
          arrivalNote.value = note;
          resumeState.value = "arriving";
          // A whole read each look: slower for a part that is already here.
          const until = Date.now() + (note.partial ? ARRIVAL_POLL_PARTIAL_MS : ARRIVAL_POLL_MS);
          while (Date.now() < until && !movedOn() && openPartial.value !== gen) {
            await new Promise((r) => setTimeout(r, 500));
          }
          if (movedOn() || openPartial.value === gen) break;
          loaded = await loadConversationMessages(target.agentKey, target.hash, ai, target.source);
        }
        if (waited && resumeGeneration.value === gen && (chatState.messages.length > 0 || chatState.isLoading)) {
          // The person started something else while it waited.
          stoppedWaiting = true;
        }
        if (loaded.copiedFrom && resumeGeneration.value === gen) {
          // The device's name, as the last sync round recorded it.
          let name = "another of your devices";
          try {
            const st = await invoke<{ devices: { id: string; name: string | null }[] } | null>("config_sync_status");
            name = st?.devices.find((d) => d.id === loaded.copiedFrom)?.name || name;
          } catch { /* keep the generic name */ }
          copiedFrom.value = name;
        }
      } finally {
        if (resumeGeneration.value === gen) {
          resumeState.value = "idle";
          openingTitle.value = null;
          arrivalNote.value = null;
        }
      }
      if (resumeGeneration.value !== gen) {
        uiLog(`resume ${who}: superseded by a newer click after ${Date.now() - t0} ms`);
        return; // superseded by a newer click
      }
      if (stoppedWaiting) {
        uiLog(`resume ${who}: the person started something else while it waited, after ${Date.now() - t0} ms`);
        return;
      }
      const { messages, nextSequence, folderPath } = loaded;
      if (resumeGeneration.value !== gen) {
        uiLog(`resume ${who}: superseded before writing the page, after ${Date.now() - t0} ms`);
        return;
      }
      uiLog(
        `resume ${who}: ${messages.length} messages in ${Date.now() - t0} ms${messages.length === 0 ? " - banner shown, chat left empty" : ""}`,
        messages.length === 0 ? "warn" : "info",
      );
      if (messages.length > 0) noteRecordsSeen();
      if (messages.length === 0 && turnHere) {
        // Nothing recorded yet, the reply here is the conversation so far.
      } else if (messages.length === 0 && loaded.copiedFrom) {
        resumeWarning.value = `Couldn't read the copy from ${copiedFrom.value ?? "your other device"} just now. Try again in a moment.`;
      } else if (messages.length === 0) {
        // A device that has not joined the identity's network yet cannot
        // read another device's conversation (neither its records nor the
        // Vault's copy, which is under the identity's key): say THAT, and
        // where the join is - not "didn't answer" (Linux, 2026-10-16).
        let joinWaiting = false;
        try {
          const st = await invoke<{ state: string }>("vault_escrow_sync");
          joinWaiting = st.state === "island_pending" || st.state === "island_deferred";
        } catch { /* no Vault: the plain message */ }
        resumeWarning.value = joinWaiting
          ? "This device hasn't joined your other devices yet, so their conversations can't open here. Restart Your Own AI to join them."
          : "This is taking longer than usual to open. Nothing is lost. Try again in a moment.";
        return;
      }
      resumeWarning.value = null;
      if (turnHere) {
        // The turn's messages may already be on the page (folded in when it
        // ended while the records were read). Keep them unless the records
        // hold the same text; the web-off notice rides along either way -
        // it is not in the record (10-14: the notice was lost on return).
        const base = withoutUnansweredPlaceholder(messages);
        const folded = chatState.messages.filter((m) => m.id === turnHere.user.id || m.id === turnHere.assistant.id);
        for (const m of folded) {
          const i = base.findIndex((b) => b.id === m.id || (b.role === m.role && b.content === m.content));
          if (i === -1) base.push(m);
          else {
            // The records' copy wins, but what only the turn knows rides
            // along: the web-off flag, and provenance the record may not
            // carry yet (10-15: a reopen right after the reply showed no
            // Sources for a page it had read).
            const r = base[i];
            base[i] = {
              ...r,
              needsWeb: r.needsWeb ?? m.needsWeb,
              liveOffer: r.liveOffer ?? m.liveOffer,
              sources: r.sources?.length ? r.sources : m.sources,
              webNote: r.webNote ?? m.webNote,
              library: r.library?.length ? r.library : m.library,
            };
          }
        }
        chatState.messages = base;
      } else {
        chatState.messages = messages;
      }
      chatState.conversationHash = target.hash;
      chatState.cacheKey = target.hash;
      chatState.messageSequence = nextSequence;
      earlier.hash = loaded.fromText ? target.hash : null;
      earlier.firstSeq = loaded.fromText?.firstSeq ?? 0;
      earlier.more = !!loaded.fromText?.more;
      earlier.busy = false;
      earlier.servedBy = target.source?.startsWith("import:") ? "imported" : undefined;
      // Opened on its newest messages while the rest was still being read:
      // the earlier ones can be shown from the moment it is all here.
      earlier.reading = !!loaded.earlierComing;
      void loaded.earlierComing?.then((all) => {
        if (earlier.hash !== target.hash) return;
        earlier.reading = false;
        if (all?.whole && chatState.conversationHash === target.hash) {
          earlier.more = earlier.firstSeq > 0;
        }
      });
      // Land on the last message - it's where continuing happens; a search
      // hit lands on the message it found instead.
      // The view's one rule (utils/viewFollow) holds it from here: on the
      // conversation's end, through whatever changes the height afterward
      // (pictures, a project opening). A search hit is the exception: the
      // view is left on the message that was found.
      if (typeof target.seq === "number") {
        const seq = target.seq;
        window.dispatchEvent(new CustomEvent("yoai-view-leave"));
        setTimeout(() => {
          const el = document.querySelector(`[data-seq="${seq}"]`);
          window.dispatchEvent(new CustomEvent(el ? "yoai-view-leave" : "yoai-view-follow"));
          const list = el?.closest(".overflow-y-auto") as HTMLElement | null;
          if (el && list) {
            // The found message in the middle of the page, by moving the
            // list itself.
            const box = el.getBoundingClientRect();
            const page = list.getBoundingClientRect();
            moveList(list, Math.max(0, list.scrollTop + box.top - page.top - (list.clientHeight - box.height) / 2));
          } else jumpToLatest();
        }, 150);
      } else if (!turnHere) {
        jumpToLatest();
        window.dispatchEvent(new CustomEvent("yoai-view-follow"));
      }
      const firstUser = messages.find((m) => m.role === "user");
      rememberLastConversation({
        hash: target.hash,
        agentKey: target.agentKey,
        aiId: ai.id,
        title: firstUser?.content.slice(0, 80) ?? "Conversation",
      });
      // Worked in a folder? Its project is opened with it. The transcript's
      // own record wins; the client map covers conversations from before
      // the transcript carried it.
      // A folder the person chose for it on THIS computer comes first: the
      // record names the path on the computer that wrote it, which may be
      // another of theirs.
      const here = async (p?: string) => !!p && (await invoke<boolean>("path_is_dir", { path: p }).catch(() => false));
      const chosenHere = getConversationFolder(target.hash);
      let folder = (await here(chosenHere)) ? chosenHere : (folderPath ?? chosenHere);
      // No folder of its own on this computer (an imported session, or a
      // conversation from another of the person's computers): the folder
      // of its project here, when there is one.
      if (!(await here(folder))) {
        const found = await invoke<string | null>("conversation_project_folder", {
          agentKey: target.agentKey,
          conversationHash: target.hash,
          knownFolders: readRecentFolders(),
        }).catch(() => null);
        if (found) folder = found;
      }
      // The same project, but this conversation works in a copy of its own
      // (or in the project itself, after one that works in a copy).
      const copy = folder && folder === agentState.folderPath ? await copyPlace(folder, target.hash, "opening").then((p) => p.copy, () => null) : null;
      const elsewhere = folder !== agentState.folderPath || copy?.id !== agentState.copy?.id;
      if (folder && !folder.includes("tool-sessions") && elsewhere && resumeGeneration.value === gen) {
        if (await here(folder)) {
          // Opening a conversation is the person saying which project they
          // want: it opens at once. The one time it asks first is while
          // the project that is open still has work running, so that work
          // is never cut off under them. Without the add-on that runs
          // projects, the conversation is simply read.
          if (!buildInstalled.value) {
            uiLog(`resume ${who}: its project is here; the project add-on is not installed, so it is read`);
          } else if (agentState.folderPath && liveAgentTurn()) {
            resumeFolderAsk.value = folder;
          } else {
            uiLog(`resume ${who}: opening its project`);
            await openFolder$(folder);
            // The page is laid out again with the project open: the
            // conversation stays on its end (a search hit stays on the hit).
            if (typeof target.seq !== "number" && resumeGeneration.value === gen) {
              window.dispatchEvent(new CustomEvent("yoai-view-follow"));
            }
          }
        } else if (!readsWithoutFolder(target.hash)) {
          // Its folder is not on this computer: say where it is and let the
          // person point at it here, or read without it. Never made, never
          // an error.
          const arrival = await getConversationArrival(target.agentKey, target.hash);
          uiLog(`resume ${who}: its project folder is not on this computer`);
          folderElsewhere.value = { hash: target.hash, path: folder, device: arrival.device, project: await conversationProject(target.agentKey, target.hash) };
        }
      }
    },
  );

  // Coming back to the chat while a reply of this AI is still running at the
  // root (or finished moments ago): open that conversation - the person
  // left it mid-answer and expects to land back in it, not on the start view.
  // Once, when the page comes up with its AI known - never again on a turn
  // update: after "New chat" the page is deliberately empty while the reply
  // runs on at the root, and must not be pulled back into it.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const aiId = track(() => selectedAi.value.id);
    const turns = allTurns();
    if (chatState.conversationHash || chatState.messages.length > 0 || chatState.isLoading) return;
    if (resumeState.value !== "idle") return;
    if (aiId === "__placeholder__") return;
    // "Open" on a tray row from another page lands here.
    const asked = takePendingOpen();
    const t = asked?.conversationHash
      ? asked
      // A reply still running, or one that finished while the person was
      // away (never one they watched finish and then left: that is New, and
      // coming back to the page must not reopen it - 10-22).
      : turns.find((x) => x.aiId === aiId && x.conversationHash && (isLive(x) || (!x.seen && (x.endedAt ?? 0) > Date.now() - 60_000)));
    void import("../../utils/uiLog").then(({ uiLog }) => uiLog(`[turns] chat mounted for ${aiId.slice(0, 12)}: ${turns.length} turn(s) at the root${t ? `, opening ${t.conversationHash!.slice(0, 12)}` : ""}`));
    if (!t) return;
    resumeConversation({ hash: t.conversationHash!, agentKey: t.agentKey, aiId: t.aiId, title: t.question });
  });

  // "Open" on a tray row while this page is up: switch to that conversation.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    const onOpen = (ev: Event) => {
      const t = (ev as CustomEvent<Turn>).detail;
      if (!t?.conversationHash) return;
      takePendingOpen();
      if (chatState.conversationHash === t.conversationHash) return;
      void resumeConversation({ hash: t.conversationHash, agentKey: t.agentKey, aiId: t.aiId, title: t.question });
    };
    window.addEventListener(TURN_OPEN_EVENT, onOpen);
    cleanup(() => window.removeEventListener(TURN_OPEN_EVENT, onOpen));
  });
  // The tray hides the row of the conversation on screen.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track, cleanup }) => {
    const hash = track(() => chatState.conversationHash);
    uiLog(`[turns] page conversation -> ${hash?.slice(0, 12) ?? "none"}`);
    noteOpenConversation(hash);
    cleanup(() => noteOpenConversation(null));
  });

  const openConversations = $(async () => {
    conversationsOpen.value = true;
    // Cached-first: the last-known-good list opens instantly (local
    // encrypted files, no conductor involved), then the live read
    // refreshes it below. A big AI whose live read is struggling still
    // shows its history this way.
    const cached = await listAllConversationsCached(dynamicModelOptions.value);
    if (cached.length > 0) {
      conversationItems.value = cached;
      conversationsLoading.value = false;
      conversationsWarming.value = false;
    } else {
      // Inside the launch grace window the drawer opens straight into the
      // warmup state - one message for one wait, not "Loading" flipping to
      // "warming" a moment later. Past the window it is a plain load.
      conversationsWarming.value = emptyMayBeWarmup();
      conversationsLoading.value = !conversationsWarming.value;
    }
    try {
      // Right after app launch the conductor is still starting and reads
      // come back empty - hold the spinner until it's actually up, so the
      // drawer never shows "nothing yet" about records that exist.
      await waitForHolochainReady();
      // "Up" is not "warm": the cell answers EMPTY until its records have
      // loaded from disk. Inside the launch grace window an empty list is
      // "not yet" - keep polling and say so (utils/recordsWarmup).
      for (;;) {
        const items = await listAllConversations(dynamicModelOptions.value);
        if (items.length > 0) noteRecordsSeen();
        // A live result never DOWNGRADES what the user is looking at:
        // merge per AI - an AI whose live read failed (timed out -> no
        // rows) keeps its cached rows instead of vanishing.
        if (items.length > 0 && conversationItems.value.length > 0) {
          const liveAis = new Set(items.map((i) => i.aiId));
          const kept = conversationItems.value.filter((i) => !liveAis.has(i.aiId));
          const merged = [...items, ...kept];
          merged.sort((a, b) => lastActiveAt(b.conversation) - lastActiveAt(a.conversation));
          conversationItems.value = merged;
        } else if (items.length > 0 || conversationItems.value.length === 0) {
          conversationItems.value = items;
        }
        if (items.length === 0 && emptyMayBeWarmup() && conversationsOpen.value) {
          conversationsWarming.value = true;
          conversationsLoading.value = false;
          await new Promise((r) => setTimeout(r, WARMUP_POLL_MS));
          continue;
        }
        break;
      }
      // History from another of the person's devices still on its way: one
      // line in the drawer, so a conversation that is not ready has a reason.
      const arrival = await getHistoryArrival();
      historyArriving.value =
        arrival.not_here > 0
          ? `Receiving your history from ${arrival.device ?? "your other computer"}. ${arrival.not_here.toLocaleString()} conversation${arrival.not_here === 1 ? "" : "s"} still to arrive.`
          : null;
    } finally {
      conversationsLoading.value = false;
      conversationsWarming.value = false;
    }
  });

  // A copy says "read-only until it arrives", so it must change when it
  // does. The drawer reads its list once when it opens; while it stays open
  // and lists another device's copy, read again every COPY_RECHECK_MS and
  // the item becomes this device's own the moment its records are here.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track, cleanup }) => {
    const open = track(() => conversationsOpen.value);
    const hasCopy = track(() => conversationItems.value.some((i) => i.conversation.source?.startsWith("copy:")));
    if (!open || !hasCopy) return;
    let busy = false;
    const timer = setInterval(async () => {
      if (busy || !conversationsOpen.value) return;
      busy = true;
      try {
        const items = await listAllConversations(dynamicModelOptions.value);
        if (items.length === 0 || !conversationsOpen.value) return;
        // The same per-AI merge as the open: an AI whose read failed keeps its rows.
        const liveAis = new Set(items.map((i) => i.aiId));
        const kept = conversationItems.value.filter((i) => !liveAis.has(i.aiId));
        const merged = [...items, ...kept];
        merged.sort((a, b) => lastActiveAt(b.conversation) - lastActiveAt(a.conversation));
        conversationItems.value = merged;
      } finally {
        busy = false;
      }
    }, COPY_RECHECK_MS);
    cleanup(() => clearInterval(timer));
  });

  // The same for a copy that is OPEN read-only: once this device's own
  // records hold it (an own conversation whose hash the copy's label
  // starts), open that one - the person can type again, no reopen needed.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track, cleanup }) => {
    const from = track(() => copiedFrom.value);
    const hash = track(() => chatState.conversationHash);
    if (!from || !hash || !hash.startsWith("conv-")) return;
    const prefix = hash.slice("conv-".length);
    let busy = false;
    const timer = setInterval(async () => {
      // The drawer refreshes itself while open; switching under it would close it.
      if (busy || !copiedFrom.value || chatState.conversationHash !== hash || conversationsOpen.value) return;
      const ai = selectedAi.value;
      const agentKey = ai.aiConfig?.agentPubKey;
      if (!agentKey) return;
      busy = true;
      try {
        const list = await getConversations(agentKey, undefined, "copy arrival");
        const own = list.find((c) => !c.source?.startsWith("copy:") && c.hash.startsWith(prefix));
        if (own && copiedFrom.value && chatState.conversationHash === hash && !conversationsOpen.value) {
          uiLog(`copy ${hash.slice(0, 16)}..: its records arrived as ${own.hash.slice(0, 12)}.. - opening them`);
          await resumeConversation({ hash: own.hash, agentKey: own.agent_key, aiId: ai.id, title: own.title ?? undefined, source: own.source });
        }
      } finally {
        busy = false;
      }
    }, COPY_RECHECK_MS);
    cleanup(() => clearInterval(timer));
  });

  // Last-conversation pointer: written whenever a chat-path conversation
  // starts (the agent path writes its own), read for the hero line. Also
  // honor a resume handoff from the Memory page (sessionStorage - query
  // params are unreliable in the packaged app).
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const hash = track(() => chatState.conversationHash);
    await initConversationNotes();
    lastConversation.value = readLastConversation();
    if (hash) {
      const firstUser = chatState.messages.find((m) => m.role === "user");
      const agentKey = selectedAi.value.aiConfig?.agentPubKey;
      if (agentKey) {
        rememberLastConversation({
          hash,
          agentKey,
          aiId: selectedAi.value.id,
          title: firstUser?.content.slice(0, 80) ?? "Conversation",
        });
        lastConversation.value = readLastConversation();
      }
    }
  });

  // Keyboard: Ctrl+O (Cmd+O on a Mac) flips Simple | Detailed for the
  // surface in use; Esc stops a running turn. Neither fires while typing
  // in a field, except Esc, which a person expects to work anywhere.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    const onKey = (ev: KeyboardEvent) => {
      const inField =
        ev.target instanceof HTMLElement &&
        (ev.target.tagName === "INPUT" || ev.target.tagName === "TEXTAREA" || ev.target.isContentEditable);
      if ((ev.ctrlKey || ev.metaKey) && !ev.shiftKey && !ev.altKey && ev.key.toLowerCase() === "o") {
        if (inField && ev.target instanceof HTMLTextAreaElement) {
          /* the composer: still ours - nothing else uses Ctrl+O in the app */
        }
        ev.preventDefault();
        if (agentState.mode !== "tools") toggleAgentView("project");
        return;
      }
      if (ev.key === "Escape" && chatState.isLoading) {
        ev.preventDefault();
        void cancelTurn$();
      }
    };
    window.addEventListener("keydown", onKey);
    cleanup(() => window.removeEventListener("keydown", onKey));
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    // A conversation chosen in the project's menu while this page is open.
    const onResume = (e: Event) => {
      const target = (e as CustomEvent).detail as { hash?: string; agentKey?: string; title?: string } | undefined;
      if (target?.hash && target?.agentKey) void resumeConversation({ hash: target.hash, agentKey: target.agentKey, title: target.title });
    };
    window.addEventListener(RESUME_EVENT, onResume);
    cleanup(() => window.removeEventListener(RESUME_EVENT, onResume));
    try {
      if (sessionStorage.getItem("open-conversations")) {
        sessionStorage.removeItem("open-conversations");
        setTimeout(() => openConversations(), 300);
      }
      const pendingFolder = sessionStorage.getItem("pending-open-folder");
      if (pendingFolder) {
        sessionStorage.removeItem("pending-open-folder");
        setTimeout(() => openFolderGuarded(pendingFolder), 300);
      }
      // Words handed over to be sent by the person: they wait in the box.
      const ready = sessionStorage.getItem("chat-words-ready");
      if (ready) {
        sessionStorage.removeItem("chat-words-ready");
        input.value = ready;
      }
      const raw = sessionStorage.getItem("resume-conversation");
      if (raw) {
        sessionStorage.removeItem("resume-conversation");
        const target = JSON.parse(raw);
        if (target?.hash && target?.agentKey) {
          // Model options hydrate async - give them a beat.
          setTimeout(() => resumeConversation(target), 400);
        }
      }
    } catch {
      /* no handoff */
    }
  });

  // Auto-resume a message that was waiting on a vision-model download, once the
  // app-level manager reports it finished for this AI (fires on completion or when
  // returning to this chat). consumeReady$ no-ops if it's for a different AI.
  // A turn parked because the model's context could not hold it, after
  // the app made room: resend it once. (useChat cannot call itself - a
  // QRL that captures its own binding breaks the build.)
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const err = track(() => chatState.error);
    if (!err) return;
    let code = "";
    try {
      code = JSON.parse(err)?.code ?? "";
    } catch {
      return;
    }
    if (code !== "context_grown") return;
    const t = chatState.pendingTurn;
    chatState.pendingTurn = null;
    chatState.error = null;
    if (t) await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images);
  });

  // First model still downloading (the welcome wizard let the user in
  // early): the message field carries the progress, a held question's
  // bubble counts along, and when the model lands the question is sent
  // for real - or, with nothing held, a one-line "ready" appears.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    const { listen } = await import("@tauri-apps/api/event");
    const sync = () => {
      const f = firstModelInFlight();
      firstModelPlaceholder.value = f ? firstModelWaitingPlaceholder(f.label, null) : null;
    };
    sync();
    window.addEventListener(FIRST_MODEL_CHANGED, sync);
    const unProgress = await listen<{ filename: string; percent: number }>(
      "model-download-progress",
      (e) => {
        const f = firstModelInFlight();
        if (!f || e.payload.filename !== f.filename) return;
        firstModelPlaceholder.value = firstModelWaitingPlaceholder(f.label, e.payload.percent);
        const w = chatState.firstModelWait;
        if (w) {
          chatState.messages = chatState.messages.map((m) =>
            m.id === w.assistantId
              ? { ...m, statusText: `${f.label} is on its way - ${e.payload.percent}% - I'll answer the moment it lands.` }
              : m
          );
        }
      }
    );
    const onReady = async (ev: Event) => {
      const d = (ev as CustomEvent).detail as { filename: string; label: string };
      firstModelPlaceholder.value = null;
      // The AIs now carry the model - refresh the selected AI's config so
      // the resend (or the next question) routes to it.
      const fresh = aiDataState.userDefinedAis.find((a) => a.id === selectedAi.value.id);
      if (fresh) selectedAi.value = { ...selectedAi.value, aiConfig: fresh };
      const w = chatState.firstModelWait;
      const t = chatState.pendingTurn;
      const held = heldTurn();
      chatState.firstModelWait = null;
      chatState.pendingTurn = null;
      if (w) chatState.messages = chatState.messages.filter((m) => m.id !== w.assistantId && m.id !== w.userId);
      if (w && t) {
        clearHeldTurn();
        await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images);
      } else if (held) {
        clearHeldTurn();
        await sendMessage(held.userInput, held.chatAction as ChatAction, held.fileContext, []);
      }
      // No held question: nothing to do here. The ready card at the bottom
      // of every page says so; appending "X is ready." as a message turned
      // the empty home page into an open chat and moved the user off it
      // (fresh install, 2026-09-04).
      void d;
    };
    window.addEventListener(FIRST_MODEL_READY, onReady);
    cleanup(() => {
      unProgress();
      window.removeEventListener(FIRST_MODEL_CHANGED, sync);
      window.removeEventListener(FIRST_MODEL_READY, onReady);
    });
  });

  // The first model landed while this page was away (the root notice
  // finished it): send the held question once the AI list is real.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const go = track(() => sendHeldWhenReady.value);
    const aiId = track(() => selectedAi.value.id);
    if (!go || aiId === "__placeholder__") return;
    const held = heldTurn();
    sendHeldWhenReady.value = false;
    if (!held) return;
    clearHeldTurn();
    await sendMessage(held.userInput, held.chatAction as ChatAction, held.fileContext, []);
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const status = track(() => visionDownload.state.active?.status);
    track(() => selectedAi.value.id);
    if (status !== "done") return;
    const ready = await visionDownload.consumeReady$(selectedAi.value.id);
    if (ready?.pendingTurn) {
      await sendMessage(
        ready.pendingTurn.userInput,
        ready.pendingTurn.chatAction,
        ready.pendingTurn.fileContext,
        ready.pendingTurn.images,
        ready.visionModel,
      );
    }
  });

  // ==========================================================================
  // TASK A: Mount-once initialization
  // Restores localStorage, sets up event listeners, checks/loads models.
  // ==========================================================================
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    // --- Restore localStorage settings ---
    // The remembered pick is a CANDIDATE for the ensure below, never the
    // header's truth: painting it green here put a loaded-looking chip over
    // a server with no model (field 09-03). The chip is set from the backend
    // (already loaded, or a load that resolved).
    const savedModel = localStorage.getItem("currentModel");
    void savedModel;
    const savedWidget = localStorage.getItem("showModelWidget");
    showModelWidget.value = savedWidget === "true";

    // --- Event listeners ---
    const handleSettingsChange = (e: Event) => {
      const customEvent = e as CustomEvent;
      if (customEvent.detail?.showModelWidget !== undefined) {
        showModelWidget.value = customEvent.detail.showModelWidget;
      }
    };

    const checkCurrentModelExists = async () => {
      if (!currentModel.value) return;
      try {
        const models = await invoke<any[]>("list_local_models");
        if (!models || models.length === 0) {
          console.log("[ChatPage] No models found, clearing currentModel");
          currentModel.value = null;
          localStorage.removeItem("currentModel");
        } else {
          const modelExists = models.some(
            (m: any) => m.name === currentModel.value
          );
          if (!modelExists) {
            console.log("[ChatPage] Current model no longer exists, clearing");
            currentModel.value = null;
            localStorage.removeItem("currentModel");
          }
        }
      } catch (error) {
        console.error("[ChatPage] Error checking model existence:", error);
      }
    };

    window.addEventListener("settingsChanged", handleSettingsChange);
    window.addEventListener("focus", checkCurrentModelExists);
    window.addEventListener("modelDeleted", checkCurrentModelExists);

    cleanup(() => {
      window.removeEventListener("settingsChanged", handleSettingsChange);
      window.removeEventListener("focus", checkCurrentModelExists);
      window.removeEventListener("modelDeleted", checkCurrentModelExists);
    });

    // The attachment meter grades against the running model's context and
    // the reading room's ceiling - re-read whenever a model (re)loads.
    const refreshRoom = async () => {
      try {
        const room = await invoke<{ current: number; ceiling: number }>("context_room");
        contextWindowSize.value = room.current;
        contextCeiling.value = Math.max(room.ceiling, room.current);
      } catch (e) {
        console.error("[ChatPage] Failed to read the context room:", e);
      }
    };
    await refreshRoom();
    import("@tauri-apps/api/event").then(({ listen }) => {
      listen("context-size-changed", () => {
        void refreshRoom();
      });
    });

    // --- Check for models on mount, show welcome modal or auto-load ---
    if (hasCheckedForModels.value) {
      console.log("[ChatPage] Skipping duplicate model check");
      return;
    }
    hasCheckedForModels.value = true;

    console.log("[ChatPage] Checking for offline models...");

    // Wait for AiDataContext to finish initializing
    const maxWait = 50;
    for (let i = 0; i < maxWait; i++) {
      if (aiDataState.isInitialized) break;
      await new Promise((r) => setTimeout(r, 200));
    }

    try {
      const sysInfo = await invoke<SystemInfo>("get_system_info");
      systemInfo.value = sysInfo;

      const models = await invoke<any[]>("list_local_models");

      if (!models || models.length === 0) {
        console.log("[ChatPage] No models found, clearing currentModel");
        currentModel.value = null;
        localStorage.removeItem("currentModel");
        // First run → the welcome wizard. Unless its download is already
        // running: then the user chose to come here early and may ask now.
        if (!firstModelInFlight()) await nav("/welcome");
        // Back on the chat mid-download with a question held: the page's
        // state died with the navigation, so put the bubbles back.
        const held = heldTurn();
        if (held && !chatState.firstModelWait) {
          const f = firstModelInFlight();
          const userId = crypto.randomUUID();
          const assistantId = crypto.randomUUID();
          const pair: Message[] = [
            { id: userId, role: "user", content: held.userInput, model: "user" },
            {
              id: assistantId,
              role: "assistant",
              content: "",
              model: held.aiId,
              isLoading: true,
              aiLabel: held.aiLabel,
              aiImageUrl: held.aiImageUrl,
              statusText: `${f?.label ?? "Your first model"} is on its way - I'll answer the moment it lands.`,
            },
          ];
          chatState.messages = [...chatState.messages, ...pair];
          chatState.firstModelWait = { assistantId, userId };
          chatState.pendingTurn = { userInput: held.userInput, chatAction: held.chatAction as ChatAction, images: [], fileContext: held.fileContext, visionModel: "" };
        }
        return;
      }

      if (heldTurn() && !firstModelInFlight()) sendHeldWhenReady.value = true;

      // Preload the model of the AI you'll actually land on (the last-used AI), so
      // the load happens while you settle in rather than after your first query.
      // Falls back to the last model / first available when that AI's model isn't a
      // single downloaded offline file (e.g. an Auto or online AI — nothing to
      // preload). This is what makes the preload pay off instead of guessing wrong.
      const lastAiId = localStorage.getItem("lastAiId");
      const activeAis = (Array.isArray(aiDataState.userDefinedAis) ? aiDataState.userDefinedAis : [])
        .filter((ai) => ai.status === "active");
      const lastAi = activeAis.find((ai) => ai.id === lastAiId) || activeAis[0];
      const aiModel = lastAi?.model;
      const isLocalFile =
        !!aiModel &&
        !aiModel.startsWith("auto:") &&
        !aiModel.startsWith("online:") &&
        !aiModel.startsWith("external:");
      // The remembered pick counts only while its file is still on this
      // computer: a model removed since would load nothing and leave the
      // chat without one.
      const remembered = localStorage.getItem("currentModel");
      const ownFile = isLocalFile && models.some((m) => m.name === aiModel);
      // An AI that leaves the choice to the app starts on the model the
      // app would choose for an ordinary question, so the first question
      // is not answered by whatever happened to be loaded last time.
      // Before the first load: an MLX copy the catalog no longer offers
      // is retired, so no model's first chat is sent to it.
      await import("../../data/recommended-models").then((m) => m.retireUnlistedMlx()).catch(() => {});
      const chosen = ownFile ? null : await invoke<string | null>("everyday_model").catch(() => null);
      const targetModel = ownFile && aiModel
        ? aiModel
        : chosen && models.some((m) => m.name === chosen)
          ? chosen
          : remembered && models.some((m) => m.name === remembered)
            ? remembered
            : models[0].name;

      // Check if this model is already loaded and ready (e.g. returning from another page)
      // Verify via Rust state that the model is actually loaded, not just that the server is healthy
      // (the server can be "ready" in router mode with 0 models loaded)
      const rustModel = await invoke<string | null>("get_current_model");
      const alreadyReady = rustModel === targetModel
        && await invoke<boolean>("is_llama_server_ready");

      if (alreadyReady) {
        console.log("[ChatPage] Model already loaded and ready:", targetModel);
        currentModel.value = targetModel;
        modelTooBig.value = false;
        modelIssue.value = "";
        // Loaded elsewhere (the wizard's post-download load): warm its
        // instructions here so the first question is not the first read.
        void import("../../utils/warmPrompt").then((m) => m.warmSystemPrompt(selectedAi.value, targetModel));
      } else {
        // Another AI's local reply is running on a different model: loading
        // now would restart the engine under it. The first send here waits
        // its turn and loads then (utils/turns.ts).
        if (engineHolder(null, targetModel)) {
          console.log("[ChatPage] Model load deferred - the engine is answering for another AI");
          return;
        }
        console.log("[ChatPage] Loading model:", targetModel);
        isModelLoading.value = true;
        modelLoadTime.value = Date.now();
        // Orange pulse with the name while it loads; cleared or turned red
        // below if the load does not resolve.
        currentModel.value = targetModel;
        try {
          await loadModelBounded({ filename: targetModel, withVision: false, reason: "page-ensure" });
        } catch (e) {
          const msg = e instanceof Error ? e.message : String(e);
          if (msg.includes("MODEL_LOAD_CRASHED_LAST_RUN")) {
            // The last run stopped while this model was loading, so the
            // backend skips the AUTOMATIC reload once. Nothing is wrong with
            // the model: leave the header without one and let the first send
            // load it explicitly (that path is not gated). Calling it "too
            // big" here made the send skip the load (preferred == current)
            // and fail against a server with no model (field 09-03).
            console.log("[ChatPage] Preload skipped after an unclean stop:", targetModel);
            currentModel.value = null;
            isModelLoading.value = false;
            return;
          }
          if (msg.includes("MODEL_ENGINE_CANNOT_START") || msg.includes("MODEL_TOO_LARGE") || msg.includes("MODEL_LOAD_CRASHED") || msg.includes("MODEL_FILE_UNREADABLE") || msg.includes("MODEL_FILE_REJECTED")) {
            // Show it red in the header rather than a stuck spinner, and say
            // why. Nothing's loading, so skip the readiness poll.
            console.log("[ChatPage] Preload refused:", targetModel, msg);
            currentModel.value = targetModel;
            modelTooBig.value = true;
            modelIssue.value = msg.includes("MODEL_ENGINE_CANNOT_START")
              ? "engine can't start"
              : msg.includes("MODEL_TOO_LARGE")
              ? "too big"
              : msg.includes("MODEL_LOAD_CRASHED")
                ? "engine crashed"
                : "can't be read";
            isModelLoading.value = false;
            return;
          }
          if (msg.includes("Model file not found")) {
            // The remembered model's file is gone (failed/partial download,
            // cleaned disk). Start with no model loaded - the first send
            // surfaces the normal pick-or-download flow. (The backend now
            // refuses to start a model-less server; see start_llama_server.)
            console.log("[ChatPage] Preload model file missing:", targetModel);
            isModelLoading.value = false;
            return;
          }
          throw e;
        }
        modelTooBig.value = false;
        modelIssue.value = "";
        currentModel.value = targetModel;

        console.log("[ChatPage] Waiting for model to be fully ready...");
        const maxAttempts = 60;
        for (let attempt = 1; attempt <= maxAttempts; attempt++) {
          const isReady = await invoke<boolean>("is_llama_server_ready");
          if (isReady) {
            console.log("[ChatPage] Model is fully loaded and ready!");
            break;
          }
          if (attempt % 5 === 0) {
            console.log(
              `[ChatPage] Still waiting for model... (${attempt}/${maxAttempts})`
            );
          }
          if (attempt >= maxAttempts) {
            throw new Error("Model took too long to load (>2 minutes)");
          }
          await new Promise((resolve) => setTimeout(resolve, 2000));
        }

        console.log("[ChatPage] Initial model load complete");
        void import("../../utils/warmPrompt").then((m) => m.warmSystemPrompt(selectedAi.value, targetModel));
      }

      // The tools gate and the documents search both embed the question:
      // warm that small model now, not on the first keystroke.
      void import("../../utils/embeddings").then((m) => m.embedTexts(["warm up"]).catch(() => {}));
      setTimeout(() => {
        // Library cards for documents that have none yet, then the portrait.
        import("../../utils/documentSummaries").then(
          (m) => void m.summarizePendingDocuments().then(() => m.refreshLibraryPortrait()),
        );
      }, 90_000);
    } catch (error) {
      console.error("[ChatPage] Failed during initialization:", error);
    } finally {
      isModelLoading.value = false;
    }
  });

  // ==========================================================================
  // TASK B: Reactive AI data — rebuilds options & selectedAi when data changes
  // ==========================================================================
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const ais = track(() => aiDataState.userDefinedAis);
    const thumbUrls = track(() => aiDataState.thumbnailObjectUrls);
    const archetypeThumbs = track(() => aiDataState.archetypeDefaultThumbnailsMap);
    const currentAi = track(() => selectedAi.value);
    const isInitialized = track(() => aiDataState.isInitialized);

    // Don't update options until all data (including thumbnails) is loaded
    if (!isInitialized) return;

    // Build active AI options list
    // Use static imports for default AIs to avoid flicker before custom thumbnails load
    const options = (Array.isArray(ais) ? ais : [])
      .filter((ai) => ai.status === "active")
      .map((ai): SelectedAiModel => {
        const customThumbnail = thumbUrls[ai.id];
        const staticThumb = archetypeThumbs[ai.baseArchetypeId];
        const imageUrl = customThumbnail || staticThumb || "/generic-ai-placeholder.svg";
        return {
          id: ai.id,
          label: ai.name,
          imageUrl,
          aiConfig: ai,
        };
      });

    dynamicModelOptions.value = options;
    currentSelectedOptionInListbox.value = options.find(
      (opt) => opt.id === currentAi.id
    );

    // The placeholder (or a now-removed AI) needs a real selection. Prefer the AI
    // you last used — so you resume where you left off AND the startup preload that
    // targeted its model pays off — falling back to the first active AI.
    const lastAiId = localStorage.getItem("lastAiId");
    const target = ais.find((ai) => ai.id === lastAiId && ai.status === "active")
      || ais.find((ai) => ai.status === "active");
    if (target && !options.some((opt) => opt.id === currentAi.id)) {
      const customThumb = thumbUrls[target.id];
      const archetypeThumb = archetypeThumbs[target.baseArchetypeId];
      console.log("[ChatPage] Selecting AI:", target.name);
      selectedAi.value = {
        id: target.id,
        label: target.name,
        imageUrl: customThumb || archetypeThumb || "/generic-ai-placeholder.svg",
        aiConfig: target,
      };
    } else {
      // The selected AI still exists - but its CONFIG may have just been
      // edited (model, mode, persona). Keeping the stale object meant an
      // edit like "Auto - Offline Only" didn't apply to the open chat,
      // which kept routing (online!) on the pre-edit mode. Refresh the
      // live object whenever the stored config differs.
      const fresh = options.find((opt) => opt.id === currentAi.id);
      if (
        fresh &&
        JSON.stringify(fresh.aiConfig) !== JSON.stringify(currentAi.aiConfig)
      ) {
        console.log("[ChatPage] Refreshing selected AI after edit:", fresh.label);
        selectedAi.value = fresh;
      }
    }
  });

  // ==========================================================================
  // TASK C: Persist currentModel to localStorage when it changes
  // ==========================================================================
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const model = track(() => currentModel.value);
    if (model) {
      localStorage.setItem("currentModel", model);
    }
  });

  // ==========================================================================
  // Remember the last-used AI, so next launch reopens to it AND the
  // startup preload targets ITS model (not a stale "last model").
  // ==========================================================================
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const id = track(() => selectedAi.value.id);
    if (id && id !== "__placeholder__") {
      localStorage.setItem("lastAiId", id);
    }
    // A session belongs to one AI. Switching to another: a tools session
    // ends (the next tool-carrying turn starts its own); a project session
    // reopens the same folder for the new AI, so its turns run on the new
    // AI's model and tools, never through the old AI's session.
    const aiId = selectedAi.value.aiConfig?.id;
    if (aiId && agentState.sessionAiId && agentState.sessionAiId !== aiId && !chatState.isLoading && !liveAgentTurn()) {
      if (agentState.mode === "tools") {
        closeFolder$();
      } else if (agentState.mode === "project" && agentState.folderPath) {
        const folder = agentState.folderPath;
        closeFolder$().then(() => openFolder$(folder));
      }
    }
  });

  // --- Callbacks (replace useCallback with $()) ---
  // "Answer again with tools" on a reply: the next submit skips the gate.
  const forceToolsNext = useSignal(false);
  // "Just this once" on the web offer line: the next submit may read the web.
  const webOnceNext = useSignal(false);
  // "Dig deeper" under a page reply: the next submit goes to the agent.
  const digDeeperNext = useSignal(false);
  // "More detail" under a reply: the next submit asks for a full answer.
  const moreDetailNext = useSignal(false);
  // ...and the exchange it replaces: where it starts in the list, or -1. The
  // old question and reply stay on screen until the new turn is actually
  // sent (a session takes a couple of seconds to open; an empty list in the
  // meantime is the home view - the chat used to jump there and back).
  const replaceTurnFrom = useSignal(-1);

  const handleSubmit = $(async () => {
    // A conversation held here only as another device's copy cannot take a
    // turn yet: its records (the base an entry links to) are not here.
    if (copiedFrom.value && chatState.messages.length > 0) {
      return; // the composer says why (read-only until it arrives)
    }
    copiedFrom.value = null;
    const dropReplacedTurn = () => {
      if (replaceTurnFrom.value < 0) return;
      const replaced = chatState.messages.slice(replaceTurnFrom.value);
      chatState.messages = chatState.messages.slice(0, replaceTurnFrom.value);
      replaceTurnFrom.value = -1;
      // The replaced reply's turn may still linger at the root (the tray's
      // "answered" row): gone from here, or the page re-attaches it under
      // the new bubble (10-14: the old answer came back below the resend).
      for (const m of replaced) {
        const t = getTurn(m.id);
        if (t && !isLive(t)) dropTurn(m.id);
      }
    };
    // What a session turn is told beside the question: attached files, AND
    // the passages of the AI's own documents that match it - the same ones a
    // direct chat gets. Without this an AI that carries a tool (every one of
    // its turns is a session) never saw its documents: it could act on a
    // notes vault and remember none of it.
    const sessionContext = async (
      attached: string | undefined,
      question: string,
    ): Promise<{ context: string | undefined; library: LibraryDocGiven[]; docsGiven: boolean }> => {
      let remembered = "";
      let library: LibraryDocGiven[] = [];
      try {
        const { embedQueryBounded } = await import("../../utils/embeddings");
        const { loadDocumentContextUsed, followUpQuery, RECALL_BEST_FOR_PAGE_QUESTION } = await import("../../utils/memory");
        const { findWebAddresses } = await import("../../utils/webAddresses");
        // A follow-up is also searched together with the question before it.
        const before = [...chatState.messages].reverse().find((m) => m.role === "user")?.content;
        const followUp = followUpQuery(before, question);
        // A session's own prompt and tool definitions are large: a modest,
        // fixed share of the window, not everything that would fit. A
        // question that names a page takes documents only on a strong match.
        const t0 = Date.now();
        uiLog("[recall] embedding the question for the session's documents");
        const qv = await embedQueryBounded(question);
        uiLog(`[recall] question embedded in ${Date.now() - t0} ms`);
        const recalled = await loadDocumentContextUsed(
          selectedAi.value.id,
          qv,
          2000,
          6,
          followUp ? await embedQueryBounded(followUp) : null,
          findWebAddresses(question).length > 0 ? RECALL_BEST_FOR_PAGE_QUESTION : undefined,
          question,
        );
        remembered = recalled.text;
        library = recalled.used;
        // A vault kept in sync with the AI's documents shows up here too,
        // and a session read "your documents" as files in its folder (09-24:
        // a list and a search of empty scratch, then an answer from the
        // passages). Say what these are and where the real notes live.
        if (remembered && activeTools(selectedAi.value.aiConfig).length > 0) {
          remembered +=
            "\n\n(The passages above are copies from the AI's document library, given for context. They are not files in this session's folder. To read, search or change the notes themselves, use the tool that holds them.)";
        }
      } catch (e) { uiLog(`[recall] no documents for this prompt: ${String(e).slice(0, 120)}`); }
      return { context: [attached, remembered].filter(Boolean).join("\n\n") || undefined, library, docsGiven: !!remembered };
    };

    if (!input.value.trim()) return;
    // The AIs are still being read (a first start creates them, which can
    // take half a minute). A message sent now would be answered by no AI in
    // particular and saved in no conversation: it stays in the box and goes
    // as soon as the AI is there.
    if (selectedAi.value.id === "__placeholder__") {
      if (sendWaitsForAi.value) return;
      sendWaitsForAi.value = true;
      uiLog("[send] the AIs are not read yet: the message waits for them");
      const until = Date.now() + 120_000;
      while (selectedAi.value.id === "__placeholder__" && Date.now() < until) await new Promise((r) => setTimeout(r, 200));
      sendWaitsForAi.value = false;
      if (selectedAi.value.id === "__placeholder__" || !input.value.trim()) return;
    }
    uiLog(`[send] submit: ${input.value.trim().length} chars, folder ${agentState.folderPath ? "open" : "none"}, mode ${agentState.mode}, agent ${agentState.status}`);

    // Typing while a permission card waits IS the answer: decline with
    // instructions - the reply shows in place and goes to the agent next.
    if (agentState.pendingPermissionId) {
      const text = input.value;
      input.value = "";
      selectedAction.value = null;
      await answerPermissionByReply$(text);
      return;
    }

    // A session (project or tools) takes a message mid-turn itself: it is
    // delivered into the running turn (useAgentSession sendPrompt$), so it
    // goes on to the session branch below.
    if (chatState.isLoading && !agentState.folderPath) {
      // Something to say while a direct reply is still coming. No choice to
      // make and nothing to show: the reply finishes its sentence and
      // stops, and the message goes next. A second message before then
      // joins the first. Stop is the "right now" button.
      const text = input.value.trim();
      const already = queuedMessage.value;
      queuedMessage.value = already ? `${already}\n${text}` : text;
      input.value = "";
      // The first message asks the reply to stop; asking twice would cut
      // it mid-sentence.
      if (!already) await stopAtBoundary();
      return;
    }

    const finalInput = selectedAction.value
      ? `${selectedAction.value.replace(/\.\.\.$/, "")} ${input.value}`
      : input.value;

    // Build file context string if files are attached (sent to AI, not displayed)
    let fileContext: string | undefined;
    if (attachedFiles.value.length > 0) {
      const fileContextParts = attachedFiles.value.map(f =>
        `--- ${f.filename} ---\n${f.content}`
      );
      fileContext = `[Attached files for context]\n\n${fileContextParts.join('\n\n')}`;
    }

    // Folder open -> the agent session is the one brain for this
    // conversation. Attached-file text rides along; images are a direct-chat
    // feature for now.
    // An AI that carries tools answers through a tools session - but only
    // when THIS message is about a tool (utils/toolsGate.ts):
    // it names one, sounds like what one does, the conversation has already
    // used one, or the person asked for the tools. Anything else is an
    // ordinary answer - "thanks" does not start a session.
    // The page changes on the keystroke: the turn goes up BEFORE the tools
    // gate decides where it runs (the gate's embedding call is a second
    // warm, two or three cold - field, 2026-09-25). Should the gate choose the
    // direct chat, the bubble comes down again before that path speaks.
    // A question that names a web page, with the Build helper installed and
    // this AI's web access on: the agent's own loop reads on and searches
    // when one page is not enough - the built-in web reader counts as a
    // carried tool for such a question.
    // A page question goes to the agent only when it asks for more than one
    // read (research words, several addresses) or the person pressed "Dig
    // deeper" under the chat's own read; one page is the chat's job, in one
    // step, with no session to start.
    const { findWebAddresses } = await import("../../utils/webAddresses");
    const addresses = findWebAddresses(finalInput);
    const researchWords = /\b(analy[sz]e|analysis|compare|comparison|research|investigate|evaluate|review|dig (?:deeper|into)|look into|find out|everything about|in depth|thorough)\b/i.test(finalInput);
    const webQuestion =
      buildInstalled.value &&
      (selectedAi.value.aiConfig?.webAccess !== false || webOnceNext.value) &&
      addresses.length > 0 &&
      (researchWords || addresses.length > 1 || digDeeperNext.value) &&
      attachedImages.value.length === 0;
    const mayGate = (activeTools(selectedAi.value.aiConfig).length > 0 || webQuestion) && attachedImages.value.length === 0;
    if (mayGate && agentState.status !== "working" && !chatState.isLoading) {
      dropReplacedTurn();
      await prepareAgentTurn$(finalInput, attachedFiles.value.map((f) => f.filename), "tools", "Thinking..");
    }
    let wantsTools = false;
    // A forced send ("Answer again with tools", "Try again with the tool")
    // also TELLS the model to use them: the gate only opens the session.
    let forcedTools = false;
    if (activeTools(selectedAi.value.aiConfig).length > 0 && attachedImages.value.length === 0) {
      const forced = forceToolsNext.value;
      forceToolsNext.value = false;
      forcedTools = forced;
      try {
        const { toolsGate, gateTools } = await import("../../utils/toolsGate");
        const verdict = await toolsGate({
          message: finalInput,
          previous: [...chatState.messages].reverse().find((m) => m.role === "user")?.content,
          tools: await gateTools(activeTools(selectedAi.value.aiConfig)),
          sticky:
            agentState.mode === "tools" &&
            agentState.sessionAiId === selectedAi.value.aiConfig?.id &&
            agentState.sessionToolCalls > 0,
          toolCalls: agentState.mode === "tools" && agentState.sessionAiId === selectedAi.value.aiConfig?.id ? agentState.sessionToolCalls : 0,
          forced,
        });
        wantsTools = verdict.session;
      } catch {
        wantsTools = true; // cannot judge: the old behavior
      }
      // An ordinary answer while a session that never used a tool sits open:
      // end it. It would not see this turn, and the next tools message opens
      // a fresh one that is told the whole conversation.
      if (!wantsTools && agentState.mode === "tools" && !chatState.isLoading) await closeFolder$();
    } else if (webQuestion) {
      wantsTools = true;
      uiLog("[web] a page question with Build installed: the agent reads it (tools session)");
    }
    // A tools session keeps the tools it started with. When a tool's
    // settings have changed since (read only switched off, another vault),
    // an idle session is not reused: the branch below opens a fresh one.
    let toolsSetUpTheSame = true;
    if (agentState.mode === "tools" && !chatState.isLoading) {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        const now = await invoke<string>("mcp_tools_signature", { names: activeTools(selectedAi.value.aiConfig) });
        toolsSetUpTheSame = now === agentState.sessionToolsSig;
      } catch { /* cannot tell: keep the session */ }
    }
    const toolsSessionIsThisAis =
      wantsTools &&
      toolsSetUpTheSame &&
      agentState.mode === "tools" &&
      activeTools(selectedAi.value.aiConfig).length > 0 &&
      (!agentState.sessionAiId || agentState.sessionAiId === selectedAi.value.aiConfig?.id);
    // A message that looks like it holds a password or a key, on its way
    // to a session whose AI answers off this computer: asked first, as a
    // direct chat asks.
    const sessionKeyAsk = async (): Promise<boolean> => {
      const model = selectedAi.value.aiConfig?.model ?? "";
      if (!/^(online|external):/.test(model)) return false;
      if (sessionKeyAnswered.value) {
        sessionKeyAnswered.value = false;
        return false;
      }
      const masked = await invoke<{ text: string; hidden: number }>("mask_text", { text: finalInput }).catch(() => null);
      if (!masked || masked.hidden === 0) return false;
      const { whereWords } = await import("../../utils/givenLine");
      chatState.error = JSON.stringify({ code: "key_ask", where: whereWords(model), without: masked.text, session: true, typed: input.value });
      return true;
    };
    if (agentState.folderPath && (agentState.mode === "project" || toolsSessionIsThisAis)) {
      if (await sessionKeyAsk()) return;
      // Document text goes to the model as context; the bubble shows file
      // chips - never the extracted text (a PDF used to land wholesale in
      // the user's bubble on this path).
      dropReplacedTurn();
      const files = attachedFiles.value.map((f) => f.filename);
      uiLog("[send] project path: raising the bubble");
      await prepareAgentTurn$(finalInput, files);
      uiLog("[send] project path: bubble up, reading the session's documents");
      // The field is the person's again the moment the turn is on screen -
      // not after the documents search that rides with the prompt (the
      // prompt sat in the field for a second or two, field, 2026-09-24).
      input.value = "";
      selectedAction.value = null;
      attachedImages.value = [];
      attachedFiles.value = [];
      const given = await sessionContext(fileContext, finalInput);
      uiLog("[send] project path: documents read, sending");
      sendAgentPrompt$(finalInput, { context: given.context, library: given.library, files, docsGiven: given.docsGiven });
      return;
    }

    // No folder, but the AI carries tools: run the turn through a tools
    // session (the harness in a scratch workspace) so Blender, a browser or
    // the printer work right here in chat. Falls back to a direct answer
    // when the session cannot start (Build not installed, no agent-ready
    // model) - the AI then says tools need Projects.
    if (wantsTools) {
      if (await sessionKeyAsk()) return;
      // The turn goes on screen NOW, on the tools surface, and the session
      // opens behind it (its tool servers, sometimes a model load: 15 s of
      // a blank page on 09-25). The pearl says what it waits for.
      dropReplacedTurn();
      const files = attachedFiles.value.map((f) => f.filename);
      await prepareAgentTurn$(finalInput, files, "tools");
      input.value = "";
      selectedAction.value = null;
      attachedFiles.value = [];
      if (await openToolsSession$({ web: webQuestion })) {
        const given = await sessionContext(fileContext, finalInput);
        const context = [
          forcedTools ? "Answer this through the tools you carry - read or search with them first. Do not answer from memory or from earlier turns." : undefined,
          // The reader is the app's own tool; without this line a small model
          // reaches for web search, is refused, and gives up (10-14).
          webQuestion ? "The question names a web page. Read it first with the read_web_page tool from the page-reader server (use_tool with tool_name page-reader__read_web_page and the address as url); follow the links it returns if one page is not enough, and answer from what the pages say. Web search may not be available; the reader always is." : undefined,
          given.context,
        ]
          .filter(Boolean)
          .join("\n\n") || undefined;
        sendAgentPrompt$(finalInput, { context, library: given.library, files, docsGiven: given.docsGiven });
        return;
      }
      // No session (Build not installed, no agent-ready model): the direct
      // chat answers instead, with the prompt back in hand.
      await discardPreparedAgentTurn$();
      input.value = finalInput;
    }

    const images = attachedImages.value.map((i) => i.dataUrl);
    // A bubble raised on the keystroke for a session that is not happening
    // comes down here; the direct chat raises its own.
    await discardPreparedAgentTurn$();
    dropReplacedTurn();
    const webOnce = webOnceNext.value;
    webOnceNext.value = false;
    const moreDetail = moreDetailNext.value;
    moreDetailNext.value = false;
    const readAsText = picturesReadAsText.value.filter((u) => images.includes(u));
    picturesReadAsText.value = [];
    sendMessage(finalInput, selectedAction.value, fileContext, images, undefined, false, { ...(webOnce ? { webOnce: true } : {}), ...(moreDetail ? { moreDetail: true } : {}), ...(readAsText.length ? { readAsText } : {}) });
    input.value = "";
    selectedAction.value = null;
    attachedImages.value = []; // image is per-turn — don't silently re-send it
  });

  // Retry, redo on the other side, or - for an AI that carries tools -
  // "Answer again with tools": the direct reply and its question leave the
  // list (as any retry does) and the same question goes through a session.
  const retryOrTools$ = $(async (id: string, target?: "online" | "device" | "alt" | "tools" | "more-detail" | "web-once" | "web-on" | "web-never" | "live-online" | "live-use-online" | "live-never" | "project-online" | "project-local" | "project-download" | "project-never" | "build-install" | "build-dismiss" | "build-never" | "dig-deeper" | "look-further") => {
    // An open offer's button: its words go as the person's message, by
    // the same path as typing them.
    if (target === "look-further") {
      if (chatState.isLoading) return;
      const typed = input.value;
      input.value = LOOK_FURTHER.say;
      try {
        await handleSubmit();
      } finally {
        if (typed && !input.value) input.value = typed;
      }
      return;
    }
    if (target === "build-install" || target === "build-dismiss" || target === "build-never") {
      // The offer line under a thin-page reply: the existing install flow
      // (consent given by the press; the header shows progress), or quiet.
      if (target === "build-never") {
        try { localStorage.setItem("build-offer-off", "1"); } catch { /* preference */ }
      }
      if (target === "build-install") {
        invoke("download_build_agent").catch(() => {});
      }
      chatState.messages = chatState.messages.map((m) => (m.id === id ? { ...m, buildOffer: undefined } : m));
      return;
    }
    if (target === "web-never") {
      // Only reached by someone who turned the switch off: no more offers for this AI.
      try { localStorage.setItem(`web-offer-off:${selectedAi.value.id}`, "1"); } catch { /* preference */ }
      chatState.messages = chatState.messages.map((m) => (m.id === id ? { ...m, needsWeb: undefined } : m));
      return;
    }
    // The live-information offer (Offline Only, or no plan). Don't ask
    // again: no more offers for this AI. Look it up online: the same
    // question again on the live-web model, this once (the press is the
    // consent, web switch included). Let this AI go online: the setting
    // the person would make in Edit, then the same question again.
    if (target === "live-never") {
      try { localStorage.setItem(`live-offer-off:${selectedAi.value.id}`, "1"); } catch { /* preference */ }
      chatState.messages = chatState.messages.map((m) => (m.id === id ? { ...m, liveOffer: false } : m));
      return;
    }
    // The project-model offer (a model this computer runs gave up on
    // project work). Don't ask again: no more for this AI. Online: the
    // setting the person would make in Edit, then the same prompt again.
    // A bigger local model: the same, with that model.
    if (target === "project-never") {
      try { localStorage.setItem(`project-offer-off:${selectedAi.value.id}`, "1"); } catch { /* preference */ }
      chatState.messages = chatState.messages.map((m) => (m.id === id ? { ...m, projectOffer: undefined } : m));
      return;
    }
    // Nothing installed can run the project: the model the line names is
    // fetched in the background (its row is in the tray), as the welcome
    // step's model for agent work is. The line then says it is on its way.
    if (target === "project-download") {
      const get = chatState.messages.find((m) => m.id === id)?.projectOffer?.get;
      if (!get) return;
      uiLog(`[project] downloading ${get.filename} for this project`);
      markAgentModelQueued(get.filename, get.label);
      chatState.messages = chatState.messages.map((m) =>
        m.id === id && m.projectOffer
          ? { ...m, projectOffer: offerOnceDownloading(m.projectOffer) }
          : m,
      );
      return;
    }
    if (target === "project-online" || target === "project-local") {
      const ai = selectedAi.value;
      const offer = chatState.messages.find((m) => m.id === id)?.projectOffer;
      const model = target === "project-online" ? "auto:online-offline" : offer?.bigger;
      if (!ai.aiConfig?.id || !model) return;
      try {
        await updateCustomAi(ai.aiConfig.id, { model });
      } catch (e) {
        console.warn("[Project] could not change the AI's model:", e);
        return;
      }
      selectedAi.value = { ...ai, aiConfig: { ...ai.aiConfig, model } };
      chatState.messages = chatState.messages.map((m) => (m.id === id ? { ...m, projectOffer: undefined } : m));
      // Mid-turn: the small model is still at it - stop it, wait for the
      // turn to close, then the same question on the new model.
      if (chatState.isLoading) {
        uiLog(`[project] the AI is now on ${model}; stopping the turn to ask again`);
        await cancelTurn$();
        for (let i = 0; i < 60 && chatState.isLoading; i++) await new Promise((r) => setTimeout(r, 250));
        if (chatState.isLoading) return;
      } else {
        uiLog(`[project] the AI is now on ${model}; asking again`);
      }
      await resendAgentLast$();
      return;
    }
    if (target === "live-online") {
      if (chatState.isLoading) return;
      uiLog(`[live] look it up online on ${id.slice(0, 8)}`);
      return retry(id, "live");
    }
    if (target === "live-use-online") {
      const ai = selectedAi.value;
      if (!ai.aiConfig?.id) return;
      try {
        await updateCustomAi(ai.aiConfig.id, { model: "auto:online-offline" });
      } catch (e) {
        console.warn("[Live] could not switch the AI to Auto - Online and Offline:", e);
        return;
      }
      selectedAi.value = { ...ai, aiConfig: { ...ai.aiConfig, model: "auto:online-offline" } };
      uiLog(`[live] the AI is now Auto - Online and Offline; asking again`);
    }
    if (target === "web-on") {
      // The switch itself, then the same question again with the web.
      const ai = selectedAi.value;
      if (ai.aiConfig?.id) {
        try {
          await updateCustomAi(ai.aiConfig.id, { webAccess: true });
        } catch (e) {
          console.warn("[Web] could not turn web access on:", e);
        }
        selectedAi.value = { ...ai, aiConfig: { ...ai.aiConfig, webAccess: true } };
      }
    }
    if (target !== "tools" && target !== "web-once" && target !== "web-on" && target !== "live-use-online" && target !== "dig-deeper" && target !== "more-detail") return retry(id, target);
    const at = chatState.messages.findIndex((m) => m.id === id);
    const asked = at > 0 ? chatState.messages[at - 1] : undefined;
    uiLog(`[web] ${target} on ${id.slice(0, 8)}: at ${at}, asked ${asked?.role ?? "-"}, loading ${chatState.isLoading}`);
    if (!asked || asked.role !== "user" || chatState.isLoading) return;
    replaceTurnFrom.value = at - 1;
    input.value = asked.content;
    if (target === "tools") forceToolsNext.value = true;
    if (target === "web-once") webOnceNext.value = true;
    // Switched to online for a question about now: the web comes with it this
    // once, or a web-off AI would answer from the everyday model unsearched.
    if (target === "live-use-online") webOnceNext.value = true;
    // Dig deeper is offered after a page was read: the person's press carries
    // the web for this turn too (an AI on "just this once" stayed web-off
    // and the agent read nothing, dev 10-14).
    if (target === "dig-deeper") { digDeeperNext.value = true; webOnceNext.value = true; }
    if (target === "more-detail") moreDetailNext.value = true;
    try {
      await handleSubmit();
    } finally {
      replaceTurnFrom.value = -1; // a submit that sent nothing replaces nothing
      webOnceNext.value = false;
      digDeeperNext.value = false;
      moreDetailNext.value = false;
    }
  });

  // What came into the project from this conversation's copy of it is kept
  // with the newest reply, once that reply has its record.
  const keepBrought$ = $(async (brought: BroughtNote) => {
    const agentKey = selectedAi.value.aiConfig?.agentPubKey;
    const conversation = chatState.conversationHash;
    const last = [...chatState.messages].reverse().find((m) => m.role === "assistant");
    if (!agentKey || !conversation || !last) return;
    const reply = () => chatState.messages.find((m) => m.id === last.id)?.transcriptHash ?? getTurn(last.id)?.assistant.transcriptHash ?? last.transcriptHash;
    for (let i = 0; i < 40 && !reply(); i++) await new Promise((r) => setTimeout(r, 250));
    const target = reply();
    if (!target) return uiLog("[copy] what came in is not in the record: the reply has none");
    await invoke("record_brought", { agentKey, conversationHash: conversation, targetHash: target, brought }).catch((e) => uiLog(`[copy] what came in could not be recorded: ${e}`));
  });

  // "Review changes" under a reply, and "Fix these" on what it found.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    const askFor = (e: Event) => {
      const { id, online } = (e as CustomEvent<ReviewAsk>).detail;
      const at = chatState.messages.findIndex((m) => m.id === id);
      const m = chatState.messages[at];
      const folder = agentState.folderPath;
      const ai = selectedAi.value.aiConfig?.id;
      if (!m || !folder || !ai || typeof m.promptIndex !== "number" || chatState.isLoading) return;
      const asked = chatState.messages[at - 1];
      uiLog(`[review] asked for on ${m.id.slice(0, 8)}, done by ${m.servedBy ?? "-"}`);
      const agentKey = selectedAi.value.aiConfig?.agentPubKey;
      const conversation = chatState.conversationHash;
      void startReview(m.id, { folder, ai, promptIndex: m.promptIndex, asked: asked?.role === "user" ? asked.content : "", did: m.servedBy ?? "", online }).then(async (review) => {
        // Kept with the reply, also when this page shows another conversation by now.
        const reply = chatState.messages.find((x) => x.id === m.id)?.transcriptHash ?? getTurn(m.id)?.assistant.transcriptHash ?? m.transcriptHash;
        if (!review || !agentKey || !conversation || !reply) return;
        await invoke("record_review", { agentKey, conversationHash: conversation, targetHash: reply, review }).catch((e) => uiLog(`[review] could not be kept with the reply: ${e}`));
      });
    };
    const fix = async (e: Event) => {
      if (chatState.isLoading) return;
      const typed = input.value;
      input.value = (e as CustomEvent<string>).detail;
      try {
        await handleSubmit();
      } finally {
        if (typed && !input.value) input.value = typed;
      }
    };
    window.addEventListener(REVIEW_ASK_EVENT, askFor);
    window.addEventListener(REVIEW_FIX_EVENT, fix);
    cleanup(() => {
      window.removeEventListener(REVIEW_ASK_EVENT, askFor);
      window.removeEventListener(REVIEW_FIX_EVENT, fix);
    });
  });

  // The reply has ended (stopped at its sentence, run to its end, or Stop):
  // the waiting message goes now, through the same path as any other send.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const loading = track(() => chatState.isLoading);
    const waiting = track(() => queuedMessage.value);
    if (loading || !waiting) return;
    queuedMessage.value = null;
    const typedSince = input.value;
    input.value = waiting;
    void handleSubmit().then(() => {
      // Anything typed while it waited stays in the input.
      if (typedSince.trim()) input.value = typedSince;
    });
  });

  // Stop: an agent turn cancels over ACP (the agent still ends the turn);
  // a direct model turn aborts the stream.
  const handleStop = $(async () => {
    if (agentState.folderPath && chatState.isLoading) {
      await cancelTurn$();
    } else if (!chatState.isLoading && attached.value && isLive(attached.value)) {
      // A reply this page came back to: it runs at the root.
      abortTurn(attached.value.id);
    } else {
      await stopGeneration();
    }
  });

  // Chip close: instant when idle, one confirm when the agent is mid-task.
  const handleCloseFolder = $(async () => {
    if (chatState.isLoading) {
      showCloseFolderConfirm.value = true;
    } else {
      await closeFolder$();
    }
  });

  const scrollToBottom = $((behavior: ScrollBehavior = "smooth") => {
    const end = messagesEndRef.value;
    if (!end) return;
    // Only auto-follow to the bottom if the user is already near it. If they've
    // scrolled up to read (e.g. a long report), don't yank them back down.
    const container = end.closest(".overflow-y-auto") as HTMLElement | null;
    if (container) {
      const distanceFromBottom =
        container.scrollHeight - container.scrollTop - container.clientHeight;
      if (distanceFromBottom > 150) return;
    }
    end.scrollIntoView({ behavior, block: "end" });
  });

  const handleNewQuestion = $(async () => {
    queuedMessage.value = null; // it belonged to the conversation being left
    // An open still reading its records (a slow read can take seconds) must
    // not finish onto the new page: New outranks it (10-22: a page that
    // mounted twice started two reads; the second landed after New and put
    // the conversation just left back on screen, its question doubled).
    resumeGeneration.value++;
    const cleared = resetChat();
    input.value = "";
    selectedAction.value = null;
    sidePanelContent.value = null;
    attachedFiles.value = [];
    attachedImages.value = [];
    // The workspace is app-wide: a new conversation starts IN it, with a
    // fresh agent session in the same folder. (Process restart for now -
    // the generation guard makes it safe; session-in-place later.) A tools
    // session simply ends - the next tool-carrying turn starts a fresh one.
    // AWAITED: the folder opens in the copy of the conversation on the page,
    // so the one just left must be off it first.
    await cleared;
    if (agentState.mode === "tools") closeFolder$();
    else if (agentState.folderPath) openFolder$(agentState.folderPath);
  });

  // Send a suggested command to the user's own terminal - visible,
  // interruptible, theirs. Default: pre-filled on the prompt, Enter to run
  // (the final look stays with the user); the setting flips to immediate.
  // Opens in the workspace folder when one is open.
  const handleOpenTerminal = $(async (command: string) => {
    const immediate = localStorage.getItem("terminal-run-immediately") === "true";
    try {
      if (!immediate) {
        // Belt and braces for the press-Enter flow (and cmd on Windows,
        // which cannot pre-fill): the command is also on the clipboard.
        // Rust-side copy - WebView2 denies navigator.clipboard.
        await import("../../utils/clipboard")
          .then(({ copyText }) => copyText(command))
          .catch(() => {});
      }
      await invoke("open_in_terminal", {
        command,
        cwd: agentState.copy?.folder ?? agentState.folderPath ?? null,
        immediate,
      });
    } catch (err) {
      console.error("[ChatPage] Could not open a terminal:", err);
    }
  });

  const handleBrowseFolder = $(async () => {
    if (!buildInstalled.value) {
      pendingProject.value = BROWSE;
      installAsk.value = true;
      return;
    }
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const selected = await open({ directory: true, title: "New project: choose its folder" });
      if (typeof selected === "string" && selected) openFolderGuarded(selected);
    } catch (err) {
      console.error("[ChatPage] Folder picker error:", err);
    }
  });

  // The helper landed while a project was waiting on it: go on in.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const ready = track(() => buildInstalled.value);
    const waiting = track(() => pendingProject.value);
    if (!ready || waiting === null) return;
    pendingProject.value = null;
    installAsk.value = false;
    if (waiting === BROWSE) void handleBrowseFolder();
    else void openFolderGuarded(waiting);
  });

  const handleAttachFiles = $(async (paths: string[]) => {
    // WebP is excluded: llama.cpp (stb_image) can't decode it — the model would
    // silently receive no image. A message carries up to MAX_IMAGES_PER_MESSAGE
    // images (each costs context and memory); past that, the newest replace the
    // oldest, so what was dropped last is what the message carries.
    const imageExts = ["png", "jpg", "jpeg", "gif", "bmp"];
    for (const filePath of paths) {
      // Dropping a FOLDER opens it (like dropping a folder on an editor);
      // dropping a file stays an attachment.
      try {
        if (await invoke<boolean>("path_is_dir", { path: filePath })) {
          openFolderGuarded(filePath);
          continue;
        }
      } catch {
        // Classifier unavailable - treat as a file.
      }

      const ext = filePath.split(".").pop()?.toLowerCase() ?? "";

      // Images take the vision path: read as a base64 data URL (not text).
      if (imageExts.includes(ext)) {
        attachReading.value = filePath.split(/[\\/]/).pop() || "image";
        try {
          const img = await invoke<{ filename: string; data_url: string; size_bytes: number }>(
            "read_image_for_context",
            { filePath },
          );
          const added = { filename: img.filename, dataUrl: img.data_url, sizeBytes: img.size_bytes };
          attachedImages.value = [
            // The same picture attached twice is one picture.
            ...attachedImages.value.filter((i) => i.dataUrl !== added.dataUrl),
            added,
          ].slice(-MAX_IMAGES_PER_MESSAGE);
          // With the document reader installed, a picture that is mostly
          // text (a letter, a form, a screenshot of a table) is read into
          // text as well: the AI gets the words exactly, whether or not its
          // model sees pictures. An ordinary photo answers in about a second
          // and stays a picture only.
          try {
            const doc = await invoke<{ document: boolean; text?: string }>("read_picture_as_document", { filePath });
            const textPath = `${filePath}#text`;
            if (doc.document && doc.text && !attachedFiles.value.some((f) => f.path === textPath)) {
              const text = doc.text;
              attachedFiles.value = [...attachedFiles.value, {
                filename: `${img.filename} (text)`,
                path: textPath,
                sizeBytes: new TextEncoder().encode(text).length,
                content: text,
                truncated: false,
                estimatedTokens: await invoke<number>("count_tokens", { text }).catch(() => Math.ceil(text.length / 3)),
              }];
              picturesReadAsText.value = [...picturesReadAsText.value, added.dataUrl];
            }
          } catch (e) {
            console.warn("[ChatPage] the picture was not checked as a document:", e);
          }
        } catch (err) {
          console.error(`[ChatPage] Failed to read image ${filePath}:`, err);
        } finally {
          attachReading.value = null;
        }
        continue;
      }

      // Skip if already attached
      if (attachedFiles.value.some(f => f.path === filePath)) continue;
      attachReading.value = filePath.split(/[\\/]/).pop() || "document";
      try {
        const result = await invoke<{
          filename: string;
          path: string;
          size_bytes: number;
          content: string;
          truncated: boolean;
          estimated_tokens: number;
        }>("read_file_for_context", { filePath });

        attachedFiles.value = [...attachedFiles.value, {
          filename: result.filename,
          path: result.path,
          sizeBytes: result.size_bytes,
          content: result.content,
          truncated: result.truncated,
          estimatedTokens: result.estimated_tokens,
        }];
        attachReading.value = null;
      } catch (err) {
        attachReading.value = null;
        // A PDF that yields no text is almost certainly scanned (image-based) →
        // OCR it if installed, otherwise offer the optional download.
        if (filePath.toLowerCase().endsWith(".pdf")) {
          const filename = filePath.split(/[\\/]/).pop() || "document.pdf";
          try {
            if (await invoke<boolean>("is_ocr_ready")) {
              ocrProcessing.value = filename;
              let text = "";
              try {
                text = await invoke<string>("ocr_scanned_pdf", { filePath });
              } finally {
                ocrProcessing.value = null;
              }
              if (text && text.trim()) {
                attachedFiles.value = [
                  ...attachedFiles.value,
                  {
                    filename,
                    path: filePath,
                    sizeBytes: new TextEncoder().encode(text).length,
                    content: text,
                    truncated: false,
                    estimatedTokens: await invoke<number>("count_tokens", { text }).catch(() =>
                      Math.ceil(text.length / 3),
                    ),
                  },
                ];
                continue;
              }
            } else {
              ocrNeeded.value = { filePath, filename };
              continue;
            }
          } catch (ocrErr) {
            console.error(`[ChatPage] OCR failed for ${filePath}:`, ocrErr);
          }
        }
        console.error(`[ChatPage] Failed to read file ${filePath}:`, err);
      }
    }
  });
  // Test aid: the UI tests attach files without the native picker or a drop.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    try {
      (window as any).__yoaiAttach = (paths: string[]) => handleAttachFiles(paths);
    } catch { /* no window */ }
  });

  const handleDownloadModel = $(() => {
    nav("/setup");
  });


  // --- Derived state ---
  const isDesktop = true;
  const showSidePanel =
    sidePanelContent.value && isDesktop && isSidePanelVisible.value;

  return (
    <div class="flex flex-col h-screen bg-[var(--bg-main)]">
      {/* Notices: one short line each, dismissable. A failed or partial
          restore, records that could not be set up, a conversation that
          did not open - never a paragraph, never a mechanism. */}
      {([
        ["restore", aiDataState.startupRestoreWarning, () => (aiDataState.startupRestoreWarning = null)],
        ["resume", resumeWarning.value, () => (resumeWarning.value = null)],
        ["records", aiDataState.provisioningWarning, () => (aiDataState.provisioningWarning = null)],
      ] as [string, string | null, () => void][]).filter(([, text]) => !!text).map(([key, text, clear]) => (
        <div key={key} class="relative z-30 flex items-center gap-3 border-b border-amber-700/40 bg-amber-900/15 px-4 py-1.5 text-xs text-amber-200" data-testid={`notice-${key}`}>
          <span class="min-w-0 flex-1 truncate" title={text!}>{text}</span>
          {key !== "resume" && (
            <button type="button" class="shrink-0 underline text-amber-300 hover:text-amber-100" onClick$={() => nav("/settings")}>
              Details
            </button>
          )}
          <button type="button" class="shrink-0 text-amber-300 hover:text-amber-100" aria-label="Dismiss" onClick$={clear}>
            ✕
          </button>
        </div>
      ))}
      {/* Header */}
      {/* z-20: above page content so header dropdowns (projects, menus)
          are never painted over by in-page stacking contexts like the
          AI selector row (z-10). Page modals are fixed z-50 and still
          cover the header. */}
      <div class="relative z-20">
        <AppHeader
          handleNewQuestion$={handleNewQuestion}
          handleModelsClick$={handleDownloadModel}
          currentModel={currentModel.value}
          isModelLoading={isModelLoading.value}
          modelTooBig={modelTooBig.value}
          modelIssue={modelIssue.value}
          showModelWidget={showModelWidget.value && currentModel.value !== null}
          folderPath={agentState.mode === "tools" ? null : agentState.folderPath}
          folderStatus={
            agentState.status === "idle" || agentState.mode === "tools" ? undefined : agentState.status
          }
          onCloseFolder$={handleCloseFolder}
          folderPendingPermission={agentState.mode === "tools" ? null : agentState.pendingPermissionId}
          folderLastFinishedAt={agentState.mode === "tools" ? null : agentState.lastFinishedAt}
          rulesFile={agentState.rulesFile?.name}
          buildInstalled={buildInstalled.value}
          recentFolders={recentFolders.value}
          onOpenFolder$={openFolderGuarded}
          onBrowseFolder$={handleBrowseFolder}
          onOpenConversations$={openConversations}
        />
      </div>

      <GpuSafeModeNotice />

      {/* Main Content */}
      <div class="relative flex-1 flex flex-col min-h-0">
        <main class="flex-1 flex flex-row bg-[var(--bg-main)] overflow-hidden">
          {/* Chat panel */}
          <div
            class="flex flex-col min-w-0 h-full w-full"
            style={{ flex: showSidePanel ? "1 1 50%" : "1 1 100%" }}
          >
            <ChatContainer
              messages={shownMessages.value}
              messagesEndRef={messagesEndRef}
              retry$={retryOrTools$}
              canUseTools={activeTools(selectedAi.value.aiConfig).length > 0 && !chatState.isLoading}
              canRouteOnline={selectedAi.value.aiConfig?.model === 'auto:online-offline'}
              onGround$={groundMessage$}
              scrollToBottom$={scrollToBottom}
              input={input}
              handleSubmit$={handleSubmit}
              readOnlyReason={copiedFrom.value ? `From ${copiedFrom.value} · read-only until it arrives` : undefined}
              isLoading={chatState.isLoading || !!(attached.value && isLive(attached.value))}
              aiSwitchLocked={!!(agentState.folderPath && chatState.isLoading)}
              stopChat$={handleStop}
              currentPlaceholder={pendingPermission.value ? `Not sure? Ask ${selectedAi.value.label} about it here..` : firstModelPlaceholder.value ?? `Ask ${selectedAi.value.label} ${
                selectedAi.value.aiConfig?.askBlurb &&
                selectedAi.value.aiConfig.askBlurb.trim() !== ""
                  ? selectedAi.value.aiConfig.askBlurb
                  : "anything"
              }..`}
              selectedAi={selectedAi}
              dynamicModelOptions={dynamicModelOptions.value}
              currentSelectedOptionInListbox={
                currentSelectedOptionInListbox.value
              }
              selectedAction={selectedAction}
              sidePanelContent={sidePanelContent}
              isDesktop={isDesktop}
              isSidePanelVisible={isSidePanelVisible}
              theme={theme.value}
              isModelLoading={isModelLoading.value}
              currentModel={currentModel.value}
              onDownloadModel$={handleDownloadModel}
              onNewQuestion$={handleNewQuestion}
              attachedFiles={attachedFiles}
              attachedImages={attachedImages}
              contextWindowSize={contextWindowSize.value}
              contextCeiling={contextCeiling.value}
              onAttachFiles$={handleAttachFiles}
              onOpenFolder$={openFolder$}
              onOpenTerminal$={handleOpenTerminal}
              lastConversationTitle={
                openingTitle.value ??
                (lastConversation.value
                  ? getConversationTitleOverride(lastConversation.value.hash) ??
                    sanitizeTitle(lastConversation.value.title)
                  : undefined)
              }
              continueState={resumeState.value}
              continueNote={arrivalNote.value}
              projectControls={
                agentState.mode === "project" && agentState.folderPath
                  ? {
                      context: projectContext.value,
                      compacting: !!chatState.messages[chatState.messages.length - 1]?.agentLog?.some(
                        (i) => i.type === "action" && i.action.kind === "compact" && i.action.status === "in_progress",
                      ),
                      busy: chatState.isLoading,
                      autoCompact: autoCompact.value,
                      onAutoCompact$: setAutoCompact$,
                      onCompactNow$: compactNow$,
                      folder: agentState.folderPath,
                      permissionMode: agentState.permissionMode,
                      onSetPermissionMode$: setPermissionMode$,
                      autoPermissionsSupported: agentState.autoPermissionsSupported,
                    }
                  : undefined
              }
              brings={
                agentState.mode === "project" && agentState.folderPath
                  ? { folder: agentState.folderPath, busy: chatState.isLoading, onUsed$: withExtras$ }
                  : undefined
              }
              workCopy={
                agentState.mode === "project" && agentState.copy
                  ? { copy: agentState.copy, busy: chatState.isLoading, onDiscard$: discardCopy$, onAsk$: askInCopy$, onBrought$: keepBrought$ }
                  : undefined
              }
              earlierBeingRead={earlier.reading && earlier.hash === chatState.conversationHash}
              onOpenPartial$={$(() => {
                openPartial.value = resumeGeneration.value;
              })}
              onContinueLast$={$(() => {
                const last = lastConversation.value;
                if (last && resumeState.value === "idle") resumeConversation(last);
              })}
              onPermissionRespond$={respondPermission$}
              onPermissionOffscreen$={$((off: boolean) => {
                agentState.pendingCardOffscreen = off;
              })}
              showPermissionPill={
                agentState.pendingPermissionId !== null &&
                agentState.pendingCardOffscreen
              }
              pendingPermission={pendingPermission.value}
              agentStreaming={
                agentState.folderPath !== null && chatState.isLoading
              }
              carry={{
                buildInstalled: buildInstalled.value,
                installing: buildInstalling.value,
                installPercent: buildInstallPercent.value,
                // In a project the header's own chip holds approvals.
                permissionMode:
                  agentState.autoPermissionsSupported && !(agentState.folderPath && agentState.mode === "project")
                    ? toolsPermMode.value
                    : undefined,
                live: agentState.mode === "tools" && chatState.isLoading,
              }}
              onCarryChanged$={$(async (patch: Partial<UserDefinedAI>) => {
                // A changed tool set needs a fresh session (the harness fixes
                // tools at start): end this AI's idle session; the next
                // message opens one with the new set. Mid-turn, the open
                // path notices the change itself.
                if (
                  ("mcpOff" in patch || "mcp" in patch) &&
                  agentState.mode === "tools" &&
                  agentState.sessionAiId === selectedAi.value.aiConfig?.id &&
                  !chatState.isLoading
                ) {
                  await closeFolder$();
                }
              })}
              onToolsPermission$={setToolsPermission$}
              onToolsAction$={$(async (action: "install-projects" | "manage") => {
                if (action === "manage") {
                  // One tool on this AI: land on that tool's Set up list.
                  const carried = selectedAi.value.aiConfig?.mcp ?? [];
                  if (carried.length === 1) {
                    try { sessionStorage.setItem("addOnFocusId", carried[0]); } catch { /* the page opens at its top */ }
                  }
                  await nav("/add-ons/mcp");
                  return;
                }
                // The same consented download as the projects menu; the
                // header's install listeners flip buildInstalled when done.
                buildInstalling.value = true;
                buildInstallPercent.value = 0;
                try { await invoke("download_build_agent"); } catch (e) {
                  buildInstalling.value = false;
                  chatState.error = JSON.stringify({ code: "BUILD_INSTALL_FAILED", message: String(e) });
                }
              })}
              liveStatus={agentState.liveStatus}
              agentRetryStatus={agentState.retryStatus || undefined}
              agentWaitingOn={agentState.waitingOn || undefined}
              agentFolderName={
                agentState.mode === "project" && agentState.folderPath
                  ? agentState.folderPath.split(/[\\/]/).filter(Boolean).pop()
                  : undefined
              }
              agentHelpers={agentState.helpers}
              agentRulesFile={agentState.rulesFile}
              onUndoTurn$={undoTurn$}
              onPermissionJump$={$(() => {
                // Jump to the CARD, not the bottom of the chat - content
                // rendered below the card made "end" overshoot past it.
                const card = document.querySelector("[data-agent-permission-card]");
                if (card) {
                  card.scrollIntoView({ behavior: "smooth", block: "center" });
                } else {
                  messagesEndRef.value?.scrollIntoView({ behavior: "smooth", block: "end" });
                }
              })}
            />

            <div class="max-w-4xl mx-auto w-full px-4">
              <OcrAttachStatus
                attachedFiles={attachedFiles}
                ocrProcessing={ocrProcessing}
                ocrNeeded={ocrNeeded}
                reading={attachReading}
              />
            </div>

            {chatState.error && (
              <div class="max-w-4xl mx-auto mt-4">
                {chatState.error === "NO_MODELS_AVAILABLE" ? (
                  <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4">
                    <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-3">
                      No offline models available
                    </p>
                    <p class="text-sm text-yellow-700 dark:text-yellow-300 mb-4">
                      To start chatting, you need to download at least one AI
                      model. Models are stored locally on your device and work
                      completely offline.
                    </p>
                    <LiquidMetalButton
                      onClick$={() => nav("/setup")}
                      class="px-4 py-2 text-sm"
                    >
                      Download Models
                    </LiquidMetalButton>
                  </div>
                ) : (() => {
                  // Online-model errors arrive as structured JSON from the
                  // proxy (relayed by llm.rs): auth_required /
                  // entitlement_required / allowance_exceeded / …
                  let online: { code?: string; message?: string } | null = null;
                  try {
                    const parsed = JSON.parse(chatState.error);
                    if (parsed && typeof parsed.code === "string") online = parsed;
                  } catch { /* not an online error */ }

                  if (online?.code === "vision_needed") {
                    const v = online as {
                      kind?: string;
                      aiLabel?: string;
                      visionModel?: string;
                    };
                    const isSwitch = v.kind === "switch";
                    // No offline vision model yet → inline download-with-progress.
                    if (!isSwitch) {
                      return (
                        <VisionDownloadCard
                          onStart$={$((files, visionModel) => {
                            const t = chatState.pendingTurn;
                            chatState.error = null;
                            chatState.pendingTurn = null;
                            visionDownload.start$(
                              files,
                              visionModel,
                              selectedAi.value.id,
                              t
                                ? {
                                    userInput: t.userInput,
                                    chatAction: t.chatAction,
                                    fileContext: t.fileContext,
                                    images: t.images,
                                  }
                                : null,
                            );
                          })}
                          onCancel$={$(() => {
                            chatState.error = null;
                            chatState.pendingTurn = null;
                          })}
                          ram={systemInfo.value?.total_memory_gb}
                          vram={systemInfo.value?.total_vram_gb ?? null}
                        />
                      );
                    }
                    // Has a vision model but the pinned AI's can't see → offer to
                    // use it just for this message.
                    return (
                      <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4">
                        <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-3">
                          Use a vision model for this image?
                        </p>
                        <p class="text-sm text-yellow-700 dark:text-yellow-300 mb-4">
                          {`${v.aiLabel ?? "This AI"}'s model can't see images, but you have one that can. Use it just for this message?`}
                        </p>
                        <div class="flex items-center gap-3">
                          <LiquidMetalButton
                            onClick$={async () => {
                              const t = chatState.pendingTurn;
                              chatState.error = null;
                              if (t) {
                                await sendMessage(
                                  t.userInput,
                                  t.chatAction,
                                  t.fileContext,
                                  t.images,
                                  t.visionModel,
                                );
                              }
                            }}
                            class="px-4 py-2 text-sm"
                            testId="vision-use"
                          >
                            Use vision model
                          </LiquidMetalButton>
                          <button
                            onClick$={() => {
                              chatState.error = null;
                              chatState.pendingTurn = null;
                            }}
                            class="text-sm text-yellow-700 dark:text-yellow-300 hover:underline"
                          >
                            Not now
                          </button>
                        </div>
                      </div>
                    );
                  }

                  if (online?.code === "medical_consent") {
                    const m = online as { onlineModel?: string };
                    const label = (m.onlineModel ?? "").replace(/^online:/, "");
                    return (
                      <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4">
                        <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-3">
                          Send this health question to an online model?
                        </p>
                        <p class="text-sm text-yellow-700 dark:text-yellow-300 mb-4">
                          Your Routing settings choose {label} for health
                          questions. It would leave your device: your identity
                          is stripped and nothing is stored on the way through,
                          but the provider receives the question under its own
                          policies. Answering on your device keeps it here
                          entirely.
                        </p>
                        <div class="flex items-center gap-3 flex-wrap">
                          <LiquidMetalButton
                            onClick$={async () => {
                              const t = chatState.pendingTurn;
                              chatState.error = null;
                              if (t)
                                await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images, m.onlineModel, true);
                            }}
                            class="px-4 py-2 text-sm"
                          >
                            Send online once
                          </LiquidMetalButton>
                          <button
                            onClick$={async () => {
                              setMedicalOnlineAlways(true);
                              const t = chatState.pendingTurn;
                              chatState.error = null;
                              if (t)
                                await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images, m.onlineModel, true);
                            }}
                            class="text-sm text-yellow-700 dark:text-yellow-300 hover:underline"
                          >
                            Always send health questions online
                          </button>
                          <button
                            onClick$={async () => {
                              const t = chatState.pendingTurn;
                              chatState.error = null;
                              if (t)
                                await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images);
                            }}
                            class="text-sm text-yellow-700 dark:text-yellow-300 hover:underline"
                          >
                            Answer on my device
                          </button>
                        </div>
                      </div>
                    );
                  }

                  if (online?.code === "cloud_consent") {
                    const c = online as {
                      onlineLabel?: string;
                      hasImage?: boolean;
                      hasDoc?: boolean;
                    };
                    const what =
                      c.hasImage && c.hasDoc
                        ? "image and file"
                        : c.hasImage
                          ? "image"
                          : "file";
                    return (
                      <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4">
                        <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-3">
                          Send this {what} to an online model?
                        </p>
                        <p class="text-sm text-yellow-700 dark:text-yellow-300 mb-4">
                          {c.onlineLabel ?? "This AI"} uses an online model, so your
                          {" "}{what} would leave your device and be sent to the cloud
                          to answer. Offline models keep everything on your device.
                        </p>
                        <div class="flex items-center gap-3 flex-wrap">
                          <LiquidMetalButton
                            onClick$={async () => {
                              const t = chatState.pendingTurn;
                              chatState.error = null;
                              if (t)
                                await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images, undefined, true);
                            }}
                            class="px-4 py-2 text-sm"
                          >
                            Send once
                          </LiquidMetalButton>
                          <button
                            onClick$={async () => {
                              localStorage.setItem("allowAttachmentsOnline", "true");
                              const t = chatState.pendingTurn;
                              chatState.error = null;
                              if (t)
                                await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images, undefined, true);
                            }}
                            class="text-sm text-yellow-700 dark:text-yellow-300 hover:underline"
                          >
                            Always allow
                          </button>
                          <button
                            onClick$={() => {
                              chatState.error = null;
                              chatState.pendingTurn = null;
                            }}
                            class="text-sm text-yellow-700 dark:text-yellow-300 hover:underline"
                          >
                            Cancel
                          </button>
                        </div>
                      </div>
                    );
                  }

                  if (online?.code === "key_ask") {
                    const k = online as { where?: string; without?: string; session?: boolean; typed?: string };
                    const link = "text-sm text-yellow-700 dark:text-yellow-300 hover:underline";
                    return (
                      <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4" data-testid="key-ask">
                        <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-3">
                          This message holds something that looks like a key. Send it to {k.where ?? "an online model"}?
                        </p>
                        <div class="flex items-center gap-3 flex-wrap">
                          <LiquidMetalButton
                            testId="key-ask-without"
                            onClick$={async () => {
                              // In a session the message is still in the field: it
                              // is sent again from there.
                              if (k.session) {
                                chatState.error = null;
                                sessionKeyAnswered.value = true;
                                // What is sent without the key already carries the chosen action's words.
                                selectedAction.value = null;
                                input.value = k.without ?? "";
                                await handleSubmit();
                                return;
                              }
                              const t = chatState.pendingTurn;
                              chatState.error = null;
                              if (t && k.without) await sendMessage(k.without, t.chatAction, t.fileContext, t.images, undefined, true, { keyAnswered: true });
                            }}
                            class="px-4 py-2 text-sm"
                          >
                            Send without it
                          </LiquidMetalButton>
                          <button
                            type="button"
                            data-testid="key-ask-send"
                            onClick$={async () => {
                              // In a session the message is still in the field: it
                              // is sent again from there.
                              if (k.session) {
                                chatState.error = null;
                                sessionKeyAnswered.value = true;
                                input.value = k.typed ?? input.value;
                                await handleSubmit();
                                return;
                              }
                              const t = chatState.pendingTurn;
                              chatState.error = null;
                              if (t) await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images, undefined, true, { keyAnswered: true });
                            }}
                            class={link}
                          >
                            Send
                          </button>
                          <button
                            type="button"
                            data-testid="key-ask-cancel"
                            onClick$={() => {
                              chatState.error = null;
                              chatState.pendingTurn = null;
                            }}
                            class={link}
                          >
                            Cancel
                          </button>
                        </div>
                      </div>
                    );
                  }

                  if (online?.code === "auth_required") {
                    return (
                      <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4">
                        <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-3">
                          Sign in to use online models
                        </p>
                        <p class="text-sm text-yellow-700 dark:text-yellow-300 mb-4">
                          Online models use your Flowsta identity, through Flowsta Vault on this computer. Offline models keep working without it.
                        </p>
                        <LiquidMetalButton onClick$={() => nav("/online-models")} class="px-4 py-2 text-sm">
                          Sign in
                        </LiquidMetalButton>
                      </div>
                    );
                  }
                  if (online?.code === "entitlement_required") {
                    return (
                      <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4">
                        <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-3">
                          Online models need a plan
                        </p>
                        <p class="text-sm text-yellow-700 dark:text-yellow-300 mb-4">
                          This device isn't on a plan yet. Plans are an optional paid service, and everything offline stays free.
                        </p>
                        <LiquidMetalButton onClick$={() => nav("/online-models")} class="px-4 py-2 text-sm">
                          See online models
                        </LiquidMetalButton>
                      </div>
                    );
                  }
                  if (online?.code === "allowance_exceeded" || online?.code === "overage_settlement_failed") {
                    return (
                      <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4">
                        <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-3">
                          {online.code === "allowance_exceeded"
                            ? "You've reached your monthly allowance"
                            : "An overage invoice is waiting"}
                        </p>
                        <p class="text-sm text-yellow-700 dark:text-yellow-300 mb-4">
                          {online.message ||
                            "Manage your plan in the browser to keep going."}
                        </p>
                        <div class="flex flex-wrap gap-2">
                          {/* The proxy names the unpaid invoice when there is one:
                              paying it is the direct way back, the dashboard the general one. */}
                          {typeof (online as { invoice_url?: unknown }).invoice_url === "string" && (
                            <LiquidMetalButton
                              onClick$={async () => {
                                const { openUrl } = await import("@tauri-apps/plugin-opener");
                                await openUrl((online as { invoice_url: string }).invoice_url);
                              }}
                              class="px-4 py-2 text-sm"
                            >
                              Pay the invoice
                            </LiquidMetalButton>
                          )}
                          <LiquidMetalButton
                            variant={typeof (online as { invoice_url?: unknown }).invoice_url === "string" ? "secondary" : undefined}
                            onClick$={async () => {
                              const { invoke } = await import("@tauri-apps/api/core");
                              const { openUrl } = await import("@tauri-apps/plugin-opener");
                              const url = await invoke<string>("flowsta_handoff_url").catch(() => null);
                              await openUrl(url ? url.split("?")[0] : "https://yourownai.net/dashboard/");
                            }}
                            class="px-4 py-2 text-sm"
                          >
                            Manage plan
                          </LiquidMetalButton>
                        </div>
                      </div>
                    );
                  }
                  if (online?.code === "context_exceeded") {
                    const c = online as {
                      need?: number;
                      have?: number;
                      model?: string;
                      aiId?: string;
                      aiLabel?: string;
                      aiModel?: string | null;
                      hasAttachment?: boolean;
                      medical?: boolean;
                    };
                    const medical = !!c.medical;
                    const modelLabel = (c.model ?? "this model").replace(/\.gguf$/i, "");
                    const aiMode = c.aiModel ?? "";
                    const pinned = !aiMode.startsWith("auto:");
                    const onlineOffline = aiMode === "auto:online-offline";
                    const entitled = lastKnownEntitled() === "yes";
                    const what = c.hasAttachment ? "the attachment" : "this conversation";
                    const need = Number(c.need ?? 0).toLocaleString();
                    const have = Number(c.have ?? 0).toLocaleString();
                    return (
                      <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4">
                        <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-1">
                          {pinned
                            ? `More than ${modelLabel} can read at once here`
                            : "Too long for any model on this device"}
                        </p>
                        <p class="text-sm text-yellow-700 dark:text-yellow-300 mb-4">
                          This turn needs about {need} tokens of reading room
                          {pinned ? `; ${modelLabel} is running with ${have}` : ""}, and no model on this
                          computer can make room for it.{" "}
                          {pinned
                            ? "Shorten it, or let Auto pick the roomiest model here."
                            : medical
                              ? "Health questions stay on your device, whatever the mode. Shorten it, or use a medical model with more room."
                              : entitled
                                ? onlineOffline
                                  ? `An online model can hold it - that means sending ${what} online.`
                                  : `This AI never goes online. Switching it to Auto - Online and Offline would let an online model take it - and send ${what} online.`
                                : c.hasAttachment
                                  ? "Try a smaller attachment."
                                  : "Start a new conversation, or shorten your message."}
                          {!pinned && !medical && !entitled && (
                            <>
                              {" "}
                              <a href="/online-models" class="font-medium underline">Online models</a> can hold more.
                              They are an optional paid service; everything offline stays free.
                            </>
                          )}
                        </p>
                        <div class="flex flex-col-reverse sm:flex-row sm:justify-end gap-2">
                          <LiquidMetalButton
                            variant="secondary"
                            onClick$={() => {
                              chatState.pendingTurn = null;
                              chatState.error = null;
                            }}
                            class="px-4 py-2 text-sm"
                          >
                            Dismiss
                          </LiquidMetalButton>
                          {pinned && (
                            <LiquidMetalButton
                              onClick$={async () => {
                                const t = chatState.pendingTurn;
                                chatState.pendingTurn = null;
                                chatState.error = null;
                                if (t) await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images, "auto:offline");
                              }}
                              class="px-4 py-2 text-sm"
                            >
                              Let Auto choose here
                            </LiquidMetalButton>
                          )}
                          {!pinned && !medical && onlineOffline && entitled && (
                            <LiquidMetalButton
                              onClick$={async () => {
                                const t = chatState.pendingTurn;
                                chatState.pendingTurn = null;
                                chatState.error = null;
                                if (t) await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images, undefined, true);
                              }}
                              class="px-4 py-2 text-sm"
                            >
                              Send it online
                            </LiquidMetalButton>
                          )}
                          {!pinned && !medical && !onlineOffline && entitled && (
                            <LiquidMetalButton
                              onClick$={async () => {
                                try {
                                  if (c.aiId) {
                                    await updateCustomAi(c.aiId, { model: "auto:online-offline" });
                                    selectedAi.value = {
                                      ...selectedAi.value,
                                      aiConfig: {
                                        ...selectedAi.value.aiConfig,
                                        model: "auto:online-offline",
                                      },
                                    };
                                  }
                                } catch (e) {
                                  console.warn("[Chat] switch-to-auto failed:", e);
                                }
                                const t = chatState.pendingTurn;
                                chatState.pendingTurn = null;
                                chatState.error = null;
                                if (t) await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images, undefined, true);
                              }}
                              class="px-4 py-2 text-sm"
                            >
                              Switch to Auto - Online and Offline and send
                            </LiquidMetalButton>
                          )}
                        </div>
                      </div>
                    );
                  }
                  if (online?.code === "online_unreachable") {
                    const o = online as {
                      offline?: boolean;
                      canSwitchAuto?: boolean;
                      aiId?: string;
                      aiLabel?: string;
                    };
                    return (
                      <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4">
                        <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-1">
                          {o.offline ? "You're offline" : "Can't reach the online service"}
                        </p>
                        <p class="text-sm text-yellow-700 dark:text-yellow-300 mb-4">
                          {o.offline
                            ? `${o.aiLabel} runs on an online model, so it needs an internet connection.${o.canSwitchAuto ? " Switch it to Auto and it'll answer offline now, and use the web again when you're back online." : ""}`
                            : "The online-model service is unreachable right now. Check your connection, or try again in a moment."}
                        </p>
                        <div class="flex flex-col-reverse sm:flex-row sm:justify-end gap-2">
                          <LiquidMetalButton
                            variant="secondary"
                            onClick$={async () => {
                              const t = chatState.pendingTurn;
                              chatState.pendingTurn = null;
                              chatState.error = null;
                              if (t) await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images);
                            }}
                            class="px-4 py-2 text-sm"
                          >
                            Try again
                          </LiquidMetalButton>
                          {o.canSwitchAuto && (
                            <LiquidMetalButton
                              onClick$={async () => {
                                try {
                                  if (o.aiId) {
                                    await updateCustomAi(o.aiId, { model: "auto:online-offline" });
                                    selectedAi.value = {
                                      ...selectedAi.value,
                                      aiConfig: {
                                        ...selectedAi.value.aiConfig,
                                        model: "auto:online-offline",
                                      },
                                    };
                                  }
                                } catch (e) {
                                  console.warn("[Chat] switch-to-auto failed:", e);
                                }
                                const t = chatState.pendingTurn;
                                chatState.pendingTurn = null;
                                chatState.error = null;
                                if (t) await sendMessage(t.userInput, t.chatAction, t.fileContext, t.images);
                              }}
                              class="px-4 py-2 text-sm"
                            >
                              Switch {o.aiLabel} to Auto
                            </LiquidMetalButton>
                          )}
                        </div>
                      </div>
                    );
                  }
                  // This computer can't do what was asked (a model too large
                  // for it, too slow to load, a graphics card the engine can't
                  // use, an OS the engine can't start on). Said plainly, with
                  // the offline way forward first and the online door second.
                  if (online?.code === "hardware_limit") {
                    const h = online as { title?: string; message?: string; offlineModels?: boolean; noDoor?: boolean };
                    return (
                      <div class="bg-yellow-50 dark:bg-yellow-900/30 border border-yellow-200 dark:border-yellow-700 rounded-lg p-4">
                        <p class="text-sm font-medium text-yellow-800 dark:text-yellow-200 mb-1">
                          {h.title ?? "This computer can't run that model"}
                        </p>
                        <p class={`text-sm text-yellow-700 dark:text-yellow-300 ${h.noDoor ? "mb-4" : "mb-2"}`}>{h.message}</p>
                        {!h.noDoor && <OnlineModelsDoor class="text-sm text-yellow-700 dark:text-yellow-300 mb-4" />}
                        <div class="flex flex-col-reverse sm:flex-row sm:justify-end gap-2">
                          <LiquidMetalButton
                            variant="secondary"
                            onClick$={() => {
                              chatState.pendingTurn = null;
                              chatState.error = null;
                            }}
                            class="px-4 py-2 text-sm"
                          >
                            Dismiss
                          </LiquidMetalButton>
                          {h.offlineModels && (
                            <LiquidMetalButton onClick$={() => nav("/setup")} class="px-4 py-2 text-sm">
                              Offline Models
                            </LiquidMetalButton>
                          )}
                        </div>
                      </div>
                    );
                  }
                  return (
                    <div class="text-red-500 p-2 rounded bg-red-100 dark:bg-red-900 dark:text-red-300">
                      Error: {online?.message || chatState.error}
                    </div>
                  );
                })()}
              </div>
            )}
          </div>

          {/* Side panel (code preview) — simple CSS flex layout with draggable divider */}
          {showSidePanel && sidePanelContent.value && (
            <>
              <div
                class="w-1 bg-[var(--border-subtle)] hover:bg-[var(--border-interactive)] transition-colors cursor-col-resize shrink-0"
                aria-label="Resize handle"
              />
              <div
                class="border-l border-[var(--border-subtle)] overflow-y-auto h-full"
                style={{ flex: "1 1 50%" }}
              >
                <CodePanel
                  codeString={sidePanelContent.value.codeString}
                  language={sidePanelContent.value.language}
                  theme={theme.value}
                  // The panel's own X - same effect as the message's Hide
                  // Code button, so either door closes it and Show Code
                  // reopens it.
                  onClose$={() => {
                    isSidePanelVisible.value = false;
                  }}
                  onOpenTerminal$={handleOpenTerminal}
                />
              </div>
            </>
          )}
        </main>
      </div>

      {/* Conversations drawer - every conversation is a place. */}
      <ConversationsDrawer
        open={conversationsOpen.value}
        items={conversationItems.value}
        loading={conversationsLoading.value}
        warming={conversationsWarming.value}
        arriving={historyArriving.value}

        onClose$={$(() => {
          conversationsOpen.value = false;
        })}
        onResume$={$((item: ConversationListItem) =>
          resumeConversation({
            hash: item.conversation.hash,
            agentKey: item.conversation.agent_key,
            aiId: item.aiId,
            title: item.title,
            source: item.conversation.source,
          }),
        )}
        onRename$={$((hash: string, title: string) => {
          setConversationTitleOverride(hash, title);
          conversationItems.value = conversationItems.value.map((i) =>
            i.conversation.hash === hash ? { ...i, title } : i,
          );
          lastConversation.value = readLastConversation();
        })}
      />

      {/* Opening a project without the Build add-on: one modal, one
          download, background install - the header icon shows progress. */}
      <ConfirmModal
        isOpen={installAsk.value}
        testId="projects-door"
        title={buildInstalling.value ? "Getting Projects ready" : "Projects need Your Own AI Build"}
        message={
          buildInstalling.value
            ? `Your Own AI Build is downloading (${buildInstallPercent.value}%). Your project opens by itself when it is in place.`
            : "Your AI can work in project folders once Your Own AI Build is installed - a free add-on, about 70 MB. Your project opens by itself when it is in place."
        }
        confirmLabel={buildInstalling.value ? "Keep chatting" : "Download now"}
        cancelLabel="Not now"
        onConfirm$={async () => {
          if (buildInstalling.value) {
            // Already on its way: the project still opens when it lands.
            installAsk.value = false;
            return;
          }
          buildInstalling.value = true;
          buildInstallPercent.value = 0;
          invoke("download_build_agent").catch(() => {
            buildInstalling.value = false;
          });
        }}
        onCancel$={() => {
          installAsk.value = false;
          pendingProject.value = null;
        }}
      />

      {/* Folder guard: the workspace opened, but this AI's model is a poor
          fit for agent work - offer the switch, never substitute quietly. */}
      <ConfirmModal
        isOpen={folderGuard.value !== null}
        title={`${folderGuard.value?.currentLabel ?? "This AI"} may struggle with project work`}
        message={
          // The offline fix first; online models after it, as the optional
          // paid service they are, or how to use them with a plan.
          (folderGuard.value?.offlineAuto
            ? `${folderGuard.value.currentLabel} is set to Offline Only, and none of your downloaded models can drive project work. Download a model marked "Agentic" from the Offline Models page.`
            : folderGuard.value?.offlineUncomfortable
              ? `${folderGuard.value.currentLabel} is set to Offline Only, and your project-capable models don't fit comfortably on this hardware, so project work may load very slowly or fail. A smaller model marked "Agentic" will work much better.`
            : folderGuard.value?.suggestion
              ? `${folderGuard.value.currentLabel}'s model isn't built for tool work, so project tasks may stall or fail. ${folderGuard.value.suggestion.label} can drive them properly - switch this project to ${folderGuard.value.suggestion.label}? To stay offline instead, pick a model marked "Agentic" on the Offline Models page.`
              : `${folderGuard.value?.currentLabel ?? "This AI"}'s model isn't built for tool work, so project tasks may stall or fail. Download a model marked "Agentic" from the Offline Models page.`) +
          (folderGuard.value?.suggestion
            ? ""
            : folderGuard.value?.planned
              ? " Or set this AI to Auto - Online and Offline to use your plan's online models."
              : " Online models can do it too; they are an optional paid service, and everything offline stays free.")
        }
        confirmLabel={
          folderGuard.value?.suggestion
            ? `Use ${folderGuard.value.suggestion.label}`
            : "OK"
        }
        cancelLabel={
          folderGuard.value?.suggestion
            ? `Keep ${folderGuard.value.currentLabel}`
            : "Keep going"
        }
        onConfirm$={async () => {
          const guard = folderGuard.value;
          folderGuard.value = null;
          if (guard?.suggestion) {
            selectedAi.value = guard.suggestion;
            await openFolder$(guard.path);
          }
        }}
        onCancel$={() => {
          folderGuard.value = null;
        }}
      />

      {/* An agent turn died on an overloaded online model: offer the next
          capable model for this session - an explicit switch, never a silent
          reroute. Accepting re-asks the failed question on the new model;
          the Agent setting itself stays unchanged. */}
      <ConfirmModal
        isOpen={agentState.overloadOffer !== null}
        title={`${agentState.overloadOffer?.failedName ?? "The model"} is overloaded right now`}
        message={`${agentState.overloadOffer?.failedName ?? "The model"}'s provider is refusing requests at the moment. Use ${agentState.overloadOffer?.altName ?? "another capable model"} for the rest of this session and ask again? Your Agent model setting stays as it is.`}
        confirmLabel={`Use ${agentState.overloadOffer?.altName ?? "the alternative"}`}
        cancelLabel="Not now"
        onConfirm$={async () => {
          await acceptOverloadOffer$();
        }}
        onCancel$={async () => {
          await dismissOverloadOffer$();
        }}
      />

      {/* Resumed a conversation that worked in another folder while the
          open project still has work running: ask before taking its place.
          With nothing running, the project opens at once (see the resume). */}
      <ConfirmModal
        isOpen={resumeFolderAsk.value !== null}
        title="Open this conversation's project?"
        message={`This conversation worked in ${
          resumeFolderAsk.value?.split(/[\\/]/).filter(Boolean).pop() ?? "a folder"
        }. Your AI is still working in the project that is open. Open this conversation's project in its place?`}
        confirmLabel="Open project"
        cancelLabel="Just read"
        onConfirm$={async () => {
          const folder = resumeFolderAsk.value;
          resumeFolderAsk.value = null;
          if (!folder) return;
          if (!buildInstalled.value) {
            installAsk.value = true;
            return;
          }
          await openFolder$(folder);
        }}
        onCancel$={() => {
          resumeFolderAsk.value = null;
        }}
      />


      {/* The conversation's project folder is on another of the person's
          computers: point at it here, or read without it. */}
      <ConfirmModal
        isOpen={folderElsewhere.value !== null}
        title={folderElsewhere.value?.wrong ? "That folder is another project" : "This project's folder is not on this computer"}
        message={folderElsewhere.value?.wrong ? `${projectName(folderElsewhere.value.wrong)} is not the project this conversation worked in, so nothing was opened. Choose the folder that holds it on this computer, or read the conversation without it.` : `This conversation worked in the folder ${folderElsewhere.value?.path ?? ""}${
          folderElsewhere.value?.device ? ` on ${folderElsewhere.value.device}` : " on another of your computers"
        }. Files do not travel between your computers yet. If you have the project here too, choose its folder to keep building. You can read the conversation either way.`}
        confirmLabel="Choose its folder on this computer"
        cancelLabel="Read without the folder"
        onConfirm$={async () => {
          const ask = folderElsewhere.value;
          folderElsewhere.value = null;
          if (!ask) return;
          if (!buildInstalled.value) {
            installAsk.value = true;
            return;
          }
          try {
            const got = await chooseProjectFolder(ask.project);
            if (!got) return;
            if (!got.same) {
              folderElsewhere.value = { ...ask, wrong: got.folder };
              return;
            }
            rememberConversationFolder(ask.hash, got.folder);
            await openFolder$(got.folder);
          } catch (err) {
            console.error("[ChatPage] Folder picker error:", err);
          }
        }}
        onCancel$={() => {
          const ask = folderElsewhere.value;
          folderElsewhere.value = null;
          if (ask) rememberReadWithoutFolder(ask.hash);
        }}
      />

      {/* Closing the folder mid-task is the one destructive gesture here -
          confirm it. Idle closes never see this. */}
      <ConfirmModal
        isOpen={showCloseFolderConfirm.value}
        title="Stop the agent?"
        message="The agent is still working. Stop it and close the project? Changes already made stay on disk."
        confirmLabel="Stop & close"
        cancelLabel="Keep working"
        variant="danger"
        onConfirm$={async () => {
          showCloseFolderConfirm.value = false;
          await closeFolder$();
        }}
        onCancel$={() => {
          showCloseFolderConfirm.value = false;
        }}
      />

    </div>
  );
});

export const head: DocumentHead = {
  title: "Chat - Your Own AI",
};
