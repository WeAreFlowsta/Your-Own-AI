import type { NextTime } from "../utils/projectAsks";
import type { InstructionsGiven } from "../utils/projectInstructions";
import { MemoryQuestions } from './memory/MemoryQuestions';
import { component$, type Signal, type QRL, $ } from '@builder.io/qwik';
import { ChatMessage as ChatMessageComponent } from './ChatMessage';
import { Message } from '../types';

interface ConversationViewProps {
  messages: Message[];
  messagesEndRef: Signal<HTMLDivElement | undefined>;
  /** Answer an agent permission ask (folder open, by ACP request id). */
  onPermissionRespond$?: QRL<(requestId: number, decision: 'allow' | 'reject', next?: NextTime) => void>;
  /** The pending permission card reporting its viewport visibility. */
  onPermissionOffscreen$?: QRL<(offscreen: boolean) => void>;
  /** The request whose card is shown above the message box: the work log
   *  shows a quiet line for it, not a second card. */
  permissionBelow?: number | null;
  /** Run a suggested command in the user's own terminal. */
  onOpenTerminal$?: QRL<(command: string) => void>;
  /** Live retry text for the active agent turn. */
  agentRetryStatus?: string;
  agentWaitingOn?: string;
  /** The open project folder, for the rail header while working. */
  agentFolderName?: string;
  agentHelpers?: { device: number; online: number };
  agentRulesFile?: InstructionsGiven | null;
  /** Undo the file changes of a finished agent turn. */
  onUndoTurn$?: QRL<(messageId: string) => void>;
  /** True while a folder-agent turn is streaming. Reserves scroll space once
   *  for the whole turn (agent bubbles skip the per-bubble reservation), so
   *  the question can anchor to the top without the view bouncing as
   *  activity cards and text segments arrive. */
  agentStreaming?: boolean;
  /** Marks the end of real content (before the turn spacer) - the
   *  follow-the-tip scroll keeps this in view while an agent turn works. */
  tipRef?: Signal<HTMLDivElement | undefined>;
  /** The reply that ends with the offer to look further, if any. */
  furtherFor?: string;
  retry$: QRL<(id: string, target?: 'online' | 'device' | 'alt' | 'tools' | 'web-once' | 'web-on' | 'web-never' | 'build-install' | 'build-dismiss' | 'build-never' | 'dig-deeper' | 'look-further' | 'more-detail') => void>;
  canRouteOnline: boolean;
  /** This AI carries tools: a direct reply offers "Answer again with tools". */
  canUseTools?: boolean;
  onGround$?: QRL<(id: string) => void>;
  scrollToBottom$: QRL<(behavior?: ScrollBehavior) => void>;
  setSidePanelContent$: QRL<(content: { messageId: string; codeString: string; language: string; } | null) => void>;
  isDesktop: boolean;
  theme: 'light' | 'dark';
  isSidePanelVisible: boolean;
  setIsSidePanelVisible$: QRL<(isVisible: boolean) => void>;
  sidePanelContent: { messageId: string; codeString: string; language: string; } | null;
  isModelLoading: boolean;
  /** The conversation opened on its newest messages while the rest is
   *  still being read onto this computer. */
  earlierBeingRead?: boolean;
}

export default component$<ConversationViewProps>(({
  messages,
  earlierBeingRead,
  furtherFor,
  messagesEndRef,
  onPermissionRespond$,
  onPermissionOffscreen$,
  permissionBelow,
  onOpenTerminal$,
  agentRetryStatus,
  agentWaitingOn,
  agentFolderName,
  agentHelpers,
  agentRulesFile,
  onUndoTurn$,
  agentStreaming,
  tipRef,
  retry$,
  canRouteOnline,
  canUseTools,
  onGround$,
  scrollToBottom$,
  setSidePanelContent$,
  isDesktop,
  theme,
  isSidePanelVisible,
  setIsSidePanelVisible$,
  sidePanelContent,
  isModelLoading,
}) => {
  return (
    <div class="max-w-4xl mx-auto w-full space-y-4">
      {earlierBeingRead && (
        <p class="text-center text-xs text-[var(--text-muted)]" data-testid="earlier-being-read">
          Earlier messages are still being read. They appear here when ready.
        </p>
      )}
      {messages.map((message, index) => (
        <ChatMessageComponent
          key={message.id}
          message={message}
          isLast={index === messages.length - 1}
          offerFurther={!!furtherFor && message.id === furtherFor}
          onPermissionRespond$={onPermissionRespond$}
          onPermissionOffscreen$={onPermissionOffscreen$}
          permissionBelow={permissionBelow}
          onOpenTerminal$={onOpenTerminal$}
          agentRetryStatus={agentRetryStatus}
          agentWaitingOn={agentWaitingOn}
          agentFolderName={agentFolderName}
          agentHelpers={agentHelpers}
          agentRulesFile={agentRulesFile}
          onUndoTurn$={onUndoTurn$}
          onRetry$={message.id ? $(() => retry$(message.id!)) : undefined}
          onRouteRetry$={message.id ? $((target: 'online' | 'device' | 'alt' | 'tools' | 'web-once' | 'web-on' | 'web-never' | 'build-install' | 'build-dismiss' | 'build-never' | 'dig-deeper' | 'look-further' | 'more-detail') => retry$(message.id!, target)) : undefined}
          canRouteOnline={canRouteOnline}
          canUseTools={canUseTools}
          onGround$={message.groundingSource && message.id ? $(() => onGround$?.(message.id!)) : undefined}
          onScrollNeeded$={scrollToBottom$}
          aiLabel={message.aiLabel}
          turnAiId={message.role === 'user' ? (messages[index + 1]?.role === 'assistant' ? messages[index + 1].model : messages.slice(0, index).reverse().find((m) => m.role === 'assistant')?.model) : message.model}
          turnAiName={message.role === 'user' ? (messages[index + 1]?.role === 'assistant' ? messages[index + 1].aiLabel : undefined) : message.aiLabel}
          aiImageUrl={message.aiImageUrl}
          setSidePanelContent$={setSidePanelContent$}
          isDesktop={isDesktop}
          theme={theme}
          isSidePanelVisible={isSidePanelVisible}
          setIsSidePanelVisible$={setIsSidePanelVisible$}
          sidePanelContent={sidePanelContent}
          isModelLoading={isModelLoading}
        />
      ))}
      {/* Asked after the turn is answered, and never in its way. */}
      {messages.length > 0 && !messages[messages.length - 1].isLoading && <MemoryQuestions limit={1} />}
      {/* End of real content - the follow-the-tip target. */}
      <div ref={tipRef} />
      {/* Turn-scoped scroll reservation for agent turns (see agentStreaming). */}
      {agentStreaming && <div style={{ minHeight: '100vh' }} />}
      <div ref={messagesEndRef} />
    </div>
  );
});
