import { component$, useSignal, useVisibleTask$, type Signal, type QRL, $ } from '@builder.io/qwik';
import type { AgentPermissionMode } from '../utils/agentPermissions';
import type { UserDefinedAI, AgentPermission } from '../types';
import { AgentPermissionCard } from './AgentPermissionCard';
import InitialView from './InitialView';
import ConversationView from './ConversationView';
import SelectionRemember from './SelectionRemember';
import { ChatInputBar, type ReplyOffer } from './ChatInputBar';
import { LOOK_FURTHER } from '../utils/openOffer';
import { lastKnownEntitled } from '../utils/entitlement';
import { Message, SelectedAiModel, ChatAction, AttachedFile, AttachedImage } from '../types';

type SidePanelContent = { messageId: string; codeString: string; language: string; } | null;

interface ChatContainerProps {
  messages: Message[];
  messagesEndRef: Signal<HTMLDivElement | undefined>;
  retry$: QRL<(id: string, target?: 'online' | 'device' | 'alt' | 'tools' | 'web-once' | 'web-on' | 'web-never' | 'live-online' | 'live-use-online' | 'live-never' | 'project-online' | 'project-local' | 'project-never' | 'build-install' | 'build-dismiss' | 'build-never' | 'dig-deeper' | 'look-further') => void>;
  canRouteOnline: boolean;
  canUseTools?: boolean;
  onGround$?: QRL<(id: string) => void>;
  scrollToBottom$: QRL<(behavior?: ScrollBehavior) => void>;
  input: Signal<string>;
  handleSubmit$: QRL<() => void>;
  isLoading: boolean;
  /** The AI selector stays put: a chat reply runs at the app root and the
   *  person may switch AI meanwhile; an agent turn holds its session. */
  aiSwitchLocked?: boolean;
  stopChat$: QRL<() => void>;
  currentPlaceholder: string;
  /** The open conversation cannot take a message yet (see ContentEditor). */
  readOnlyReason?: string;
  selectedAi: Signal<SelectedAiModel>;
  dynamicModelOptions: SelectedAiModel[];
  currentSelectedOptionInListbox: SelectedAiModel | undefined;
  selectedAction: Signal<ChatAction>;
  sidePanelContent: Signal<SidePanelContent>;
  isDesktop: boolean;
  isSidePanelVisible: Signal<boolean>;
  theme: 'light' | 'dark';
  isModelLoading: boolean;
  // Desktop-specific props
  currentModel: string | null;
  onDownloadModel$: QRL<() => void>;
  onNewQuestion$: QRL<() => void>;
  // File context
  attachedFiles: Signal<AttachedFile[]>;
  attachedImages: Signal<AttachedImage[]>;
  contextWindowSize: number;
  contextCeiling: number;
  onAttachFiles$: QRL<(paths: string[]) => void>;
  // Folder (Build agent) session
  onPermissionRespond$?: QRL<(requestId: number, decision: 'allow' | 'reject', always: boolean) => void>;
  onPermissionOffscreen$?: QRL<(offscreen: boolean) => void>;
  /** True while a permission card is pending AND scrolled out of view. */
  showPermissionPill?: boolean;
  /** The permission the agent is waiting on right now. It is shown above
   *  the input field - where the person is - so answering never needs a
   *  scroll or a click (field, 2026-09-24). The rail keeps its own card as the
   *  record of the decision. */
  pendingPermission?: AgentPermission | null;
  /** True while a folder-agent turn is streaming (turn-scoped scroll space). */
  agentStreaming?: boolean;
  /** Passed to the input bar: the tools this AI carries, and the one thing in the way if any. */
  carry?: { buildInstalled: boolean; installing?: boolean; installPercent?: number; permissionMode?: AgentPermissionMode; live?: boolean };
  onCarryChanged$?: QRL<(patch: Partial<UserDefinedAI>) => void>;
  onToolsPermission$?: QRL<(mode: AgentPermissionMode) => void>;
  onToolsAction$?: QRL<(action: "install-projects" | "manage") => void>;
  /** Current agent activity ("Reading config.mjs..") for the live pill. */
  liveStatus?: string;
  /** Jump to the pending permission card (pill click). */
  onPermissionJump$?: QRL<() => void>;
  /** Open a folder for this conversation (Build agent). */
  onOpenFolder$?: QRL<(path: string) => void>;
  /** Run a suggested command in the user's own terminal. */
  onOpenTerminal$?: QRL<(command: string) => void>;
  /** Live retry text for the active agent turn. */
  agentRetryStatus?: string;
  agentWaitingOn?: string;
  agentFolderName?: string;
  agentHelpers?: { device: number; online: number };
  agentRulesFile?: { name: string; lines: number } | null;
  /** Undo the file changes of a finished agent turn. */
  onUndoTurn$?: QRL<(messageId: string) => void>;
  /** Hero continuity line: the last conversation, one click to re-enter. */
  lastConversationTitle?: string;
  continueState?: "idle" | "opening" | "warming" | "arriving";
  continueNote?: { what: string; then: string; partial: boolean } | null;
  /** A long conversation opened on its newest messages, the rest still being read. */
  earlierBeingRead?: boolean;
  onOpenPartial$?: QRL<() => void>;
  onContinueLast$?: QRL<() => void>;
}

