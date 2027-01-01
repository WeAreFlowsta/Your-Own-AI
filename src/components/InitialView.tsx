import { UpdateLine } from "./memory/UpdateLine";
import { FirstTime } from "./project/FirstTime";
import { BringsCard, type BringsCardProps } from './project/BringsCard';
import { component$, useSignal, useVisibleTask$, type QRL, type Signal } from '@builder.io/qwik';
import { LookalikeCard } from "./LookalikeCard";
import CudaOfferCallout from './CudaOfferCallout';
import HelperModelOfferCallout from './HelperModelOfferCallout';
import GpuFallbackCallout from './GpuFallbackCallout';
import EngineCannotStartCallout from './EngineCannotStartCallout';
import { ChatInputBar } from './ChatInputBar';
import { SelectedAiModel, ChatAction, AttachedFile, AttachedImage, UserDefinedAI } from '../types';
import type { AgentPermissionMode } from '../utils/agentPermissions';

interface InitialViewProps {
  input: Signal<string>;
  handleSubmit$: QRL<() => void>;
  isLoading: boolean;
  currentPlaceholder: string;
  selectedAi: SelectedAiModel;
  setSelectedAi$: QRL<(ai: SelectedAiModel) => void>;
  dynamicModelOptions: SelectedAiModel[];
  getDisplayImageUrl$: QRL<(model: SelectedAiModel | undefined) => string | undefined>;
  currentSelectedOptionInListbox: SelectedAiModel | undefined;
  selectedAction: ChatAction;
  setSelectedAction$: QRL<(action: ChatAction) => void>;
  attachedFiles: Signal<AttachedFile[]>;
  attachedImages: Signal<AttachedImage[]>;
  contextWindowSize: number;
  contextCeiling: number;
  onAttachFiles$: QRL<(paths: string[]) => void>;
  /** Open a folder for this conversation (Build agent). */
  onOpenFolder$?: QRL<(path: string) => void>;
  /** The open project's folder, when one is open. */
  brings?: BringsCardProps;
  /** The tools-and-skills chip beside the model chip - same as in the chat. */
  carry?: { buildInstalled: boolean; installing?: boolean; installPercent?: number; permissionMode?: AgentPermissionMode; live?: boolean };
  onCarryChanged$?: QRL<(patch: Partial<UserDefinedAI>) => void>;
  onToolsPermission$?: QRL<(mode: AgentPermissionMode) => void>;
  onToolsAction$?: QRL<(action: "install-projects" | "manage") => void>;
  /** Quiet continuity line: the last conversation, one click to re-enter. */
  lastConversationTitle?: string;
  /** The resume's visible state: opening (conductor + first read) or
   *  polling through the launch records warmup. */
  continueState?: 'idle' | 'opening' | 'warming' | 'arriving';
  /** While 'arriving': what the conversation is waiting for, and what makes
   *  it open (two short lines). */
  continueNote?: { what: string; then: string; partial: boolean } | null;
  /** A partly arrived conversation: open the part that is here now. */
  onOpenPartial$?: QRL<() => void>;
  onContinueLast$?: QRL<() => void>;
  theme: 'light' | 'dark';
}

export default component$<InitialViewProps>((props) => {
  // Appearance: the Continue link under the ask box (Settings > Appearance).
  const showContinueLast = useSignal(true);
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    try {
      showContinueLast.value = localStorage.getItem('showContinueLast') !== 'false';
    } catch { /* no storage */ }
    const onSettings = (e: Event) => {
      const detail = (e as CustomEvent).detail;
      if (detail && 'showContinueLast' in detail) showContinueLast.value = !!detail.showContinueLast;
    };
    window.addEventListener('settingsChanged', onSettings);
    cleanup(() => window.removeEventListener('settingsChanged', onSettings));
  });
  return (
    <div class="w-full max-w-4xl mx-auto">
      <ChatInputBar
        input={props.input}
        handleSubmit$={props.handleSubmit$}
        isLoading={props.isLoading}
        currentPlaceholder={props.currentPlaceholder}
        selectedAi={props.selectedAi}
        setSelectedAi$={props.setSelectedAi$}
        dynamicModelOptions={props.dynamicModelOptions}
        getDisplayImageUrl$={props.getDisplayImageUrl$}
        currentSelectedOptionInListbox={props.currentSelectedOptionInListbox}
        selectedAction={props.selectedAction}
        setSelectedAction$={props.setSelectedAction$}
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
        theme={props.theme}
      />
      {props.brings && !props.isLoading && (
        <BringsCard {...props.brings}>
          <FirstTime folder={props.brings.folder} />
        </BringsCard>
      )}
      {/* The Continue line is the person's choice; the opening note is not:
          a conversation chosen from the drawer takes seconds to land, and
          with Continue off the view sat silent meanwhile (field, 2026-09-25). */}
      {(showContinueLast.value || (!!props.continueState && props.continueState !== 'idle')) &&
        props.lastConversationTitle &&
        props.onContinueLast$ && (
        <div class="mt-3 text-center">
          <button
            onClick$={props.onContinueLast$}
            data-testid="continue-last"
            class="inline-flex items-center gap-2 text-sm text-[var(--text-muted)] hover:text-[var(--text-secondary)]"
            disabled={!!props.continueState && props.continueState !== 'idle'}
          >
            {props.continueState === 'arriving' && props.continueNote ? (
              <span class="inline-flex flex-col items-center gap-1" data-testid="conversation-arriving">
                <span class="inline-flex items-center gap-2">
                  <span class="inline-block h-3 w-3 rounded-full border-2 border-[var(--border-subtle)] border-t-[var(--text-secondary)] animate-spin" />
                  {props.continueNote.what}
                </span>
                <span class="text-xs">{props.continueNote.then}</span>
              </span>
            ) : props.continueState === 'warming' ? (
              // One run of text with the spinner inside it: when a long
              // title wraps, the spinner stays beside the first word and is
              // not left alone at the edge.
              <span class="text-center">
                <span class="mr-2 inline-block h-3 w-3 rounded-full border-2 border-[var(--border-subtle)] border-t-[var(--text-secondary)] align-[-1px] animate-spin" />
                Your records are warming up - opening "{props.lastConversationTitle}" in a moment
              </span>
            ) : props.continueState === 'opening' ? (
              // One run of text with the spinner inside it: when a long
              // title wraps, the spinner stays beside the first word and is
              // not left alone at the edge.
              <span class="text-center">
                <span class="mr-2 inline-block h-3 w-3 rounded-full border-2 border-[var(--border-subtle)] border-t-[var(--text-secondary)] align-[-1px] animate-spin" />
                Opening "{props.lastConversationTitle}"..
              </span>
            ) : (
              <>&#8635; Continue: {props.lastConversationTitle}</>
            )}
          </button>
          {props.continueState === 'arriving' && props.continueNote?.partial && props.onOpenPartial$ && (
            <div class="mt-1">
              <button
                onClick$={props.onOpenPartial$}
                data-testid="open-partial"
                class="text-xs underline text-[var(--text-muted)] hover:text-[var(--text-secondary)]"
              >
                Open what is here
              </button>
            </div>
          )}
        </div>
      )}
      <UpdateLine class="mt-6 text-left" />
      <LookalikeCard />
      <EngineCannotStartCallout />
      <GpuFallbackCallout />
      {/* One offer slot: NVIDIA engine first, then the helper model - rules in utils/homeOffers.ts */}
      <CudaOfferCallout />
      <HelperModelOfferCallout />
    </div>
  );
});