// QRL helper: get display image URL from model (inlined, not passed as prop)
const getDisplayImageUrl$ = $((model: SelectedAiModel | undefined): string | undefined => {
  return model?.imageUrl || undefined;
});

export default component$<ChatContainerProps>((props) => {
  const { messages } = props;

  // Follow-the-tip scroll for agent turns. The view tracks the newest
  // output while the user is "attached"; scrolling up detaches instantly
  // (the tip leaving the viewport is the signal - no programmatic-scroll
  // bookkeeping needed); scrolling back until the tip is visible
  // re-attaches. Normal chat is untouched: everything gates on
  // agentStreaming.
  const tipRef = useSignal<HTMLDivElement>();
  const tipAttached = useSignal(true);

  const tipBelowFold = $((): { below: boolean; el: HTMLDivElement } | null => {
    const el = tipRef.value;
    const container = el?.closest('.overflow-y-auto') as HTMLElement | null;
    if (!el || !container) return null;
    const below =
      el.getBoundingClientRect().top > container.getBoundingClientRect().bottom + 4;
    return { below, el };
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    track(() => props.messages);
    const streaming = track(() => props.agentStreaming);
    if (!streaming) {
      tipAttached.value = true; // reset for the next turn
      return;
    }
    if (!tipAttached.value) return;
    // A turn that JUST started has nothing to follow - the pearl idles right
    // under the question, and the send anchor owns the view. On narrow
    // screens the wrapped question pushes the pearl below the fold, and
    // following it here yanked the question straight back off the top.
    // Follow only once there is real progress to track.
    const last = props.messages[props.messages.length - 1];
    if (last?.agentTurn && !(last.agentLog ?? []).length && !last.content) return;
    requestAnimationFrame(async () => {
      const tip = await tipBelowFold();
      if (tip?.below) tip.el.scrollIntoView({ behavior: 'auto', block: 'end' });
    });
  });

  const handleScroll = $(async () => {
    if (!props.agentStreaming) return;
    const tip = await tipBelowFold();
    if (tip) tipAttached.value = !tip.below;
  });

  const jumpToTip = $(() => {
    tipAttached.value = true;
    // The rail's own scroller (Detailed while working) jumps to its newest
    // row too, or the page lands on the pearl with the rows still hidden.
    window.dispatchEvent(new CustomEvent("yoai-rail-jump"));
    tipRef.value?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  });

  // Create QRL setters from signals for child components that expect QRL callbacks
  const setSelectedAi$ = $((ai: SelectedAiModel) => { props.selectedAi.value = ai; });
  const setSelectedAction$ = $((action: ChatAction) => { props.selectedAction.value = action; });
  const setSidePanelContent$ = $((content: { messageId: string; codeString: string; language: string; } | null) => { props.sidePanelContent.value = content; });
  const setIsSidePanelVisible$ = $((v: boolean) => { props.isSidePanelVisible.value = v; });

  // The one offer for the last reply, shown above the composer - never
  // under the reply, never two at once. Web off outranks the
  // rest: the person asked for a page and got an answer without it. Live
  // information the AI could not look up comes next (Offline Only, or no
  // plan: the answer may be out of date).
  const lastReply = messages[messages.length - 1];
  // The project-model offer can arrive while the turn still runs (a second
  // failed step): it shows at once, and its online button stops the turn.
  const replyOffer: ReplyOffer | null =
    lastReply?.role === 'assistant' && lastReply.projectOffer
      ? { messageId: lastReply.id, kind: 'project-model', ...lastReply.projectOffer }
    : !props.isLoading && lastReply?.role === 'assistant' && !lastReply.isLoading && !!lastReply.content
      ? lastReply.needsWeb
        ? { messageId: lastReply.id, kind: 'web-off', needsWeb: lastReply.needsWeb }
        : lastReply.projectOffer
          ? { messageId: lastReply.id, kind: 'project-model', ...lastReply.projectOffer }
        : lastReply.liveOffer
          ? { messageId: lastReply.id, kind: 'live-info', plan: (() => { try { return lastKnownEntitled() === 'yes'; } catch { return false; } })() }
          : lastReply.digDeeper
            ? { messageId: lastReply.id, kind: 'dig-deeper', pages: lastReply.sources?.length ?? 0 }
            : lastReply.buildOffer
              ? { messageId: lastReply.id, kind: 'build' }
              : lastReply.lookFurther
                ? { messageId: lastReply.id, kind: 'look-further', say: LOOK_FURTHER.say }
                : null
      : null;

  // Show InitialView when there are no messages
  // (WelcomeModal handles first-time setup, banner handles errors when submitting without models)
  if (messages.length === 0) {
    return (
      <div class="flex-1 flex flex-col justify-center p-4">
        <InitialView
          input={props.input}
          handleSubmit$={props.handleSubmit$}
          isLoading={props.isLoading}
          currentPlaceholder={props.currentPlaceholder}
          selectedAi={props.selectedAi.value}
          setSelectedAi$={setSelectedAi$}
          dynamicModelOptions={props.dynamicModelOptions}
          getDisplayImageUrl$={getDisplayImageUrl$}
          currentSelectedOptionInListbox={props.currentSelectedOptionInListbox}
          selectedAction={props.selectedAction.value}
          setSelectedAction$={setSelectedAction$}
          attachedFiles={props.attachedFiles}
          attachedImages={props.attachedImages}
          contextWindowSize={props.contextWindowSize}
          contextCeiling={props.contextCeiling}
          onAttachFiles$={props.onAttachFiles$}
          onOpenFolder$={props.onOpenFolder$}
          carry={props.carry}
          onCarryChanged$={props.onCarryChanged$}
          onToolsPermission$={props.onToolsPermission$}
          onToolsAction$={props.onToolsAction$}
          lastConversationTitle={props.lastConversationTitle}
          continueState={props.continueState}
            continueNote={props.continueNote}
            onOpenPartial$={props.onOpenPartial$}
          onContinueLast$={props.onContinueLast$}
          theme={props.theme}
        />
      </div>
    );
  }

  return (
    <div class="flex-1 flex flex-col min-h-0">
      {/* Global select-to-remember chip (one listener; no per-message chrome). */}
      <SelectionRemember />
      <div class="flex-1 overflow-y-auto p-4 scroll-smooth relative" onScroll$={handleScroll}>
        <ConversationView
          messages={props.messages}
          messagesEndRef={props.messagesEndRef}
          earlierBeingRead={props.earlierBeingRead}
          onPermissionRespond$={props.onPermissionRespond$}
          onPermissionOffscreen$={props.onPermissionOffscreen$}
          onOpenTerminal$={props.onOpenTerminal$}
          agentRetryStatus={props.agentRetryStatus}
          agentWaitingOn={props.agentWaitingOn}
          agentFolderName={props.agentFolderName}
          agentHelpers={props.agentHelpers}
          agentRulesFile={props.agentRulesFile}
          onUndoTurn$={props.onUndoTurn$}
          agentStreaming={props.agentStreaming}
          tipRef={tipRef}
          retry$={props.retry$}
          canRouteOnline={props.canRouteOnline}
          canUseTools={props.canUseTools}
          onGround$={props.onGround$}
          scrollToBottom$={props.scrollToBottom$}
          setSidePanelContent$={setSidePanelContent$}
          isDesktop={props.isDesktop}
          theme={props.theme}
          isSidePanelVisible={props.isSidePanelVisible.value}
          setIsSidePanelVisible$={setIsSidePanelVisible$}
          sidePanelContent={props.sidePanelContent.value}
          isModelLoading={props.isModelLoading}
        />
      </div>
      {/* Floating live pill. Permission takes precedence (the trust surface
          must never sit unseen); otherwise, while the user is scrolled away
          from a working turn's tip, it carries the current action and jumps
          back on click. */}
      {((props.showPermissionPill && !props.pendingPermission) ||
        (props.agentStreaming && !tipAttached.value)) && (
        <div class="relative">
          <button
            onClick$={props.showPermissionPill ? props.onPermissionJump$ : jumpToTip}
            class="absolute -top-12 left-1/2 -translate-x-1/2 z-10 px-4 py-1.5 rounded-full border border-[var(--border-primary)] bg-[var(--bg-card)] text-sm text-[var(--text-primary)] shadow-lg hover:bg-[var(--bg-dropdown-hover)] whitespace-nowrap max-w-[70%] overflow-hidden text-ellipsis"
          >
            {props.showPermissionPill
              ? 'Permission needed'
              : props.liveStatus || 'Working..'}{' '}
            &darr;
          </button>
        </div>
      )}
      <div class="shrink-0 px-4 py-2 sm:py-4 border-t border-[var(--border-subtle)]" data-bottom-bar>
        {props.pendingPermission && (
          <div class="mx-auto mb-3 w-full max-w-3xl">
            <AgentPermissionCard
              key={`composer-perm-${props.pendingPermission.requestId}`}
              permission={props.pendingPermission}
              onRespond$={
                props.onPermissionRespond$ &&
                // eslint-disable-next-line qwik/valid-lexical-scope
                ((decision: 'allow' | 'reject', always: boolean) =>
                  props.onPermissionRespond$!(props.pendingPermission!.requestId, decision, always))
              }
            />
          </div>
        )}
        <ChatInputBar
          carry={props.carry}
          onCarryChanged$={props.onCarryChanged$}
          onToolsPermission$={props.onToolsPermission$}
          onToolsAction$={props.onToolsAction$}
          input={props.input}
          handleSubmit$={props.handleSubmit$}
          isLoading={props.isLoading}
          aiSwitchLocked={props.aiSwitchLocked}
          replyOffer={replyOffer}
          onReplyOffer$={props.retry$}
          stopChat$={props.stopChat$}
          currentPlaceholder={props.currentPlaceholder}
          readOnlyReason={props.readOnlyReason}
          selectedAi={props.selectedAi.value}
          setSelectedAi$={setSelectedAi$}
          dynamicModelOptions={props.dynamicModelOptions}
          getDisplayImageUrl$={getDisplayImageUrl$}
          currentSelectedOptionInListbox={props.currentSelectedOptionInListbox}
          isBottomBar={true}
          selectedAction={props.selectedAction.value}
          setSelectedAction$={setSelectedAction$}
          attachedFiles={props.attachedFiles}
          attachedImages={props.attachedImages}
          contextWindowSize={props.contextWindowSize}
          contextCeiling={props.contextCeiling}
          onAttachFiles$={props.onAttachFiles$}
          onOpenFolder$={props.onOpenFolder$}
          theme={props.theme}
        />
      </div>
    </div>
  );
});
