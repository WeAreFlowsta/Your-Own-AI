/**
 * useChat Hook (Qwik)
 *
 * Manages chat state and interactions with local AI models.
 * Handles streaming responses and personality system prompts.
 *
 * In Qwik, state is held in a useStore and actions are $() QRLs.
 * flushSync is not needed - Qwik signals auto-update the DOM.
 */

import { placesFrom } from "../utils/messageOrder";
import { personAsked } from "../utils/personAsking";
import { LOOK_FURTHER, takesOffer } from "../utils/openOffer";
import { onlyADateLine, opensWithADateLine, withAPlainCitation } from "../utils/memoryDateLine";
import { hearInstruction } from "../utils/ruleOffers";
import { whereWords } from "../utils/givenLine";
import { invoke } from "@tauri-apps/api/core";
import { firstModelInFlight, setHeldTurn } from "../utils/firstModel";
import { skillsPromptBlock } from "../utils/skills";
import { wireSampling } from "../utils/sampling";
import { activeSkills, activeTools } from "../utils/carry";
import { useStore, useSignal, useVisibleTask$, $, noSerialize, type Signal, type NoSerialize } from "@builder.io/qwik";
import type { Message, ChatMessage, SelectedAiModel, ChatAction, TurnMode, LibraryDocGiven } from "../types";
import { v4 as uuidv4 } from "uuid";
import {
  startConversation,
  recordMessage,
  recordGroundingAnnotation,
} from "../utils/holochainTranscripts";
import { uiLog } from "../utils/uiLog";
import { beginTurn, updateTurn, endTurn, dropTurn, getTurn, liveTurnFor, abortTurn, requestBoundary, engineHolder, waitForEngine } from "../utils/turns";
import { nameFromCue } from "../utils/nameCue";
import { groundDocument, type GroundedSource } from "../utils/grounding";
import { addAuthoredFact, memoryForTurn, type TurnMemory, type ReplyLine, loadDocumentContextUsed, followUpQuery, replyGaveFromMemory, memoryLine, RECALL_BEST_FOR_PAGE_QUESTION } from "../utils/memory";
import { assembleUserTurn } from "../utils/turnWire";
import { boundaryIndex } from "../utils/replyBoundary";
import { llamaServerApi } from "../utils/llamaServerApi";
import {
  getDispositionPrompt,
  MORE_DETAIL,
  MORE_DETAIL_ASK,
  lengthAsk,
  getModePrompt,
  getTurnModeFromAction,
} from "../utils/responseLengthPrompts";
import { classifyTurnMode, codeKeywordHint } from "../utils/turnModeClassifier";
import { resolveRoutingSignals, type RoutingTask } from "../utils/routingTaskClassifier";
import { responseLengthOptions, lengthSetting } from "../data/response-lengths";
import { getArchetypeById } from "../data/bundled-archetypes";
import { MISSION_CORE } from "../data/missionCore";
import { extractOnlineError, providerErrorCode, providerErrorText, FALLBACK_CODES } from "../utils/onlineErrors";
import { canAnswerOnline } from "../utils/memorySent";
import { personaForTurn } from "../utils/personaGreeting";
import {
  getMedicalModel,
  isOnlineMedicalChoice,
  medicalOnlineAlways,
} from "../utils/medicalModel";

/** Hex SHA-256 of a UTF-8 string (provenance for attached context). */
async function sha256Hex(text: string): Promise<string> {
  const bytes = new TextEncoder().encode(text);
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

// Keep the whole encrypted entry under the 1 MiB cipher cap: record the full
// attached content when small, otherwise just its hash + byte size.
const MAX_ATTACHMENT_CONTENT_BYTES = 600 * 1024;
async function buildAttachmentInfo(fileContext: string) {
  const bytes = new TextEncoder().encode(fileContext).length;
  return {
    bytes,
    sha256: await sha256Hex(fileContext),
    content: bytes <= MAX_ATTACHMENT_CONTENT_BYTES ? fileContext : undefined,
  };
}

// Record what a vision model SAW: the image's hash (provenance anchor that grounded
// claims point back to) + its size/mime, always; the data URL only when small, so a
// reloaded conversation can still show the thumbnail. ~256 KB keeps the user-message
// entry well under the 1 MiB cipher cap even alongside a text attachment.
const MAX_IMAGE_RECORD_BYTES = 256 * 1024;
async function buildImageAttachmentInfo(dataUrl: string, index: number) {
  const match = /^data:([^;]+);base64,(.*)$/s.exec(dataUrl);
  const mime = match?.[1] ?? "image/png";
  const raw = Uint8Array.from(atob(match?.[2] ?? ""), (c) => c.charCodeAt(0));
  const digest = await crypto.subtle.digest("SHA-256", raw);
  const sha256 = Array.from(new Uint8Array(digest))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
  const ext = (mime.split("/")[1] || "png").replace("jpeg", "jpg");
  return {
    filename: `image-${index + 1}.${ext}`,
    mime,
    bytes: raw.length,
    sha256,
    content: dataUrl.length <= MAX_IMAGE_RECORD_BYTES ? dataUrl : undefined,
  };
}

// Does a follow-up (with no image attached this turn) actually refer back to an
// earlier image? Deliberately specific - image nouns, visual attributes, and
// strong visual verbs - so generic follow-ups ("tell me more", "summarise that")
// fall through to the preferred text model (which still has the assistant's earlier
// description in context). Erring toward keeping vision is the mild failure; sending
// a "look at the corner" question to a blind model is the jarring one.
const VISION_REFERENCE_RE =
  /\b(image|images|picture|pictures|pic|pics|photo|photos|screenshot|screenshots|diagram|chart|graph|figure|drawing|logo|icon|scan|visual|colou?r|colou?rs|corner|background|foreground|shown|displayed|depicted|pictured|visible)\b/i;

/**
 * Extract thinking text from response content.
 * Handles <thinking>, <think>, and <|channel|> tags.
 */
/** Any marker the full parser would act on. One cheap native scan - when
 *  absent (ordinary chat replies), the streaming loop can skip the whole
 *  multi-regex parse and use the raw text as-is. */
const PARSE_MARKERS_RE = /<think|<\|channel\||<\|output\||<\/?report>|<\/?response/i;

function extractThinkingFromContent(content: string): {
  thinking: string;
  contentWithoutThinking: string;
} {
  const hasChannelTags = content.includes("<|channel|>");

  if (hasChannelTags) {
    const channelAnalysisMatch = content.match(
      /<\|channel\|>analysis<\|message\|>([\s\S]*?)(?:<\|end\|>|<\|start\|>|$)/i
    );
    const channelFinalMatch = content.match(
      /<\|channel\|>final<\|message\|>([\s\S]*?)$/i
    );

    let thinking = channelAnalysisMatch
      ? channelAnalysisMatch[1].trim()
      : "";
    let contentWithoutThinking = channelFinalMatch
      ? channelFinalMatch[1].trim()
      : "";

    if (contentWithoutThinking) {
      contentWithoutThinking = contentWithoutThinking
        .replace(/<think(?:ing)?>[\s\S]*?<\/think(?:ing)?>/gi, "")
        .trim();
    }

    return { thinking, contentWithoutThinking };
  }

  const thinkingRegex = /<think(?:ing)?[^>]*>([\s\S]*?)<\/think(?:ing)?>/gi;
  let thinking = "";

  let match;
  const matches: string[] = [];
  while ((match = thinkingRegex.exec(content)) !== null) {
    matches.push(match[1].trim());
  }

  if (matches.length > 0) {
    thinking = matches.join("\n\n");
  }

  const hasUnclosedThinkTag =
    /<think(?:ing)?[^>]*>/i.test(content) &&
    !/<\/think(?:ing)?>/i.test(
      content.substring(content.lastIndexOf("<think"))
    );

  if (hasUnclosedThinkTag) {
    const openTagMatch = content.match(/<think(?:ing)?[^>]*>([\s\S]*?)$/i);
    if (openTagMatch) {
      thinking = openTagMatch[1].trim();
    }
    return { thinking, contentWithoutThinking: "" };
  }

  let contentWithoutThinking = content.replace(thinkingRegex, "").trim();

  contentWithoutThinking = contentWithoutThinking
    .replace(/<\/?report>/gi, "")
    .replace(/<\|output\|>/gi, "")
    .replace(/<\/?response[^>]*>/gi, "")
    .trim();

  if (
    /<think(?:ing)?>/i.test(contentWithoutThinking) &&
    !/<\/think(?:ing)?>/i.test(contentWithoutThinking)
  ) {
    contentWithoutThinking = contentWithoutThinking
      .replace(/<think(?:ing)?>.*/is, "")
      .trim();
  }

  contentWithoutThinking = contentWithoutThinking
    .replace(/<\/?think(?:ing)?[^>]*$/i, "")
    .replace(/<\/?report[^>]*$/i, "")
    .replace(/<\/?response[^>]*$/i, "")
    .replace(/<\|output\|[^>]*$/i, "")
    .replace(/<[^>]*$/i, "")
    .trim();

  return { thinking, contentWithoutThinking };
}

/** Thrown inside a turn whose device reply said it does not know, to hand
 *  the question to an online model (see `fallbackTo`). Never shown. */
const DEVICE_DID_NOT_KNOW = "device-did-not-know";

export function buildSystemPrompt(
  ai: SelectedAiModel,
  disposition: string,
  turnMode: TurnMode = "chat",
  userMemory: string = "",
  hasImages: boolean = false,
  /** The turn's model thinks natively (report mode turns that on per
   *  request): the report prompt then skips the <think> ceremony. */
  nativeThinking: boolean = false,
  /** What the person said: a personality's line on answering a greeting is
   *  given only when this is one. Absent (warming the prompt): without it. */
  userMessage: string = ""
): string {
  // Assemble the shared mission-core + the AI's CURRENT persona template, looked
  // up live by personality rather than a copy baked at creation - so changing the
  // personality (or us improving a persona) applies immediately, with no
  // re-create. Core first so the character is the most recent thing before the
  // reply. If the archetype is somehow missing, fall back to the stored prompt,
  // which is already the materialized core+persona (kept current by
  // republishStoredPersonas, which the inference API also relies on).
  const archetype = getArchetypeById(ai.aiConfig.baseArchetypeId);
  let systemPrompt = personaForTurn(
    archetype ? `${MISSION_CORE}\n\n${archetype.systemPromptTemplate}` : ai.aiConfig.systemPrompt || "",
    userMessage,
  );

  // Phase A memory: the user profile is injected into the {{userNameInfo}}
  // slot (it sits in the prompt's "User Information" block). Empty memory
  // falls back to the original name-unknown behaviour.
  systemPrompt = systemPrompt.replace(
    /\{\{userNameInfo\}\}/g,
    userMemory.trim()
      ? userMemory
      : "Their name is unknown. Do not assume or allude to it."
  );

  const dispositionPrompt = getDispositionPrompt(disposition);
  systemPrompt = systemPrompt.replace(
    /\{\{aiResponseLength\}\}/g,
    dispositionPrompt
  );

  systemPrompt = systemPrompt.replace(
    /\{\{aiName\}\}/g,
    ai.aiConfig.name
  );

  // Always include lightweight code formatting guidance
  systemPrompt +=
    "\n\nWhen including code in your response, always use markdown code blocks with the language identifier (e.g. ```python, ```javascript, ```html). Always close code blocks with ```.";

  // Vision: small models reflexively disclaim ("I'm a text-only language model, I
  // can't see images") even when an image is attached through their vision
  // capability - then describe it anyway. This counters that false disclaimer.
  if (hasImages) {
    systemPrompt +=
      "\n\nThe user has attached one or more images to this message, and you can see them directly through your vision capability. Look at the image and answer about what is actually in it. Never say that you cannot see images or that you are a text-only model - you can see this one.";
  }

  // Per-turn mode block (report ceremony / code-first) - decoupled from length.
  systemPrompt += getModePrompt(turnMode, nativeThinking);

  const useEmojis = ai.aiConfig.useEmojis ?? false;
  if (useEmojis) {
    systemPrompt +=
      " It is a requirement that you generously use relevant emojis in this response to give it a friendly and expressive tone. Aim to include multiple emojis where they fit naturally within the text.";
  } else {
    systemPrompt += " You must not use any emojis in your response.";
  }

  return systemPrompt;
}

export interface UseChatState {
  messages: Message[];
  isLoading: boolean;
  error: string | null;
  /** A turn parked because the user must resolve something before it sends  - 
   *  pick/download a vision model, or consent to sending an attachment to the
   *  cloud. The inline card (chat route) resends it once resolved. */
  /** A resend after the app grew the context (context_grown) must not
   *  record the user turn a second time - the first attempt already did. */
  skipNextUserRecord?: boolean;
  /** Set when the person sends something while a reply is streaming: the
   *  length of the visible reply at that moment. The reply then runs to the
   *  end of its sentence (replyBoundary.ts) and stops. null = not asked. */
  stopAtBoundary: number | null;
  pendingTurn: {
    userInput: string;
    chatAction: ChatAction;
    images: string[];
    fileContext?: string;
    visionModel: string; // the vision model to switch to ("" if none / N/A)
  } | null;
  /** An online model failed before its first word and the router chose a
   *  stand-in from another provider: the same question goes once to it as
   *  soon as the failed turn has ended (see the task under sendMessage). */
  fallbackPending?: {
    userInput: string;
    chatAction: ChatAction;
    fileContext?: string;
    images: string[];
    model: string;
    reason: string;
    task?: string;
    /** Shown in the new reply until its first words ("Checking online.."). */
    status?: string;
    webOnce?: boolean;
    consentGranted: boolean;
  } | null;
  /** The previous user turn's embedding (never recorded): follow-up
   *  stickiness measures topic drift against it. */
  lastUserVec?: number[] | null;
  /** The optimistic bubbles held while the first model downloads (the
   *  welcome wizard let the user in early); the chat route resends
   *  pendingTurn and drops these when the model lands. */
  firstModelWait: { assistantId: string; userId: string } | null;
  /** Current Holochain conversation hash (null if not recording) */
  conversationHash: string | null;
  /** Opaque per-conversation key sent with online turns as the provider's
   *  prompt-cache routing key (fresh per new chat; the conversation hash
   *  when an existing conversation is opened, so resuming it stays warm). */
  cacheKey: string;
  /** Message sequence counter for ordering */
  messageSequence: number;
}

/** Random opaque id for prompt-cache routing - no user or device meaning. */
export function newCacheKey(): string {
  return `c-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

export interface UseChatProps {
  selectedAi: Signal<SelectedAiModel>;
  currentModel: Signal<string | null>;
  isModelLoading: Signal<boolean>;
  modelLoadTime: Signal<number | null>;
  modelTooBig: Signal<boolean>;
  /// The red chip's label when modelTooBig is set - names the real reason.
  modelIssue: Signal<string>;
}

/** A turn's size in tokens - history, this message and any attached text -
 *  by the running model's own tokenizer when one is up (a dense-text ratio
 *  when not), plus persona room and ~1000 per image. Shared by the router's
 *  context filter and the reading-room check. */
/** How many images one message may carry. Each one costs context (counted at
 *  about 1,000 tokens in turnTokensFor) and memory in the vision tower. */
export const MAX_IMAGES_PER_MESSAGE = 4;

async function turnTokensFor(
  history: { content?: string }[],
  userInput: string,
  fileContext: string | null | undefined,
  imageCount: number,
  /** The system prompt when it is known - the memory and document blocks
   *  ride in it, and a 13k-character prompt in a 4K window trimmed the
   *  persona off the front (dev, 2026-09-06). */
  systemPrompt?: string,
): Promise<number> {
  const text =
    (systemPrompt ?? "") + "\n" + history.map((m) => m.content ?? "").join("\n") + "\n" + userInput + "\n" + (fileContext ?? "");
  let counted: number;
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    counted = await invoke<number>("count_tokens", { text });
  } catch {
    counted = Math.ceil(text.length / 3);
  }
  return counted + 1500 + imageCount * 1000;
}

// A page's conversation while a turn is still creating it. Creating one can
// take longer than the reply (a conductor that has just started), and the
// next message on the same page used to find no conversation yet and start a
// second one: one chat, saved as two. The next turn now joins the one being
// created, after the earlier turn's records are written, and carries on its
// numbering. Keyed by the page's cache key; gone once the turn is recorded.
type PageThread = { conv: string | null; seq: number; done: Promise<void>; finish: () => void };
const pageThreads = new Map<string, PageThread>();
const THREAD_WAIT_MS = 90_000;

/** The rule a second ask is held to on this computer's engine after a reply
 *  that came back empty: the reply's first character is not a control
 *  character, a space or a digit; anything may follow. (The engine's grammar
 *  format; an online service is sent no grammar.) */
export const SECOND_ASK_GRAMMAR = "root ::= [^\\x00-\\x200-9] [^\\x00]*";
/** The same, for a second ask after a reply that was only the line above a
 *  passage: it may not begin with that line's opening bracket either. */
export const SECOND_ASK_AFTER_DATE_LINE_GRAMMAR = "root ::= [^\\x00-\\x200-9\\[] [^\\x00]*";

export function useChat(props: UseChatProps) {
  const state = useStore<UseChatState>({
    messages: [],
    isLoading: false,
    error: null,
    skipNextUserRecord: false,
    stopAtBoundary: null,
    pendingTurn: null,
    fallbackPending: null,
    firstModelWait: null,
    conversationHash: null,
    cacheKey: newCacheKey(),
    messageSequence: 0,
  });

  // AbortController stored in a signal with noSerialize since it's not serializable
  const abortControllerRef = useSignal<NoSerialize<AbortController> | null>(null);

  const sendMessage = $(
    async (
      userInput: string,
      chatAction: ChatAction = null,
      fileContext?: string,
      images: string[] = [],
      modelOverride?: string,
      consentGranted: boolean = false,
      options?: { webOnce?: boolean; moreDetail?: boolean; fallback?: { reason: string; task?: string; status?: string }; readAsText?: string[]; keyAnswered?: boolean },
    ) => {
      if (!userInput.trim() || state.isLoading) return;
      // Pictures the document reader already read into text (`readAsText`:
      // their text rides in fileContext). When every picture of the turn is
      // one of those and the loaded model cannot see pictures right now,
      // the text is enough: the turn goes on without the pictures, and
      // without a vision offer for a letter that has already been read.
      if (images.length > 0 && options?.readAsText?.length && images.every((i) => options.readAsText!.includes(i))) {
        let sees = false;
        try {
          const { invoke } = await import("@tauri-apps/api/core");
          sees = await invoke<boolean>("is_vision_ready");
        } catch { /* not seeing is the safe reading */ }
        if (!sees) images = [];
      }
      // Attached document names for the bubble's file chips - parsed from
      // the context's own "--- <name> ---" headers so the call signature
      // stays put. The text itself never enters the bubble.
      const attachedFileNames: string[] = fileContext
        ? [...fileContext.matchAll(/^--- (.+?) ---$/gm)].map((m) => m[1])
        : [];
      // Starting a turn clears any parked prompt (vision / consent).
      state.pendingTurn = null;

      const selectedAi = props.selectedAi.value;
      // This AI's web switch (Edit AI > Web access, on unless turned off),
      // or "Just this once" from the offer line under a reply.
      const webAllowed = (selectedAi.aiConfig?.webAccess !== false) || !!options?.webOnce;
      const currentModel = props.currentModel.value;

      // Two axes (see RESPONSE_LENGTH_AND_MODES.md):
      //  - disposition: the AI's resting length lean (per-AI, soft).
      //  - turnMode: what kind of answer THIS turn is. Explicit sparkle action
      //    wins; the classifier (Phase D) will slot in where actionMode is null.
      const disposition = options?.moreDetail ? MORE_DETAIL : lengthSetting(selectedAi.aiConfig.lengthDisposition);
      const actionMode = getTurnModeFromAction(chatAction);
      // Provisional mode for the optimistic bubble below (shown the instant Enter is
      // pressed). The classifier refines it AFTER the bubble is on screen - so Enter
      // never waits on classification.
      const provisionalMode: TurnMode =
        actionMode || selectedAi.aiConfig.defaultMode || "chat";

      // Vision is needed if THIS turn has an image, or a recent turn had one AND
      // this message actually refers back to it. Without the reference check, the
      // whole conversation would stick on the (often weaker) vision model once any
      // image appeared - so a plain "now write me code" follow-up wrongly skipped
      // the user's preferred text model. The image stays in the transcript and the
      // assistant's earlier description stays in context, so generic follow-ups are
      // still answered well by the text model.
      const recentImage = state.messages
        .slice(-8)
        .some((m) => m.images && m.images.length > 0);
      const needsVision =
        images.length > 0 ||
        (recentImage && VISION_REFERENCE_RE.test(userInput));

      // Build chat history from existing messages BEFORE adding the new ones
      // (avoids duplicating the user message). A past user turn that had images is
      // rebuilt as a multimodal content array so the model can still see them.
      const chatHistory: ChatMessage[] = state.messages
        // A reply stopped before its first word said nothing: leave it out.
        .filter((m) => !m.isLoading && !m.error && !(m.role === "assistant" && !m.content.trim()))
        .map((m) =>
          m.images && m.images.length > 0
            ? {
                role: m.role,
                content: [
                  { type: "text" as const, text: m.content },
                  ...m.images.map((url) => ({
                    type: "image_url" as const,
                    image_url: { url },
                  })),
                ],
              }
            : {
                role: m.role,
                // The model sees that it was cut off here, so its next reply
                // picks up from what it had said instead of starting over.
                content:
                  m.role === "assistant" && m.stopped
                    ? `${m.content}\n[The person interrupted the reply here.]`
                    : m.role === "assistant" && m.ranOut
                      ? `${m.content}\n[This reply ran out of room here, before it was finished.]`
                      : m.content,
              },
        );

      // Add current user input to history (with file context for AI, if provided).
      // A vision turn becomes a multimodal content array: the text plus each
      // attached image as a data-URL image_url part.
      const historyContent = fileContext
        ? `${fileContext}\n\n[User question]\n${userInput}`
        : userInput;
      // Web pages read for this turn (set where they are read): the last
      // message is put together once, below, from every part.
      let webPagesBlock = "";
      chatHistory.push(
        images.length > 0
          ? {
              role: "user",
              content: [
                { type: "text", text: historyContent },
                ...images.map((url) => ({
                  type: "image_url" as const,
                  image_url: { url },
                })),
              ],
            }
          : { role: "user", content: historyContent },
      );

      // Only the most recent message that carries images sends them, all of them;
      // older image messages go back to text (the assistant's own words about them
      // stay in context, and a follow-up refers to the latest pictures). Every
      // image costs context and memory, so a long conversation does not keep
      // re-sending every picture it ever held. When vision ISN'T needed this
      // turn, strip ALL images so the history is clean text for the text model.
      let lastImageMsg = -1;
      if (needsVision) {
        for (let i = chatHistory.length - 1; i >= 0; i--) {
          if (Array.isArray(chatHistory[i].content)) {
            lastImageMsg = i;
            break;
          }
        }
      }
      chatHistory.forEach((msg, i) => {
        if (!Array.isArray(msg.content)) return;
        const text = msg.content
          .filter((p): p is { type: "text"; text: string } => p.type === "text")
          .map((p) => p.text)
          .join("\n");
        if (i !== lastImageMsg) {
          msg.content = text; // older image messages → text only
        } else {
          const pictures = msg.content.filter((p) => p.type === "image_url").slice(-MAX_IMAGES_PER_MESSAGE);
          msg.content = pictures.length > 0 ? [{ type: "text", text }, ...pictures] : text;
        }
      });

      // Optimistic UI: show the user's message and a pending assistant bubble
      // IMMEDIATELY - before routing or any model load - so pressing Enter flips
      // straight to the conversation view instead of sitting on the empty hero
      // for the few seconds it takes to resolve/load the model. The existing
      // model-loading indicator and the bubble's "thinking" state cover the wait.
      const userMessage: Message = {
        id: uuidv4(),
        role: "user",
        content: userInput,
        images: images.length > 0 ? images : undefined,
        attachedFiles: attachedFileNames.length > 0 ? attachedFileNames : undefined,
        model: "user",
      };
      const assistantId = uuidv4();
      const assistantMessage: Message = {
        id: assistantId,
        role: "assistant",
        content: "",
        model: selectedAi.id,
        isLoading: true,
        aiLabel: selectedAi.label,
        aiImageUrl: selectedAi.imageUrl || undefined,
        turnMode: provisionalMode,
        ...(options?.fallback?.status ? { statusText: options.fallback.status } : {}),
        ...(options?.moreDetail ? { moreDetail: true } : {}),
        turnModeAuto: false,
      };
      state.messages = [...state.messages, userMessage, assistantMessage];

      // A page the person points at is read here, on this computer (web
      // access on): its text rides with the question as a labelled block,
      // like an attached document. Web access off: the reply carries the
      // offer line instead (a page named, or a question about now).
      const pagesRead: { title: string; url: string }[] = [];
      let buildPresent = false;
      // A question that names a page has its material in the page: the AI's
      // documents join only on a strong match (see the recall below).
      let addressesInQuestion = 0;
      // Can this AI look anything up live? Only on Auto - Online and Offline
      // with a plan (a pinned online model has its own cards when it fails).
      // When it cannot, turning the web on would not help a question about
      // now: the live-information offer covers it instead.
      const aiMode = selectedAi.aiConfig?.model || "";
      const liveOfferable =
        !aiMode.startsWith("online:") &&
        (aiMode !== "auto:online-offline" ||
          (await import("../utils/entitlement")).lastKnownEntitled() === "no");
      {
        const { findWebAddresses } = await import("../utils/webAddresses");
        const urls = findWebAddresses(userInput);
        addressesInQuestion = urls.length;
        const askAgain = (() => { try { return localStorage.getItem(`web-offer-off:${selectedAi.id}`) !== "1"; } catch { return true; } })();
        uiLog(`[web] ${urls.length} address(es) in the question, web ${webAllowed ? "on" : "off"}${options?.webOnce ? " (just this once)" : ""}`);
        if (urls.length && webAllowed) {
          const blocks: string[] = [];
          const read: { title: string; url: string }[] = pagesRead;
          type PageRead = { url: string; title: string | null; text: string; thin: boolean; links: { text: string; url: string; same_site: boolean }[] };
          const firstReads: PageRead[] = [];
          const hostOf = (url: string) => { try { return new URL(url).host; } catch { return url; } };
          for (const url of urls) {
            state.messages = state.messages.map((m) => (m.id === assistantId ? { ...m, statusText: `Reading ${hostOf(url)}..` } : m));
            try {
              const r = await invoke<PageRead>("web_read_page_full", { url, question: userInput });
              firstReads.push(r);
              read.push({ title: r.title ?? hostOf(url), url: r.url });
              blocks.push(`[Web page the person pointed at - read on this computer]\n--- web: ${url} ---\n${r.text}`);
            } catch (e) {
              blocks.push(`[Web page the person pointed at - it could not be read]\n--- web: ${url} ---\n${String(e)}`);
            }
          }
          // One research step when the page was thin (a sign-in wall, a stub,
          // a page drawn by scripts): a few of the site's own pages, then one
          // web search when the plan has online models. The agent does this
          // on its own in a tools session; here it is one bounded step.
          let note: string | undefined;
          let buildOffer = false;
          const thin = firstReads.length > 0 && firstReads.every((r) => r.thin);
          if (thin) {
            const prefer = /about|product|spec|feature|pricing|price|docs|documentation|faq|help|overview|detail/i;
            const candidates = firstReads
              .flatMap((r) => r.links.filter((l) => l.same_site))
              .sort((a, b) => Number(prefer.test(b.text + b.url)) - Number(prefer.test(a.text + a.url)))
              .filter((l, i, arr) => arr.findIndex((x) => x.url === l.url) === i)
              .slice(0, 3);
            let more = 0;
            for (const l of candidates) {
              state.messages = state.messages.map((m) => (m.id === assistantId ? { ...m, statusText: `Reading more on ${hostOf(l.url)}..` } : m));
              try {
                const text = await invoke<string>("web_read_page", { url: l.url, question: userInput });
                read.push({ title: l.text || hostOf(l.url), url: l.url });
                blocks.push(`[Another page on the same site, read because the first had little to read]\n--- web: ${l.url} ---\n${text}`);
                more++;
              } catch { /* one link less */ }
            }
            let searched = false;
            try {
              const { lastKnownEntitled } = await import("../utils/entitlement");
              // A search is answered by an online model: only an AI whose
              // setting answers online may run one (Offline Only never does).
              const setting = selectedAi.aiConfig?.model ?? "";
              const maySearch = setting.startsWith("online:") || setting === "auto:online-offline";
              if (lastKnownEntitled() === "yes" && maySearch) {
                state.messages = state.messages.map((m) => (m.id === assistantId ? { ...m, statusText: "Searching the web.." } : m));
                const s = await invoke<{ answer: string; sources: { title: string; url: string }[] }>("web_search_once_cmd", { query: userInput });
                if (s.answer.trim()) {
                  blocks.push(`[Web search, because the page had little to read]\n${s.answer}`);
                  for (const src of s.sources) read.push(src);
                  searched = true;
                }
              }
            } catch (e) {
              uiLog(`[web] search skipped: ${String(e).slice(0, 120)}`);
            }
            const parts: string[] = [];
            if (more) parts.push(`looked at ${more} more page${more === 1 ? "" : "s"} on the site`);
            if (searched) parts.push("searched the web");
            note = parts.length
              ? `That page had little to read, so I ${parts.join(" and ")}.`
              : "That page had little to read, and the site offered nothing more to read.";
            uiLog(`[web] thin page: ${more} more page(s), search ${searched ? "yes" : "no"}`);
          }
          // Build present = the installer's record, or a binary at the recorded path.
          try {
            const st = await invoke<{ installed: boolean }>("build_install_status");
            const { resolveBinaryPath } = await import("./useAgentSession");
            buildPresent = st.installed || ((await invoke<boolean>("path_is_file", { path: resolveBinaryPath() }).catch(() => false)) as boolean);
          } catch { /* unknown = absent */ }
          if (thin && !buildPresent) buildOffer = localStorage.getItem("build-offer-off") !== "1";
          // Pages read and the helper there: the agent can read on and search - one press away.
          const digDeeper = read.length > 0 && buildPresent;
          uiLog(`[web] ${read.length} page(s) read, build ${buildPresent ? "present" : "absent"}${buildOffer ? ", offer" : ""}${digDeeper ? ", dig deeper" : ""}`);
          state.messages = state.messages.map((m) => (m.id === assistantId ? { ...m, statusText: undefined, sources: read.length ? read : m.sources, webNote: note, buildOffer: buildOffer || undefined, digDeeper: digDeeper || undefined } : m));
          updateTurn(assistantId, { assistant: { sources: read.length ? read : undefined, webNote: note, buildOffer: buildOffer || undefined, digDeeper: digDeeper || undefined } });
          const last = chatHistory[chatHistory.length - 1];
          if (last && last.role === "user") {
            const pages = blocks.join("\n\n");
            webPagesBlock = pages;
            if (typeof last.content === "string") {
              last.content = `${pages}\n\n[User question]\n${userInput}`;
            } else if (Array.isArray(last.content)) {
              (last.content as unknown as { type: string; text?: string }[]).unshift({ type: "text", text: pages });
            }
          }
        } else if (!webAllowed && askAgain) {
          let needs: "page" | "live" | null = urls.length ? "page" : null;
          if (!needs) {
            try {
              if (await invoke<boolean>("live_web_cue", { text: userInput })) needs = "live";
            } catch { /* the cue is a nicety */ }
          }
          if (needs === "live" && liveOfferable) needs = null;
          if (needs) {
            const n = needs;
            state.messages = state.messages.map((m) => (m.id === assistantId ? { ...m, needsWeb: n } : m));
            updateTurn(assistantId, { assistant: { needsWeb: n } });
          }
        }
      }
      state.isLoading = true;
      uiLog("[send] chat path: bubbles up");
      const submittedAt = Date.now();
      // The page this turn was sent from. New (resetChat) starts a new page
      // key; a turn whose page has moved on by the time it would claim the
      // page stays detached - it finishes and records at the root, and the
      // new page is never told its conversation (10-21: a reply left with
      // New during its first second came back onto the new page).
      const pageKey = state.cacheKey;
      state.error = null;

      // Embed this turn's text ONCE, immediately - the router's semantic
      // freshness gate and memory retrieval both need the same vector, and
      // each used to compute it separately (two embed-server round trips).
      // Fails soft to null; both consumers degrade exactly as before.
      // Background writing on the helper steps aside for this question.
      personAsked();
      // The offer open above the message box (under the reply before this
      // message), when this message takes it: "Look further" pressed, or
      // said in the person's own words. Memory then looks for the question
      // that reply answered, with everything it finds.
      const offered = state.messages.filter((m) => m.role === "assistant" && m.id !== assistantId && !m.isLoading).pop()?.lookFurther;
      const further = offered && takesOffer(LOOK_FURTHER, userInput) ? offered : null;
      if (further) uiLog("[memory] look further: the question before is searched again, everything found given");
      // Whether this turn was given anything from the person's
      // conversations, known once memory has searched for it (with the
      // question before it, for a short follow-up). The live-information
      // offer waits on it.
      let memoryGaveSomething: (gave: boolean) => void = () => {};
      const gaveFromMemory = new Promise<boolean>((r) => { memoryGaveSomething = r; });
      const queryVecPromise: Promise<number[] | null> = import(
        "../utils/embeddings"
      )
        .then(({ embedQueryBounded }) => embedQueryBounded(userInput))
        .catch(() => null);

      // Memory retrieval is independent of routing - start it NOW so its
      // latency hides behind classification/routing/model-load instead of
      // adding to them. Wasted work on the rare aborted turn (vision card,
      // consent) is fine: it's read-only.
      const aiModelSetting = selectedAi.aiConfig?.model || "";
      // The person's switch for this AI, read where it is saved: the AI
      // held by the open page may be from before the switch was changed.
      const sharedNow: Promise<boolean> = import("../utils/localAiStorage")
        .then(({ getLocalCustomAis }) => getLocalCustomAis())
        .then((list) => {
          const saved = list.find((a) => a.id === selectedAi.id || a.id === selectedAi.aiConfig?.id);
          return (saved ?? selectedAi.aiConfig)?.memoryOnline !== false;
        })
        .catch(() => selectedAi.aiConfig?.memoryOnline !== false);
      const memoryPromise = sharedNow.then((memoryShared) => memoryForTurn(userInput, {
        aiId: selectedAi.id,
        foundingKey: selectedAi.aiConfig?.foundingKey ?? selectedAi.aiConfig?.agentPubKey ?? null,
        conversationHash: state.conversationHash,
        hasEarlier: state.messages.some((m) => m.role === "assistant" && !!m.content && m.id !== assistantId),
        queryVec: queryVecPromise,
        // The model is not chosen yet. An AI that may answer off this
        // computer, with sharing turned off, is given nothing memory holds
        // in this part, wherever this turn ends up being answered: a turn
        // that falls back to an online model must not carry it either.
        sharing: {
          online: canAnswerOnline(aiModelSetting) || !!modelOverride?.startsWith("online:") || !!modelOverride?.startsWith("external:"),
          memoryShared,
        },
      })).catch(() => null);

      // Live information this AI could not look up: the reply carries the
      // offer above the composer. At most once a conversation, never for a
      // health question (live_info_need), never on a resend that already
      // went online.
      if (
        liveOfferable &&
        !modelOverride?.startsWith("online:") &&
        !state.messages.some((m) => m.liveOffer !== undefined) &&
        (() => { try { return localStorage.getItem(`live-offer-off:${selectedAi.id}`) !== "1"; } catch { return true; } })()
      ) {
        // The turn's vector when it is ready soon; else the check embeds the
        // question itself (the first turn after launch waits on a cold
        // embedding server, and the line came after the person had moved on).
        void Promise.race([queryVecPromise, new Promise<null>((r) => setTimeout(() => r(null), 1500))])
          .then(async (vec) => {
            if (!(await invoke<boolean>("live_info_need", { text: userInput, queryVec: vec ?? undefined }))) return false;
            // A question about the person's own things ("what seat do I
            // have") that memory gave this turn something for is answered
            // from their conversations, not from the world: nothing live
            // to offer. What the turn was given is the measure (it is
            // searched with the question before it; the question alone
            // may find nothing).
            const { asksAboutTheirOwn } = await import("../utils/liveOffer");
            if (!asksAboutTheirOwn(userInput)) return true;
            const gave = await Promise.race([gaveFromMemory, new Promise<boolean>((r) => setTimeout(() => r(false), 20_000))]);
            if (gave) uiLog("[live] the question is about their own things and memory gave the turn something for it - no offer");
            return !gave;
          })
          .then((need) => {
            if (!need) return;
            uiLog("[live] the question needs live information this AI cannot look up - offer");
            state.messages = state.messages.map((m) => (m.id === assistantId ? { ...m, liveOffer: true } : m));
            updateTurn(assistantId, { assistant: { liveOffer: true } });
          })
          .catch(() => { /* the offer is a nicety */ });
      }

      // Phase D: NOW that the bubble + action bar are on screen, classify the turn  - 
      // the classify call no longer makes Enter feel laggy (it's absorbed into the
      // loading state). With no explicit sparkle, it can upgrade chat → report/code
      // from the message (keyword-gated so casual chat skips it; never throws).
      // Kicked off NOW and joined just before the prompt is built: the
      // classifier used to gate routing serially, stacking its latency (and
      // its worst case - waiting on a loading local server) in front of
      // every turn, online ones included. It runs CONCURRENTLY with
      // vision/routing instead; nothing before the prompt needs its verdict.
      let classifyPromise: Promise<'report' | 'code' | null> = Promise.resolve(null);
      const smartMode =
        (typeof localStorage !== "undefined"
          ? localStorage.getItem("smartModeDetection")
          : null) !== "false"; // default ON
      if (!actionMode && smartMode) {
        const prevMode = [...state.messages]
          .reverse()
          .find((m) => m.role === "assistant" && !m.isLoading)?.turnMode;
        const loaded =
          currentModel && !currentModel.startsWith("auto:") ? currentModel : undefined;
        const classifyModel =
          loaded ||
          (selectedAi.aiConfig.model?.startsWith("online:") ||
          selectedAi.aiConfig.model?.startsWith("external:")
            ? selectedAi.aiConfig.model
            : undefined);
        classifyPromise = classifyTurnMode(userInput, classifyModel, prevMode);
      }

      // The previous user turn's embedding, captured BEFORE this turn's
      // replaces it (follow-up stickiness measures topic drift against it).
      const prevUserVec = state.lastUserVec ?? null;
      void queryVecPromise.then((v) => {
        if (v && v.length) state.lastUserVec = v;
      });

      // One health verdict per turn, on the shared embedding - three callers
      // (the vision path, the online-health choice, the reading-room banner)
      // used to each pay their own round trip.
      let medicalPromise: Promise<boolean> | null = null;
      const turnIsMedical = (): Promise<boolean> => {
        if (!medicalPromise) {
          medicalPromise = (async () => {
            try {
              const { invoke } = await import("@tauri-apps/api/core");
              const qv = await queryVecPromise;
              return await invoke<boolean>("is_medical_query", {
                query: userInput,
                queryVec: qv ?? undefined,
              });
            } catch {
              return false;
            }
          })();
        }
        return medicalPromise;
      };

      // On a fatal pre-generation error (no model / load failed), drop the
      // optimistic bubbles and surface the full-screen banner as before.
      const abortWith = (errMessage: string) => {
        state.messages = state.messages.filter(
          (m) => m.id !== assistantId && m.id !== userMessage.id
        );
        state.isLoading = false;
        props.isModelLoading.value = false;
        state.error = errMessage;
      };

      // First model still downloading (the welcome wizard let them in early):
      // keep the question instead of failing it. The bubble says the model is
      // on its way; the chat route resends this turn when it lands.
      const holdForFirstModel = (): boolean => {
        const fm = firstModelInFlight();
        if (!fm) return false;
        const prev = state.firstModelWait;
        state.messages = state.messages
          .filter((m) => !prev || (m.id !== prev.assistantId && m.id !== prev.userId))
          .map((m) =>
            m.id === assistantId
              ? { ...m, statusText: `${fm.label} is on its way - I'll answer the moment it lands.` }
              : m
          );
        state.pendingTurn = { userInput, chatAction, images, fileContext, visionModel: "" };
        state.firstModelWait = { assistantId, userId: userMessage.id };
        // Survives a page change: the chat route re-creates the bubble on
        // return and sends the question when the model lands.
        setHeldTurn({
          userInput,
          chatAction,
          fileContext: fileContext ?? undefined,
          aiId: selectedAi.id,
          aiLabel: selectedAi.label,
          aiImageUrl: selectedAi.imageUrl || undefined,
        });
        state.isLoading = false;
        props.isModelLoading.value = false;
        state.error = null;
        return true;
      };

      // Resolve the model for THIS question (auto:* → concrete) via the backend
      // router - the single source of truth.
      // A modelOverride (the user accepted the "use a vision model for this image"
      // card) pins this turn to that model and skips routing.
      let preferredModel = modelOverride ?? selectedAi.aiConfig.model ?? null;
      // Routing receipt (shown on the Model button + recorded). Declared here
      // because the vision path below may set them before the routing block.
      let routedReason: string | undefined;
      // Reasoning budget as a routing output (see router.rs think_for).
      let routedThink: boolean | undefined;
      let routedTask: string | undefined;
      // A fallback resend: the router chose this model and logged why.
      if (options?.fallback) {
        routedReason = options.fallback.reason;
        routedTask = options.fallback.task;
      }
      // Auto modes may transparently switch an image turn to a vision model; a
      // pinned model is left as-is (we ask before switching - see vision block).
      // An "auto:" override is a request to ROUTE this turn (the banner's
      // "let Auto choose"), not a file to load.
      const isAutoMode = !!preferredModel?.startsWith("auto:");

      // Vision-aware routing: for an image turn in an Auto mode, vision capability
      // takes priority over the freshness route. Prefer a ready OFFLINE vision
      // model - private, silent, free. If none and the AI is Online+Offline (they
      // opted into cloud), route to a vision-capable ONLINE model (consent is asked
      // below). Offline-only with no offline vision falls through to the freshness
      // route, which lands on the download card.
      if (needsVision && isAutoMode) {
        try {
          const { invoke } = await import("@tauri-apps/api/core");
          // The pick is medical-aware: a health image (X-ray, scan, skin
          // photo) prefers MedGemma, and the reason carries the receipt line.
          // Pass the shared turn embedding so its medical gate is free.
          const qv = await queryVecPromise;
          const offlineVision = await invoke<{ model: string; reason: string } | null>(
            "find_vision_model",
            { query: userInput, queryVec: qv ?? undefined },
          );
          if (offlineVision) {
            preferredModel = offlineVision.model; // offline-first, silent
            routedReason = offlineVision.reason;
            routedTask = "vision";
            console.log(`[Vision] offline vision ${offlineVision.model} (${offlineVision.reason})`);
          } else {
            // No offline vision downloaded. A HEALTH image must still stay
            // local (the promise) - fall through to the download card rather
            // than offering a cloud model. Non-health images may go online in
            // online-offline mode (consent asked below).
            const medicalImage = await turnIsMedical();
            const { lastKnownEntitled } = await import("../utils/entitlement");
            const canUseOnline = lastKnownEntitled() !== "no";
            if (!medicalImage && preferredModel === "auto:online-offline" && canUseOnline) {
              const onlineModels = await invoke<{ id: string; vision?: boolean }[]>(
                "list_online_models",
              );
              const visionOnline = onlineModels.find((m) => m.vision === true);
              if (visionOnline) {
                preferredModel = visionOnline.id; // "online:…" → consent asked below
                console.log(`[Vision] no offline vision - routing image to online ${visionOnline.id}`);
              }
            } else if (medicalImage) {
              console.log("[Vision] health image, no offline vision - staying local (download card)");
            }
          }
        } catch (e) {
          console.warn("[Vision] vision-aware routing failed:", e);
        }
      }

      // Routing receipt for this turn (shown in the hover strip + recorded in
      // the transcript). Stays undefined when the user picked the model.
      if (preferredModel?.startsWith("auto:")) {
        // An attached image or document is a privacy fact the router must
        // weigh: in online-offline mode it routes OFFLINE unless the user has
        // given standing consent for attachments to go online (Settings >
        // Routing > "Send attachments to online models"). With consent, the
        // router is free to pick online when that is better - and no
        // consent modal, since consent is already given. Without it, the
        // pick stays local instead of routing straight into a modal.
        const hasAttachment = images.length > 0 || !!fileContext;
        // Standing consent (Settings) or a one-off grant for THIS turn (the
        // user pressed "Send it online" on a banner).
        const attachmentsMayGoOnline =
          consentGranted || localStorage.getItem("allowAttachmentsOnline") === "true";
        const requestedMode =
          preferredModel === "auto:online-offline"
            ? "online-offline"
            : "offline";
        const mode =
          requestedMode === "online-offline" && hasAttachment && !attachmentsMayGoOnline
            ? "offline"
            : requestedMode;
        if (mode !== requestedMode) {
          console.log("[Router] attachment without online consent - routing offline");
        }
        // The one online dial - Settings → Routing ("How much goes online").
        // Absent = the router's default (frontier-first).
        const onlineShare = localStorage.getItem("routingOnlineShare") || undefined;
        // Offline model-pick lean (speed / balanced / quality) - Settings → Routing.
        const lean = localStorage.getItem("routingOfflineLean") || "balanced";
        // Per-slot online model choices - Settings → Routing ("" / absent =
        // the router's recommended default for that slot).
        const onlineFresh = localStorage.getItem("routingOnlineFresh") || undefined;
        const onlineEveryday = localStorage.getItem("routingOnlineEveryday") || undefined;
        const onlineHard = localStorage.getItem("routingOnlineHard") || undefined;
        const onlineHardCode = localStorage.getItem("routingOnlineHardCode") || undefined;
        const onlineHardGeneral = localStorage.getItem("routingOnlineHardGeneral") || undefined;
        // Routing task: the report/code classifier's CODE signal is a free base
        // hint; the dedicated routing-task classifier upgrades it ONLY when a
        // specialist model is installed (otherwise it's gated off - no cost).
        // See ROUTING_TASK_COMPLEXITY.md.
        // Keyword hint only - the classifier is still in flight (parallel).
        // The routing-task classifier upgrades/corrects this where it matters.
        const baseTask: RoutingTask = codeKeywordHint(userInput) ? "code" : "general";
        const routeClassifyModel =
          currentModel && !currentModel.startsWith("auto:") ? currentModel : undefined;
        // Difficulty classification only runs when its result could matter:
        // escalation is inherent to online-offline mode (the mode IS the
        // consent to go online when it helps), and only that mode escalates.
        const wantDifficulty = mode === "online-offline";
        const signals = await resolveRoutingSignals(
          userInput,
          routeClassifyModel,
          baseTask,
          wantDifficulty,
        );
        try {
          const { invoke } = await import("@tauri-apps/api/core");
          // Only online-offline mode uses the vector (semantic freshness);
          // it was kicked off at send, so this await is usually instant.
          const queryVec =
            mode === "online-offline" ? await queryVecPromise : undefined;
          // The previous completed turn: which side answered, its task and
          // model. A short same-topic follow-up inherits them (router.rs
          // inherit_followup).
          const prevTurn = [...state.messages]
            .reverse()
            .find((m) => m.role === "assistant" && !m.isLoading && m.servedBy && m.id !== assistantId);
          const prevSide = prevTurn?.servedBy
            ? prevTurn.servedBy.startsWith("online:")
              ? "online"
              : prevTurn.servedBy.startsWith("external:")
                ? "server"
                : "device"
            : undefined;
          const r = await invoke<{ model: string; reason: string; think?: boolean | null }>("route_model", {
            mode,
            query: userInput,
            prevSide,
            prevTask: prevTurn?.routingTask,
            prevModel: prevTurn?.servedBy,
            prevVec: prevUserVec ?? undefined,
            prevHealth: !!prevTurn?.routingReason?.startsWith("a health question"),
            webOff: !webAllowed,
            task: signals.task,
            difficulty: signals.difficulty,
            onlineShare,
            lean,
            onlineFresh,
            onlineEveryday,
            onlineHard,
            onlineHardCode,
            onlineHardGeneral,
            queryVec: queryVec ?? undefined,
            // Whether memory has something related to the question: such a
            // question goes to a model measured good at answering from memory.
            // (The question's vector was asked for at send, for memory's own search.)
            memory: await queryVecPromise.then((v) => (v ? invoke<boolean>("memory_related", { questionVector: v }) : false)).catch(() => false),
            // The turn's size, so the pick can set aside models whose runtime
            // context is too short for it.
            turnTokens: await turnTokensFor(state.messages, userInput, fileContext, images.length),
          });
          console.log(`[Router] ${mode} → ${r.model} (${r.reason})`);
          preferredModel = r.model;
          routedReason = r.reason;
          routedTask = signals.task;
          routedThink = r.think ?? undefined;
        } catch (e) {
          console.warn("[Router] resolve failed:", e);
          // Leaves the auto: sentinel → surfaces as NO_MODELS_AVAILABLE below.
        }
      }

      // Health questions with an ONLINE preference (Settings > Routing):
      // the choice never fires silently - each health turn asks first, like
      // an attachment going online, unless the user chose "always". Only in
      // the auto modes or on an already-online AI: a hard-pinned offline AI
      // stays offline entirely (pinning is explicit). Declining answers on
      // the device via normal routing.
      if (!modelOverride && (isAutoMode || preferredModel?.startsWith("online:"))) {
        const medPref = getMedicalModel();
        if (isOnlineMedicalChoice(medPref)) {
          try {
            const isMed = await turnIsMedical();
            if (isMed) {
              if (medicalOnlineAlways() && medPref) {
                preferredModel = medPref;
              } else {
                state.pendingTurn = {
                  userInput,
                  chatAction,
                  images,
                  fileContext,
                  visionModel: "",
                };
                abortWith(
                  JSON.stringify({
                    code: "medical_consent",
                    onlineModel: medPref,
                  }),
                );
                return;
              }
            }
          } catch (e) {
            console.warn("[Medical] online-choice check failed - staying offline:", e);
          }
        }
      }

      // Switch model if needed (online models live on the proxy, external
      // models on the user's own server - nothing to load locally either way).
      const isOnlineModel = !!preferredModel?.startsWith("online:");
      const isExternalModel = !!preferredModel?.startsWith("external:");
      // Ask the backend what is really loaded - the header's value is a
      // belief that can be stale (a refused automatic reload, a server
      // that died). Field 09-03: trusting it skipped the load and the turn
      // streamed against a server with no model.
      let loadedNow: string | null = currentModel;
      if (!isOnlineModel && !isExternalModel && preferredModel) {
        try {
          // Ready in either seat: a model kept beside the one in hand
          // answers with no load.
          const ready = await invoke<boolean>("is_model_ready", { model: preferredModel });
          loadedNow = ready ? preferredModel : null;
        } catch {
          loadedNow = null;
        }
        // The chip names the model that answers. No load, so no pulse.
        if (loadedNow && props.currentModel.value !== loadedNow) props.currentModel.value = loadedNow;
      }
      // One engine on this computer, one model at a time: a second local
      // reply on a DIFFERENT model waits, visibly, for the running one -
      // never a server restart under it. The same model shares the engine;
      // online replies run in parallel. Stop while waiting ends the wait.
      if (!isOnlineModel && !isExternalModel && preferredModel) {
        const holder = engineHolder(assistantId, preferredModel);
        if (holder) {
          const queueController = new AbortController();
          abortControllerRef.value = noSerialize(queueController);
          const line = `Waiting for ${holder.aiLabel} to finish`;
          state.messages = state.messages.map((m) =>
            m.id === assistantId ? { ...m, statusText: line, queued: true } : m,
          );
          beginTurn({
            id: assistantId,
            kind: "chat",
            aiId: selectedAi.id,
            agentKey: selectedAi.aiConfig?.agentPubKey ?? selectedAi.id,
            aiLabel: selectedAi.label,
            conversationHash: state.conversationHash,
            question: userInput.slice(0, 200),
            model: preferredModel,
            state: "queued",
            startedAt: Date.now(),
            user: { ...userMessage },
            assistant: { ...assistantMessage, statusText: line, queued: true },
            stopAtBoundary: null,
          }, queueController);
          const ok = await waitForEngine(assistantId, preferredModel, queueController.signal);
          if (!ok) {
            // Stopped while waiting: nothing was asked yet.
            state.messages = state.messages.filter((m) => m.id !== assistantId && m.id !== userMessage.id);
            state.isLoading = false;
            dropTurn(assistantId);
            if (abortControllerRef.value === queueController) abortControllerRef.value = null;
            return;
          }
          state.messages = state.messages.map((m) =>
            m.id === assistantId ? { ...m, statusText: undefined, queued: false } : m,
          );
          updateTurn(assistantId, { state: "running", assistant: { statusText: undefined, queued: false } });
        }
      }
      if (!isOnlineModel && !isExternalModel && preferredModel && preferredModel !== loadedNow) {
        console.log(
          "[useChat] Switching model:",
          currentModel,
          "->",
          preferredModel
        );
        props.isModelLoading.value = true;
        // The chip names the model being loaded, with the loading pulse -
        // not the one that was there (field 09-03: "Ministral" in orange
        // while the bubble said "Loading LFM2.5").
        props.currentModel.value = preferredModel;
        // This load belongs to THIS turn - say so on the bubble (the action
        // bar is turn-scoped; without a statusText it shows nothing).
        {
          const { formatModelDisplayName } = await import("../utils/modelNameFormatter");
          const loadingText = `Loading ${formatModelDisplayName(preferredModel)}...`;
          state.messages = state.messages.map((m) =>
            m.id === assistantId ? { ...m, statusText: loadingText } : m,
          );
        }
        try {
          props.modelLoadTime.value = Date.now();
          // Vision-capable models load with their projector already attached (the
          // backend pairs it whenever one exists), so an image turn never triggers a
          // mid-conversation reload. `withVision` is passed for completeness.
          // load_model blocks until the server reports healthy - no settle
          // delay needed (and the stream path health-checks again anyway).
          const { loadModelBounded } = await import("../utils/loadModelBounded");
          await loadModelBounded({ filename: preferredModel, withVision: needsVision, reason: "chat-switch" });
          props.currentModel.value = preferredModel;
          props.modelTooBig.value = false;
          props.modelIssue.value = "";
        } catch (error) {
          const errorMessage =
            error instanceof Error ? error.message : String(error);
          // The online door never follows a health question: those stay on
          // the device whatever the mode.
          const healthTurn = () => invoke<boolean>("is_medical_query", { query: userInput }).catch(() => false);
          if (errorMessage.includes("MODEL_ENGINE_CANNOT_START")) {
            // The OS will not run the engine binary: no model can load, so
            // never suggest a smaller model or a restart.
            props.currentModel.value = preferredModel;
            props.modelTooBig.value = true;
            props.modelIssue.value = "engine can't start";
            abortWith(JSON.stringify({
              code: "hardware_limit",
              title: "Offline models can't start on this computer yet",
              noDoor: await healthTurn(),
              message: `The AI engine in this version of Your Own AI needs a newer release of your operating system than this computer is running, so offline models will not load. Your computer and ${selectedAi.label}'s model are fine. A new version of Your Own AI, or an operating system update, fixes it.`,
            }));
          } else if (errorMessage.includes("MODEL_DEVICE_UNSUPPORTED")) {
            // Normally the backend retries on the processor and this never
            // surfaces - it reaches here only if that retry also failed.
            props.currentModel.value = preferredModel;
            props.modelTooBig.value = true;
            props.modelIssue.value = "not loaded";
            abortWith(JSON.stringify({
              code: "hardware_limit",
              title: "Your graphics card can't run AI models right now",
              message: `The app will use your processor instead. The retry didn't complete - restarting the app usually finishes the switch. On the processor, smaller models run best.`,
              // The retry not completing is ours: no door on it.
              noDoor: true,
            }));
          } else if (errorMessage.includes("MODEL_LOAD_CRASHED")) {
            props.currentModel.value = preferredModel;
            props.modelTooBig.value = true;
            props.modelIssue.value = "engine crashed";
            abortWith(
              `The AI engine crashed while loading ${selectedAi.label}'s model. This looks like a problem on our side, not your hardware - restarting the app may help, and the log file helps us fix it.`
            );
          } else if (errorMessage.includes("MODEL_FILE_REJECTED")) {
            // The engine could not read the file itself - not a size problem.
            props.currentModel.value = preferredModel;
            props.modelTooBig.value = true;
            props.modelIssue.value = "can't be read";
            abortWith(
              `${selectedAi.label}'s model file can't be read by this engine. On the Offline Models page, delete it and download it again - the catalog may point at a corrected copy. If it happens again, the model needs a newer engine than this release ships.`
            );
          } else if (errorMessage.includes("MODEL_TOO_LARGE")) {
            // Show it red in the header (name visible, not loaded) and tell the user.
            props.currentModel.value = preferredModel;
            props.modelTooBig.value = true;
            props.modelIssue.value = "too big";
            // A fine-tune override (context pin, everything-on-the-card) can
            // be the cause when one exists, and so can the model itself (a
            // person sets the rows after Auto has failed): say both.
            let tuned = false;
            try {
              const t = await invoke<{ context?: number; moe_cpu_layers?: number }>("tuning_get", { model: preferredModel });
              tuned = !!(t && (t.context != null || t.moe_cpu_layers != null));
            } catch { /* no tuning store */ }
            abortWith(
              tuned
                ? `${selectedAi.label}'s model didn't fit in this computer's graphics memory. It has Performance settings of its own: if it loaded before they were set, open Performance on that model on the Offline Models page, set the rows back to Auto and try again. If it did not load on Auto either, the model is too large for this computer.`
                : JSON.stringify({
                    code: "hardware_limit",
                    title: `${selectedAi.label}'s model is too large for this computer`,
                    message: `It needs more graphics memory than this machine has. A smaller model will run - on the Offline Models page, look for the "Full speed" badge.`,
                    offlineModels: true,
                    noDoor: await healthTurn(),
                  })
            );
          } else if (errorMessage.includes("MODEL_LOAD_TIMEOUT")) {
            props.currentModel.value = preferredModel;
            props.modelTooBig.value = true;
            props.modelIssue.value = "not loaded";
            abortWith(JSON.stringify({
              code: "hardware_limit",
              title: `${selectedAi.label}'s model took too long to load on this computer`,
              message: `The attempt was stopped and won't be retried this session. A smaller model will load quickly - on the Offline Models page, look for the "Full speed" badge.`,
              offlineModels: true,
              noDoor: await healthTurn(),
            }));
          } else if (errorMessage.includes("MODEL_FILE_UNREADABLE")) {
            props.currentModel.value = preferredModel;
            props.modelTooBig.value = true;
            props.modelIssue.value = "can't be read";
            abortWith(
              `${selectedAi.label}'s model file couldn't be opened from disk. Downloading it again from the Offline Models page usually fixes this - if it keeps happening, the log file shows why.`
            );
          } else if (errorMessage.includes("Your graphics card stopped answering")) {
            // Said in full by the core (card_lost.rs).
            abortWith(errorMessage);
          } else {
            if (errorMessage.includes("Model file not found") && holdForFirstModel()) return;
            abortWith(
              errorMessage.includes("Model file not found")
                ? "NO_MODELS_AVAILABLE"
                : `Failed to load model "${preferredModel}" for ${selectedAi.label}: ${errorMessage}`
            );
          }
          return;
        }
      }

      if (!currentModel && !preferredModel) {
        if (holdForFirstModel()) return;
        abortWith("NO_MODELS_AVAILABLE");
        return;
      }

      // Vision: an image turn needs the server to have a projector loaded.
      //  1. Reload the resolved model - pairs its own projector if it has one.
      //  2. Still can't see + Auto mode → transparently switch this turn to a
      //     downloaded vision model (Auto modes just do it).
      //  3. Still can't see → can't proceed (a pinned non-vision model, or no
      //     vision model downloaded). [2b: a pinned model will get an inline
      //     "switch?" card; no vision model → an inline download card.]
      // Online models handle vision on the proxy.
      if (needsVision && !isOnlineModel && preferredModel) {
        const { invoke } = await import("@tauri-apps/api/core");
        // Determine vision-readiness defensively. The gate below is OUTSIDE this
        // try so an image is NEVER silently sent to a model that can't see it,
        // even if a command errors (e.g. an old backend without find_vision_model).
        let visionReady = false;
        try {
          visionReady = await invoke<boolean>("is_vision_ready");
          console.log(
            `[Vision] image turn - model=${preferredModel} auto=${isAutoMode} ready=${visionReady}`,
          );
          // Turn-owned loads announce themselves on the bubble (the action
          // bar is turn-scoped and silent without a statusText).
          const sayLoading = async (filename: string) => {
            const { formatModelDisplayName } = await import("../utils/modelNameFormatter");
            const loadingText = `Loading ${formatModelDisplayName(filename)}...`;
            state.messages = state.messages.map((m) =>
              m.id === assistantId ? { ...m, statusText: loadingText } : m,
            );
          };
          if (!visionReady) {
            // Reload the resolved model to pair its own projector, if it has one.
            props.isModelLoading.value = true;
            await sayLoading(preferredModel!);
            const { loadModelBounded } = await import("../utils/loadModelBounded");
            await loadModelBounded({ filename: preferredModel, withVision: true, reason: "vision-reload" });
            props.currentModel.value = preferredModel;
            visionReady = await invoke<boolean>("is_vision_ready");
          }
          if (!visionReady && isAutoMode) {
            const qv = await queryVecPromise;
            const pick = await invoke<{ model: string; reason: string } | null>(
              "find_vision_model",
              { query: userInput, queryVec: qv ?? undefined },
            );
            console.log(`[Vision] auto-switch candidate: ${pick?.model ?? "none"}`);
            if (pick) {
              await sayLoading(pick.model);
              const { loadModelBounded } = await import("../utils/loadModelBounded");
              await loadModelBounded({ filename: pick.model, withVision: true, reason: "vision-auto-switch" });
              props.currentModel.value = pick.model;
              preferredModel = pick.model;
              routedReason = pick.reason;
              routedTask = "vision";
              visionReady = await invoke<boolean>("is_vision_ready");
            }
          }
        } catch (e) {
          console.warn("[Vision] readiness check failed:", e);
          visionReady = false;
        }
        if (!visionReady) {
          // Can't auto-resolve. Park the turn and surface an inline card: a
          // "switch?" card if a vision model is downloaded (pinned AI), or a
          // "download a vision model" card if none is. The card (chat route)
          // resends via state.pendingTurn.
          let visionModel: string | null = null;
          try {
            const qv = await queryVecPromise;
            const pick = await invoke<{ model: string; reason: string } | null>(
              "find_vision_model",
              { query: userInput, queryVec: qv ?? undefined },
            );
            visionModel = pick?.model ?? null;
          } catch {
            /* old backend / no command - treat as none */
          }
          state.pendingTurn = {
            userInput,
            chatAction,
            images,
            fileContext,
            visionModel: visionModel ?? "",
          };
          abortWith(
            JSON.stringify({
              code: "vision_needed",
              kind: visionModel ? "switch" : "download",
              aiLabel: selectedAi.label,
              visionModel: visionModel ?? "",
            }),
          );
          return;
        }
      }

      // Online vision: don't send an image to an online model that can't see it
      // (the grok-search 422). If it isn't vision-capable per the proxy catalog,
      // offer the offline vision path (or a download) via the same card. Checked
      // before consent - no point asking to send an image that won't be used.
      if (needsVision && isOnlineModel && preferredModel) {
        try {
          const { invoke } = await import("@tauri-apps/api/core");
          const onlineModels = await invoke<{ id: string; vision?: boolean }[]>(
            "list_online_models",
          );
          const m = onlineModels.find((x) => x.id === preferredModel);
          if (m && m.vision === false) {
            let visionModel: string | null = null;
            try {
              const qv = await queryVecPromise;
              const pick = await invoke<{ model: string; reason: string } | null>(
                "find_vision_model",
                { query: userInput, queryVec: qv ?? undefined },
              );
              visionModel = pick?.model ?? null;
            } catch {
              /* none */
            }
            state.pendingTurn = {
              userInput,
              chatAction,
              images,
              fileContext,
              visionModel: visionModel ?? "",
            };
            abortWith(
              JSON.stringify({
                code: "vision_needed",
                kind: visionModel ? "switch" : "download",
                aiLabel: selectedAi.label,
                visionModel: visionModel ?? "",
              }),
            );
            return;
          }
        } catch (e) {
          console.warn("[Vision] online capability check failed:", e);
        }
      }

      // Cloud consent: an attachment (image OR document) sent to an online model
      // leaves the device. Ask first, unless the user chose to always allow.
      if (
        isOnlineModel &&
        (images.length > 0 || !!fileContext) &&
        !consentGranted &&
        localStorage.getItem("allowAttachmentsOnline") !== "true"
      ) {
        state.pendingTurn = {
          userInput,
          chatAction,
          images,
          fileContext,
          visionModel: "",
        };
        abortWith(
          JSON.stringify({
            code: "cloud_consent",
            onlineLabel: selectedAi.label,
            hasImage: images.length > 0,
            hasDoc: !!fileContext,
          }),
        );
        return;
      }

      // A message that looks like it holds a password or a key, on its
      // way off this computer: asked first. This is the one question put
      // before a message is sent, and it is put only then.
      if ((isOnlineModel || isExternalModel) && !options?.keyAnswered) {
        const masked = await invoke<{ text: string; hidden: number }>("mask_text", { text: userInput }).catch(() => null);
        if (masked && masked.hidden > 0) {
          state.pendingTurn = { userInput, chatAction, images, fileContext, visionModel: "" };
          abortWith(JSON.stringify({ code: "key_ask", where: whereWords(preferredModel ?? ""), without: masked.text }));
          return;
        }
      }

      // An instruction about how to work is noted; the second time it is
      // given, the offer to keep it as a rule shows under the message.
      void hearInstruction(userInput, state.conversationHash, selectedAi.aiConfig?.foundingKey ?? selectedAi.aiConfig?.agentPubKey ?? null);

      // Cancel any ongoing request
      if (abortControllerRef.value) {
        abortControllerRef.value.abort();
      }
      const controller = new AbortController();
      if (state.cacheKey === pageKey) abortControllerRef.value = noSerialize(controller);
      // This turn's own conversation and place in it. New lets go of a reply
      // in flight (resetChat): the reply goes on recording where it started -
      // it used to read the PAGE's conversation when it finished, recording
      // into a new conversation, or into none, and a conversation started
      // after New was written onto the new page. The page is told only while
      // it still belongs to this turn.
      let turnConv: string | null = state.conversationHash;
      let turnSeq = state.messageSequence;
      const pageOwns = () => abortControllerRef.value === controller && state.cacheKey === pageKey;
      // A short reply can finish before its conversation is created; the
      // turn is then no longer the page's running one, but the page still
      // shows it and must learn its conversation, or the next message
      // would start a second conversation. Still this page (not left with
      // New), and this turn's reply is still on it (no other conversation
      // was opened).
      const pageHolds = () => pageOwns() || (state.cacheKey === pageKey && state.messages.some((m) => m.id === assistantId));
      // With no conversation yet: an earlier turn of this page may be
      // creating it (joined below, in preRecord), and this turn is the one
      // the next will join.
      const earlier = turnConv ? undefined : pageThreads.get(pageKey);
      let finishThread: () => void = () => {};
      const thread: PageThread | null = turnConv ? null : { conv: null, seq: turnSeq, done: Promise.resolve(), finish: () => {} };
      if (thread) {
        thread.done = new Promise<void>((resolve) => { finishThread = resolve; });
        thread.finish = () => {
          finishThread();
          if (pageThreads.get(pageKey) === thread) pageThreads.delete(pageKey);
        };
        pageThreads.set(pageKey, thread);
      }
      // Both places are taken now, before anything is written: the next
      // message starts after them, however long this turn's records take
      // (utils/messageOrder.ts).
      let places = placesFrom(turnSeq);
      const takePlaces = () => {
        places = placesFrom(turnSeq);
        turnSeq = places.next;
        if (pageOwns()) state.messageSequence = turnSeq;
        else if (pageHolds()) state.messageSequence = Math.max(state.messageSequence, turnSeq);
        if (thread) thread.seq = turnSeq;
      };
      takePlaces();
      state.stopAtBoundary = null;
      // The turn is registered at the app root from here on: it outlives
      // this page (utils/turns.ts). "chat" here - a tools session is the
      // agent path (useAgentSession), registered there.
      let turnOutcome: "done" | "stopped" | "error" = "done";
      // Set when the online model failed before its first word and a stand-in
      // was found (see the error handling below).
      let fallbackTo: { model: string; reason: string; task?: string; status?: string } | null = null;
      beginTurn({
        id: assistantId,
        kind: "chat",
        aiId: selectedAi.id,
        agentKey: selectedAi.aiConfig?.agentPubKey ?? selectedAi.id,
        aiLabel: selectedAi.label,
        conversationHash: state.conversationHash,
        question: userInput.slice(0, 200),
        model: preferredModel ?? null,
        state: "running",
        startedAt: Date.now(),
        user: { ...userMessage },
        assistant: { ...assistantMessage },
        stopAtBoundary: null,
      }, controller);

      // Records: the conversation and the user's message are written the
      // moment they are sent - in parallel with the request, never gating
      // it - so the conversation exists in your records while the reply is
      // still streaming (it used to appear only after the reply finished)
      // and the user's words survive a stopped, failed, or crashed reply.
      // The assistant turn is recorded when the reply finishes, or, when
      // stopped, as far as it got (flagged stopped). Same order as agent
      // sessions.
      const recordCtx = {
        holochainId: selectedAi.aiConfig?.agentPubKey as string | undefined,
        modelName: (preferredModel || currentModel || "unknown") as string,
        turnMode: "chat" as string,
      };
      let preRecord: Promise<{
        userMsgHash: string | null;
        userAttachment: Awaited<ReturnType<typeof buildAttachmentInfo>> | undefined;
        imageInfos: Awaited<ReturnType<typeof buildImageAttachmentInfo>>[] | undefined;
        appVersion: string;
      } | null> | null = null;

      // Health turns stay on the device whatever the mode: the reading-room
      // banner must never offer to send one online (turnIsMedical above).

      // Reading room: ask the app to make sure the running local model's
      // context holds a turn of `tokens`. "grew" = it reloaded with more
      // room; "ok" = it already held it (or the check could not run);
      // "refused" = nothing this machine can afford holds it - the turn is
      // parked and a plain-words banner explains (state.error).
      let roomCtx = 0; // the local model's window after the last reading-room check
      const growContextFor = async (tokens: number): Promise<"grew" | "ok" | "refused"> => {
        try {
          const { invoke } = await import("@tauri-apps/api/core");
          const r = await invoke<{ ctx: number; grew: boolean }>("ensure_context", {
            minTokens: tokens,
            model: preferredModel && preferredModel.endsWith(".gguf") ? preferredModel : null,
          });
          roomCtx = r.ctx;
          if (r.grew) console.log(`[LLM] reading room: context grown to ${r.ctx} for a ~${tokens}-token turn`);
          return r.grew ? "grew" : "ok";
        } catch (e) {
          const msg = e instanceof Error ? e.message : String(e);
          let info: Record<string, unknown> = {};
          try {
            info = JSON.parse(msg);
          } catch {
            /* not a structured refusal - let the request try */
          }
          if (info.code !== "context_exceeded") return "ok";
          state.pendingTurn = {
            userInput,
            chatAction,
            images: images ?? [],
            fileContext,
            visionModel: "",
          };
          // abortWith parks the turn: user bubble AND placeholder go (the
          // resend re-adds the bubble), loading clears, the banner shows.
          abortWith(JSON.stringify({
            ...info,
            aiId: selectedAi.id,
            aiLabel: selectedAi.label,
            aiModel: selectedAi.aiConfig?.model ?? null,
            hasAttachment: images.length > 0 || !!fileContext,
            medical: await turnIsMedical(),
          }));
          return "refused";
        }
      };

      // A web-search model researches for a long stretch (often 30-60s)
      // before its first visible text - mark the turn so the status line can
      // say what's actually happening instead of a generic "thinking".
      try {
        const { getCachedModels } = await import("../utils/modelCache");
        const searchingWeb =
          !!preferredModel?.startsWith("online:") &&
          getCachedModels().online?.find((m) => m.id === preferredModel)?.category ===
            "web_search";
        if (searchingWeb) {
          state.messages = state.messages.map((m) =>
            m.id === assistantId ? { ...m, searchingWeb: true } : m,
          );
        }
      } catch {
        /* status nicety only */
      }

      // Join the parallel classifier: the mode first matters HERE (prompt,
      // max_tokens, thinking capture). Precedence: explicit sparkle →
      // classifier → the AI's default mode → chat.
      const classifierMode = await classifyPromise;
      const turnMode: TurnMode =
        actionMode || classifierMode || selectedAi.aiConfig.defaultMode || "chat";
      const turnModeAuto = !actionMode && !!classifierMode;
      // Reflect a classifier upgrade on the already-visible bubble.
      if (turnMode !== provisionalMode || turnModeAuto) {
        state.messages = state.messages.map((m) =>
          m.id === assistantId ? { ...m, turnMode, turnModeAuto } : m,
        );
      }

      try {
        // Memory: the block was kicked off in parallel right after the
        // optimistic UI - by now routing/model-load usually paid for it.
        // What the person waits for before the model is asked anything, by
        // step, in one log line per turn.
        const sendBegan = submittedAt;
        const waited: string[] = [];
        waited.push(`model chosen by ${Date.now() - sendBegan}`);
        const lap = (what: string) => waited.push(`${what} by ${Date.now() - sendBegan}`);
        const turnMemory = await memoryPromise;
        lap("memory's system part");
        const userMemory = turnMemory?.systemPart ?? "";
        // Report mode: a model that thinks by itself gets the ceremony-free
        // prompt (its thinking arrives as reasoning already): a local model
        // whose template thinks, and an online model the catalog says does.
        const nativeThinking =
          turnMode === "report" &&
          !!preferredModel &&
          !preferredModel.startsWith("external:") &&
          (await invoke<boolean>("model_thinks_natively", { model: preferredModel }).catch(() => false));
        let systemPrompt = buildSystemPrompt(
          selectedAi,
          disposition,
          turnMode,
          userMemory,
          needsVision,
          nativeThinking,
          userInput
        );
        // Skills: the ones chosen for this AI. Chat has no tool use, so the
        // Rust side picks the skill whose description matches the question
        // and sends its full text; the rest ride as a one-line index.
        const skillsBlock = await skillsPromptBlock(
          activeSkills(selectedAi.aiConfig),
          userInput,
          await queryVecPromise,
        );
        if (skillsBlock.block) systemPrompt += "\n\n" + skillsBlock.block;
        lap("skills");
        const skillsUsed = skillsBlock.names;
        // Tools (MCP servers) work in projects only for now - chat has no
        // tool loop. Tell the model, so an AI that carries Playwright says
        // "open a project with me" instead of guessing what a page says.
        const tools = activeTools(selectedAi.aiConfig);
        if (tools.length) {
          systemPrompt +=
            `\n\nTools you carry: ${tools.join(", ")}. They are not available on this turn - the helper that runs them (Projects, from Add-ons > Components) is not installed or could not start. ` +
            "If the person asks for something one of these tools would do - opening a web page, controlling a program or a device - say plainly that it needs Projects installed, and do not pretend to have done it.";
        }

        // Generous ceiling - the prompt shapes the actual length; this just prevents
        // truncation. Report mode gets extra headroom because the <think> pass + a
        // comprehensive report can crowd the base ceiling. Capable/online models use
        // it; local models are capped to their context window by the server anyway.
        const dispositionOption = responseLengthOptions.find(
          (opt) => opt.id === disposition
        );
        const maxTokens =
          turnMode === "report" ? 16384 : (dispositionOption?.maxTokens || 8192);
        // Per-AI generation settings: this AI's own values over the global
        // layer; undefined = the model default in Rust. Live, per request.
        const sampling = wireSampling(selectedAi.aiConfig);

        let fullResponse = "";
        // The reply reached its length limit, or the context is full.
        let cut = false;
        let updateCount = 0;
        let lastFlushAt = 0;
        let firstChunkTime: number | null = null;
        let tokenUsage: {
          prompt_tokens: number;
          completion_tokens: number;
          total_tokens: number;
          provider_fingerprint?: string | null;
          tokens_per_second?: number | null;
          prompt_per_second?: number | null;
          engine?: string | null;
        } | null = null;
        // The pages the chat read ride into the record as sources (address
        // and title, never the page text), like a search model's results.
        let sources: { url: string; title: string }[] | null = pagesRead.length ? [...pagesRead] : null;

        // Thinking belongs to report mode (forces native reasoning via enable_thinking
        // → Thoughts button + transcript + live box). Dispositions are purely length.
        // "Always report" is served by an AI's defaultMode = report. Spontaneous
        // <think> on any mode is still parsed by extractThinkingFromContent.
        // Chat mode takes the router's verdict: a known-hard question thinks
        // on a model whose reasoning can be switched. Report and code keep
        // their own rule.
        const captureThinking = turnMode === "report" || (turnMode === "chat" && routedThink === true);

        // Reasoning effort: frontier reasoning models think for seconds at
        // their DEFAULT effort before the first token - even on small talk.
        // A plain conversational turn asks for low effort; anything the
        // classifier upgraded (report/code), an explicit sparkle, an image
        // turn, or a turn the classifier never judged keeps the provider
        // default. The proxy forwards the dial only to providers that
        // support it.
        const classifierJudged = !actionMode && smartMode;
        const reasoningEffort =
          turnMode === "chat" && routedThink === true
            ? ("high" as const)
            : turnMode === "chat" && (routedThink === false || (classifierJudged && !needsVision))
              ? ("low" as const)
              : undefined;

        // Reading room, BEFORE sending: the turn counted by the running
        // model's own tokenizer, against its context. Only local models have
        // a context the app owns. The server's count corrects any miss on a
        // 400 below (a model that loaded after this count, say).
        // Documents from the library: sized to the room the model really
        // has. Online: eight passages. Local: whatever fits beside the prompt,
        // the history and the reply, so a small pinned window is never
        // overrun (dev 2026-09-06: a 4K pin with five passages trimmed the
        // persona off the front).
        let docContext = "";
        // What memory found beside the question, and the record of it that
        // is stored with the reply.
        let foundMemory: TurnMemory | null = null;
        let givenRecord: Record<string, unknown> | undefined;
        // Which of the AI's documents had passages given to the model this turn
        // (shown under Sources; names and counts are recorded with the reply).
        let libraryGiven: LibraryDocGiven[] = [];
        {
          const qvec = await queryVecPromise;
          // Online: no measured limit (the block caps itself). Local: the
          // room left in the window after the prompt and the history.
          let room = Number.POSITIVE_INFINITY;
          if (!isOnlineModel && !isExternalModel) {
            const base = await turnTokensFor(state.messages, userInput, fileContext, images.length, systemPrompt);
            lap("turn counted");
            await growContextFor(base);
            lap("room checked");
            room = roomCtx > 0 ? Math.max(0, roomCtx - base) : 0;
          }
          const before = [...state.messages].reverse().find((m) => m.role === "user" && m.content !== userInput)?.content;
          // The reply before this one, and whether memory gave it anything:
          // a follow-up that points back gets what that question got.
          const earlierReply = [...state.messages].reverse().find((m) => m.role === "assistant" && !!m.content && m.id !== assistantId);
          // What memory finds for this question, sized to the room; the
          // documents get the room it leaves.
          foundMemory = await memoryForTurn(further ? further.question : userInput, {
            aiId: selectedAi.id,
            foundingKey: selectedAi.aiConfig?.foundingKey ?? selectedAi.aiConfig?.agentPubKey ?? null,
            conversationHash: state.conversationHash,
            hasEarlier: state.messages.some((m) => m.role === "assistant" && !!m.content && m.id !== assistantId),
            // Looking further searches for the earlier question, not for
            // these words: it is embedded where the search runs.
            queryVec: further ? undefined : qvec,
            room: {
              windowTokens: roomCtx > 0 ? roomCtx : null,
              roomTokens: Number.isFinite(room) ? Math.floor(room) : null,
              model: isOnlineModel || isExternalModel ? null : preferredModel,
              further: !!further,
              online: isOnlineModel || isExternalModel,
              memoryShared: await sharedNow,
              previousQuestion: before ?? null,
              previousGave: earlierReply ? replyGaveFromMemory(earlierReply.given) : null,
              previousReply: earlierReply?.content?.slice(0, 2000) ?? null,
            },
          }).catch(() => null);
          lap("memory searched");
          if (foundMemory?.beforeQuestion && Number.isFinite(room)) {
            const used = await invoke<number>("count_tokens", { text: foundMemory.beforeQuestion }).catch(() => Math.ceil(foundMemory!.beforeQuestion!.length / 3));
            room = Math.max(0, room - used);
          }
          // A follow-up is also searched together with the question before it.
          const followUp = followUpQuery(before, userInput);
          const followUpVec = followUp
            ? await import("../utils/embeddings").then(({ embedQueryBounded }) => embedQueryBounded(followUp)).catch(() => null)
            : null;
          const recalled = await loadDocumentContextUsed(
            // A reply made off this computer is given more passages. A
            // model on it keeps eight whatever its window: with twelve, a
            // small model answered a question no note answers by making
            // something up (measured, four runs of four), and with eight
            // it said so.
            selectedAi.id, qvec, room, isOnlineModel || isExternalModel ? 12 : 8, followUpVec,
            addressesInQuestion > 0 ? RECALL_BEST_FOR_PAGE_QUESTION : undefined,
            userInput,
          );
          docContext = recalled.text;
          libraryGiven = recalled.used;
          lap("documents searched");
        }
        // The person's turn as sent, put together in one place: the file,
        // the pages, the document passages, what memory found, the question
        // as typed, memory's state note. For this turn only; the record and
        // the bubble keep the question as typed.
        {
          const last = chatHistory[chatHistory.length - 1];
          const wire = assembleUserTurn({
            file: fileContext,
            pages: webPagesBlock,
            docs: docContext,
            before: foundMemory?.beforeQuestion,
            // The size for this question goes with it as sent, on a chat
            // turn (a report or code turn has its own shape): Auto's size,
            // or Detailed's line for a quick question.
            question: options?.moreDetail
              ? userInput + MORE_DETAIL_ASK
              : turnMode === "chat"
                ? userInput + lengthAsk(disposition, userInput)
                : userInput,
            after: foundMemory?.afterQuestion,
          });
          if (typeof last.content === "string") last.content = wire;
          else {
            const t = last.content.find((p) => p.type === "text");
            if (t && "text" in t) t.text = wire;
          }
          if (foundMemory?.given) givenRecord = { ...foundMemory.given, fingerprint: await sha256Hex(wire) };
        }
        memoryGaveSomething((((foundMemory as TurnMemory | null)?.given as { search?: { given?: number } } | undefined)?.search?.given ?? 0) > 0);
        if (!isOnlineModel && !isExternalModel) {
          const estTokens = await turnTokensFor(state.messages, userInput, fileContext, images.length, systemPrompt + "\n" + docContext);
          if ((await growContextFor(estTokens)) === "refused") return;
          lap("room checked again");
          uiLog(`[send] before the model: ${waited.join(", ")} ms`);
          if (roomCtx > 0 && estTokens > roomCtx) {
            // A fine-tune pin held the window below this turn: say so on the
            // bubble rather than let the engine trim the prompt silently.
            const note = `This model is set to ${roomCtx.toLocaleString()} tokens in its Performance settings and this turn needs about ${estTokens.toLocaleString()} - the reply may miss parts. Set the context back to Auto on the Offline Models page for full answers.`;
            state.messages = state.messages.map((m) => (m.id === assistantId ? { ...m, statusText: note } : m));
          }
        }

        {
          const lastUser = chatHistory[chatHistory.length - 1];
          const shown = typeof lastUser?.content === "string" ? lastUser.content : JSON.stringify(lastUser?.content ?? null);
          // Lengths only: a log never carries what a person wrote.
          uiLog(`[web] last user message on the wire: ${shown.length} chars`);
        }
        // Write the user's side now (see recordCtx above). Not awaited: the
        // request below goes out immediately; the assistant record awaits
        // this promise later.
        recordCtx.turnMode = turnMode;
        preRecord = (async () => {
          const recHolochainId = recordCtx.holochainId;
          if (!recHolochainId) return null;
          if (state.skipNextUserRecord) {
            // A resend after the app grew the context: the user turn was
            // recorded by the first attempt; only the reply is new.
            state.skipNextUserRecord = false;
            const appVersion = await import("@tauri-apps/api/app")
              .then((m) => m.getVersion())
              .catch(() => "unknown");
            const userAttachment = fileContext ? await buildAttachmentInfo(fileContext) : undefined;
            const imageInfos =
              images.length > 0
                ? await Promise.all(images.map((url, i) => buildImageAttachmentInfo(url, i)))
                : undefined;
            return { userMsgHash: null, userAttachment, imageInfos, appVersion };
          }
          try {
            if (!turnConv && earlier) {
              // The earlier turn's records first, so this one follows them.
              await Promise.race([earlier.done, new Promise<void>((r) => setTimeout(r, THREAD_WAIT_MS))]);
              // Also when the page was left with New meanwhile: both were
              // asked in the one chat.
              if (earlier.conv) {
                turnConv = earlier.conv;
                turnSeq = earlier.seq;
                if (thread) thread.conv = turnConv;
                takePlaces();
                uiLog(`[turns] ${assistantId.slice(0, 8)} joins conversation ${turnConv.slice(0, 12)}, which an earlier message was still creating`);
                if (pageOwns()) { state.conversationHash = turnConv; state.messageSequence = turnSeq; }
                else if (pageHolds() && !state.conversationHash) { state.conversationHash = turnConv; state.messageSequence = Math.max(state.messageSequence, turnSeq); }
                updateTurn(assistantId, { conversationHash: turnConv });
              }
            }
            if (!turnConv) {
              // Use the first user message as the conversation title
              const title = userInput.length > 80
                ? userInput.substring(0, 80) + "..."
                : userInput;
              uiLog(`[turns] ${assistantId.slice(0, 8)} starts a conversation (an earlier turn of this page: ${earlier ? (earlier.conv ? "made one" : "made none") : "none"})`);
              const hash = await startConversation(
                recHolochainId,
                selectedAi.label,
                recordCtx.modelName,
                title,
              );
              console.log("[Holochain] Conversation started:", hash);
              if (!hash) {
                console.warn("[Holochain] Failed to start conversation");
                return null;
              }
              turnConv = hash;
              if (thread) thread.conv = hash;
              uiLog(`[turns] conversation ${hash.slice(0, 12)} started for ${assistantId.slice(0, 8)}; page owns the turn: ${pageOwns()}, still shows it: ${pageHolds()}`);
              if (pageOwns() || (pageHolds() && !state.conversationHash)) {
                state.conversationHash = hash;
                state.messageSequence = Math.max(state.messageSequence, turnSeq);
              }
              updateTurn(assistantId, { conversationHash: hash });
            }
            const appVersion = await import("@tauri-apps/api/app")
              .then((m) => m.getVersion())
              .catch(() => "unknown");
            // Record user message - with the attached context the model
            // actually received (hash always; full content under the cap).
            const userAttachment = fileContext
              ? await buildAttachmentInfo(fileContext)
              : undefined;
            const imageInfos =
              images.length > 0
                ? await Promise.all(
                    images.map((url, i) => buildImageAttachmentInfo(url, i)),
                  )
                : undefined;
            const userMsgHash = await recordMessage(
              recHolochainId,
              turnConv!,
              "user",
              userInput,
              places.question,
              "user",
              undefined,
              undefined,
              {
                mode: turnMode,
                attachments: userAttachment,
                images: imageInfos,
              },
            );
            console.log("[Holochain] User message recorded");
            return { userMsgHash, userAttachment, imageInfos, appVersion };
          } catch (e) {
            console.warn("[Holochain] Transcript recording failed (user turn):", e);
            return null;
          }
        })();

        for await (const chunk of llamaServerApi.chatCompletion(
          chatHistory,
          systemPrompt,
          controller.signal,
          maxTokens,
          captureThinking,
          preferredModel || undefined,
          undefined,
          reasoningEffort,
          state.cacheKey,
          sampling
        )) {
          if (chunk.type === "status") {
            props.isModelLoading.value = true;
            state.messages = state.messages.map((m) =>
              m.id === assistantId
                ? { ...m, statusText: chunk.content, isLoading: true, content: "" }
                : m
            );
            continue;
          }

          if (chunk.type === "search_status") {
            // Live web-search progress - status line only; deliberately does
            // NOT touch isModelLoading (nothing is loading).
            state.messages = state.messages.map((m) =>
              m.id === assistantId ? { ...m, statusText: chunk.content } : m,
            );
            continue;
          }

          if (chunk.type === "usage") {
            tokenUsage = chunk.data;
            continue;
          }

          if (chunk.type === "sources") {
            sources = chunk.data;
            continue;
          }

          if (chunk.type === "cut") {
            cut = true;
            continue;
          }

          // chunk.type === "text"
          if (updateCount === 0) {
            firstChunkTime = Date.now();
            props.isModelLoading.value = false;
            state.messages = state.messages.map((m) =>
              m.id === assistantId
                ? { ...m, statusText: undefined }
                : m
            );
          }

          fullResponse += chunk.content;
          updateCount++;

          // The person sent something while this reply was streaming: finish
          // the sentence, then stop (the check after the loop records the
          // partial as stopped). While the model is still thinking there is
          // no sentence to finish - stop now.
          // The boundary comes from this page, or from the turn at the root (a
          // page that left and came back asks through the turn).
          const boundaryAsked = state.stopAtBoundary ?? getTurn(assistantId)?.stopAtBoundary ?? null;
          if (boundaryAsked !== null) {
            const { thinking: thoughtSoFar, contentWithoutThinking: visible } =
              extractThinkingFromContent(fullResponse);
            const cut = visible.trim() ? boundaryIndex(visible, boundaryAsked) : 0;
            if (cut !== null) {
              // Keep the reply up to the end of that sentence (a chunk may
              // have run on into the next one).
              state.messages = state.messages.map((m) =>
                m.id === assistantId
                  ? { ...m, content: visible.slice(0, cut), thinking: thoughtSoFar || m.thinking }
                  : m,
              );
              controller.abort();
              break;
            }
          }

          // Throttle UI flushes to ~20/s. Fast models emit 40-70 chunks/s and
          // each flush re-parses the whole accumulated reply and replaces the
          // messages array - per-chunk that's quadratic work the screen can't
          // even display. The final parse after the loop always runs, so a
          // trailing partial between flushes is never lost.
          const now = Date.now();
          if (now - lastFlushAt < 50) continue;
          lastFlushAt = now;

          // Skip the multi-regex parse entirely when no marker is present
          // (the common case - most chat replies have no thinking/wrappers).
          const { thinking, contentWithoutThinking } = PARSE_MARKERS_RE.test(fullResponse)
            ? extractThinkingFromContent(fullResponse)
            : { thinking: "", contentWithoutThinking: fullResponse };

          // Always save thinking - models like Qwen 3.5 produce <think> even in chat mode
          state.messages = state.messages.map((m) =>
            m.id === assistantId
              ? {
                  ...m,
                  content: contentWithoutThinking,
                  thinking: thinking || undefined,
                  statusText: undefined,
                  isLoading: true,
                }
              : m
          );
          updateTurn(assistantId, { assistant: { content: contentWithoutThinking, thinking: thinking || undefined, statusText: undefined, isLoading: true } });
        }

        // Stopped by the person: the stream ends quietly (the app closes
        // it), so say so here - the stopped branch below keeps the partial,
        // marks it stopped and records it that way. Without this a stopped
        // reply was saved as a finished one.
        if (controller.signal.aborted) {
          throw new DOMException("Stopped by the person", "AbortError");
        }

        // A reply with no text at all (not even thinking): the model spent
        // its whole turn on a non-text channel - a tool-call format the stop
        // list cut before it streamed, or a bare end-of-turn. Ask once more,
        // steered plainly to words; works for any model, no name checks. A
        // second empty run falls through to the honest message below.
        // Set when the second ask itself did not go through (the engine
        // stopped, the request was refused): that is not the model answering
        // with nothing, and the message below must not say it is.
        let retryDidNotRun = false;
        // A reply that is only the line above a passage memory gave (the
        // model began to cite and ended there) answers nothing either: the
        // same one more ask, and the first reply stands if that one fails.
        // A reply that copies a passage out, line above it and all, answers
        // nothing either, and is asked again the same way.
        const saidFirst = extractThinkingFromContent(fullResponse).contentWithoutThinking;
        const dateLineOnly =
          !!fullResponse.trim() &&
          (onlyADateLine(saidFirst, foundMemory?.beforeQuestion) || opensWithADateLine(saidFirst, foundMemory?.beforeQuestion)?.kind === "copy");
        // A reply that is all thinking and no answer (a small model spent
        // its turn on the thought; seen 2026-12-03, the bubble showed only
        // "Show Thoughts"): asked once more with thinking off. If that
        // brings nothing either, the first reply stands and the sentence
        // below says what happened.
        const thoughtsOnly = !!fullResponse.trim() && !saidFirst.trim();
        const firstReply = fullResponse;
        if ((!fullResponse.trim() || dateLineOnly || thoughtsOnly) && !controller.signal.aborted) {
          console.warn(`[Chat] ${dateLineOnly ? "a date line alone or a copied passage" : "empty reply"} - one retry with a plain-words steer`);
          uiLog(`[chat] ${dateLineOnly ? "a reply that was only the line above a passage, or a copy of one" : `empty reply after ${updateCount} update(s)`} - one retry with a plain-words steer`);
          if (thoughtsOnly) uiLog("[chat] the reply was all thinking and no answer - asked once more with thinking off");
          if (dateLineOnly || thoughtsOnly) fullResponse = "";
          const firstCut = cut;
          cut = false;
          state.messages = state.messages.map((m) =>
            m.id === assistantId
              ? { ...m, statusText: "Asking again...", isLoading: true }
              : m
          );
          const steer =
            systemPrompt +
            (dateLineOnly
              ? "\n\nAnswer the question in full sentences of your own. A date, the name of a conversation, or a passage copied out is not an answer."
              : thoughtsOnly
                ? "\n\nGive the answer itself now, in plain sentences. Do not think it over first."
                : "\n\nAnswer in plain sentences only. Do not use any tool-call or function-call format - no tools are available in this conversation.");
          // On this computer's engine the second ask may not end before it
          // has begun: its first visible character must be something other
          // than a space, a control character or a digit. Asked again the
          // same way, a model that ended at once tends to do it again
          // (measured 11-18 on a model whose template forces a thought: 12
          // of 30 second asks empty; with the rule 0 of 65, but forced to
          // say anything it gave a stray digit four times in ten; with no
          // digit first, right answers 143 of 150). An answer that is a
          // number still comes, after the model's own empty thought tags or
          // in words. Online services take no such rule and get none.
          const mustBegin = !isOnlineModel && !isExternalModel ? (dateLineOnly ? SECOND_ASK_AFTER_DATE_LINE_GRAMMAR : SECOND_ASK_GRAMMAR) : undefined;
          try {
            for await (const chunk of llamaServerApi.chatCompletion(
              chatHistory,
              steer,
              controller.signal,
              maxTokens,
              thoughtsOnly ? false : captureThinking,
              preferredModel || undefined,
              mustBegin,
              thoughtsOnly ? ("low" as const) : reasoningEffort,
              state.cacheKey,
              sampling
            )) {
              if (chunk.type === "usage") {
                tokenUsage = chunk.data;
                continue;
              }
              if (chunk.type === "cut") cut = true;
              if (chunk.type !== "text") continue;
              if (firstChunkTime === null) firstChunkTime = Date.now();
              fullResponse += chunk.content;
              const now = Date.now();
              if (now - lastFlushAt < 50) continue;
              lastFlushAt = now;
              state.messages = state.messages.map((m) =>
                m.id === assistantId
                  ? { ...m, content: fullResponse, statusText: undefined, isLoading: true }
                  : m
              );
            }
            // A stray control character or a lone closing thought tag before
            // the words (seen twice in 150) is not part of the answer.
            fullResponse = fullResponse.replace(/^[\u0000-\u001f]+/, "").replace(/^\s*<\/think>\s*/, "");
            uiLog(`[chat] the second ask answered with ${fullResponse.trim().length} character(s)${mustBegin ? ", held to begin with a visible character" : ""}`);
          } catch (e) {
            console.warn("[Chat] plain-words retry failed:", e);
            uiLog(`[chat] the second ask did not go through: ${String(e).slice(0, 160)}`);
            retryDidNotRun = true;
          }
          // The first reply was words, if too few: it stands when the
          // second ask brought nothing.
          if ((dateLineOnly || thoughtsOnly) && !extractThinkingFromContent(fullResponse).contentWithoutThinking.trim()) {
            fullResponse = firstReply;
            cut = firstCut;
            retryDidNotRun = false;
          }
        }
        // The person's own hardware (this computer or their server) said
        // it does not know, on an AI that may answer online and with a
        // plan: the question goes online once, to the model that searches
        // (the Everyday model when the web is off), and this reply gives
        // way to that one. A name the device has never heard of is a
        // question for the live web, so this holds wherever the question
        // was kept home, a job the person put on their own hardware
        // included. Never: a health question or a conversation that holds
        // one (it would travel with this one), a question about the
        // person's own things or one memory gave something for, a turn
        // with an attachment (those go online only when asked), the most
        // private setting or no plan (the router answers with nothing).
        if (
          aiModelSetting === "auto:online-offline" &&
          !modelOverride &&
          !options?.fallback &&
          !isOnlineModel &&
          images.length === 0 &&
          !fileContext &&
          !controller.signal.aborted &&
          !/health/.test(routedReason ?? "") &&
          !state.messages.some((m) => m.routingReason?.startsWith("a health question"))
        ) {
          const { saysItDoesNotKnow } = await import("../utils/didNotKnow");
          const { asksAboutTheirOwn } = await import("../utils/liveOffer");
          const said = extractThinkingFromContent(fullResponse).contentWithoutThinking;
          if (saysItDoesNotKnow(said) && !asksAboutTheirOwn(userInput) && !replyGaveFromMemory(givenRecord) && !(await turnIsMedical())) {
            const { lastKnownEntitled } = await import("../utils/entitlement");
            const next =
              // Not known yet counts as maybe: the router refuses for a
              // person it knows has no plan, and the service has the last word.
              lastKnownEntitled() !== "no"
                ? await invoke<{ model: string; name: string; reason: string } | null>("online_when_device_did_not_know", {
                    task: routedTask,
                    webOff: !webAllowed,
                    onlineFresh: localStorage.getItem("routingOnlineFresh") || undefined,
                    onlineEveryday: localStorage.getItem("routingOnlineEveryday") || undefined,
                  }).catch(() => null)
                : null;
            if (next?.model.startsWith("online:")) {
              uiLog(`[online] the device said it does not know - asking ${next.name} once`);
              fallbackTo = { model: next.model, reason: next.reason, task: routedTask, status: "Checking online.." };
              throw new Error(DEVICE_DID_NOT_KNOW);
            }
          }
        }
        // A reply that reached its length limit goes on by itself: the rest
        // is asked for and put after what is whole of it, until it is
        // finished, a few times at most, and only while the model has room.
        // What is still unfinished then says so under the reply. Until 0.9.9
        // it ended in the middle of a line and looked finished.
        if (cut && !controller.signal.aborted) {
          const { GO_ON_AT_MOST, ROOM_TO_GO_ON, goesInCircles, goOnWords, joined, wholePart } = await import("../utils/replyGoesOn");
          const first = extractThinkingFromContent(fullResponse);
          let visible = first.contentWithoutThinking;
          const asText = (m: { content: unknown }) => (typeof m.content === "string" ? m.content : Array.isArray(m.content) ? m.content.map((p: { text?: string }) => p.text ?? "").join("\n") : "");
          for (let round = 1; cut && round <= GO_ON_AT_MOST && visible.trim(); round++) {
            if (goesInCircles(visible)) {
              uiLog("[chat] the reply reached its length limit going in circles - not asked for more");
              break;
            }
            const kept = wholePart(visible);
            if (!isOnlineModel && !isExternalModel) {
              const need = (await turnTokensFor([{ content: kept }], chatHistory.map(asText).join("\n"), null, images.length, systemPrompt)) - 1_500 + ROOM_TO_GO_ON;
              // Not growContextFor: a refusal there takes the whole turn back.
              const room = await invoke<{ ctx: number }>("ensure_context", {
                minTokens: need,
                model: preferredModel?.endsWith(".gguf") ? preferredModel : null,
              }).then((r) => r.ctx, () => -1);
              if (room < 0 || (room > 0 && need > room)) {
                uiLog(`[chat] the reply reached its length limit and there is no room for more of it (needs about ${need} tokens)`);
                break;
              }
            }
            uiLog(`[chat] the reply reached its length limit - asking for the rest (${round})`);
            cut = false;
            let part = "";
            try {
              for await (const chunk of llamaServerApi.chatCompletion(
                [...chatHistory, { role: "assistant" as const, content: kept }, { role: "user" as const, content: goOnWords(kept) }],
                systemPrompt,
                controller.signal,
                maxTokens,
                false,
                preferredModel || undefined,
                undefined,
                "low" as const,
                state.cacheKey,
                sampling
              )) {
                if (chunk.type === "cut") cut = true;
                if (chunk.type === "usage") {
                  const sofar = tokenUsage?.completion_tokens ?? 0;
                  tokenUsage = { ...chunk.data, completion_tokens: sofar + chunk.data.completion_tokens, total_tokens: chunk.data.total_tokens + sofar };
                }
                if (chunk.type !== "text") continue;
                part += chunk.content;
                const shown = joined(kept, extractThinkingFromContent(part).contentWithoutThinking);
                // The person sent something meanwhile: the same rule as above.
                const boundaryAsked = state.stopAtBoundary ?? getTurn(assistantId)?.stopAtBoundary ?? null;
                const stopAt = boundaryAsked !== null ? boundaryIndex(shown, boundaryAsked) : null;
                const now = Date.now();
                if (stopAt === null && now - lastFlushAt < 50) continue;
                lastFlushAt = now;
                const content = stopAt === null ? shown : shown.slice(0, stopAt);
                state.messages = state.messages.map((m) => (m.id === assistantId ? { ...m, content, isLoading: true } : m));
                updateTurn(assistantId, { assistant: { content, isLoading: true } });
                if (stopAt !== null) {
                  controller.abort();
                  break;
                }
              }
            } catch (e) {
              if (controller.signal.aborted) throw e;
              uiLog(`[chat] the rest of the reply did not come: ${String(e).slice(0, 160)}`);
              cut = true;
              if (!part.trim()) break;
            }
            if (controller.signal.aborted) throw new DOMException("Stopped by the person", "AbortError");
            const more = extractThinkingFromContent(part).contentWithoutThinking;
            if (!more.trim()) {
              cut = true;
              break;
            }
            visible = joined(kept, more);
          }
          fullResponse = first.thinking ? `<think>\n${first.thinking}\n</think>\n${visible}` : visible;
        }
        // The line above a passage, when the model's own answer follows it,
        // reads as a plain citation.
        fullResponse = withAPlainCitation(fullResponse, foundMemory?.beforeQuestion);

        // Calculate tokens per second
        const streamEndTime = Date.now();
        let tokensPerSecond: number | undefined;
        if (tokenUsage && tokenUsage.tokens_per_second && tokenUsage.tokens_per_second > 0) {
          // The local server's own measurement - exact, and right for short
          // replies where the app's first-to-last-chunk clock is not.
          tokensPerSecond = Math.round(tokenUsage.tokens_per_second * 10) / 10;
        } else if (tokenUsage && firstChunkTime) {
          // Wall clock from the first streamed chunk: content arrives in whole
          // lines, so a reply that lands as one chunk has no measurable span -
          // only trust spans long enough to mean something.
          const durationSec = (streamEndTime - firstChunkTime) / 1000;
          if (durationSec >= 0.5 && tokenUsage.completion_tokens >= 16) {
            tokensPerSecond = Math.round((tokenUsage.completion_tokens / durationSec) * 10) / 10;
            // This machine's measured speed for an offline model file - what
            // the Models page shows as "~N tok/s measured" (never a bench number).
          }
        }
        // The machine's measured speed per model is recorded engine-side
        // (model-stats.json) from the same server timing; the Models page
        // and the router read that one source.

        // Finalize
        const { thinking: finalThinking, contentWithoutThinking: finalContent } =
          extractThinkingFromContent(fullResponse);

        // If the model only produced thinking with no visible content, show a
        // fallback. Empty even after the plain-words retry gets an honest
        // sentence instead of a blank bubble (a canceled turn stays blank).
        const displayContent =
          finalContent ||
          (finalThinking
            ? "(The model's response was all internal reasoning. Try asking again or use a different model.)"
            : controller.signal.aborted
              ? ""
              : retryDidNotRun
                ? "(No reply came back, and asking again did not go through. Try asking again.)"
                : "(The model returned an empty reply twice - it may not sit well with this AI's setup. Try asking again, or pick a different model for this AI.)");

        // The reply's quotations are checked against what it was given (no
        // model): which passages it quoted, which quotes are in none of
        // them, and the line the reply gets.
        let replyLine: ReplyLine | undefined;
        let lookFurther: { question: string } | undefined;
        let quotesNotGiven: string[] | undefined;
        if (givenRecord) {
          const checked = await invoke<{ check: { quoted: boolean[]; notGiven: string[] }; given: Record<string, unknown> | null; line: ReplyLine | null; lookFurther?: boolean }>(
            "memory_reply_checked",
            { reply: displayContent, given: givenRecord, texts: foundMemory?.givenTexts ?? [], question: userInput },
          ).catch(() => null);
          if (checked) {
            if (checked.given) givenRecord = checked.given;
            replyLine = checked.line ?? undefined;
            // Only the closest results were given and the reply used none:
            // the one offer above the message box, for this reply only.
            if (checked.lookFurther) lookFurther = { question: further ? further.question : userInput };
            quotesNotGiven = checked.check.notGiven.length ? checked.check.notGiven : undefined;
            // An exchange the reply quoted word for word answered something
            // the person asked: it is kept, once, with no model involved.
            if (checked.check.quoted.some(Boolean)) {
              void invoke("memory_keep_quoted", {
                reply: displayContent,
                given: givenRecord,
                texts: foundMemory?.givenTexts ?? [],
                ai: selectedAi.aiConfig?.foundingKey ?? selectedAi.aiConfig?.agentPubKey ?? null,
              }).catch((e) => console.warn("[memory] keeping what was quoted failed:", e));
            }
          }
        }

        // The same figures on the page's copy and the root's: a page that
        // folds this reply in later shows Tokens, Sources and Model alike.
        const tokenFigures = tokenUsage
          ? {
              prompt_tokens: tokenUsage.prompt_tokens,
              completion_tokens: tokenUsage.completion_tokens,
              total_tokens: tokenUsage.total_tokens,
              tokens_per_second: tokensPerSecond,
              prompt_per_second: tokenUsage.prompt_per_second
                ? Math.round(tokenUsage.prompt_per_second)
                : undefined,
              engine: tokenUsage.engine ?? undefined,
            }
          : undefined;
        const finished = {
          content: displayContent,
          thinking: finalThinking || undefined,
          isLoading: false,
          tokens: tokenFigures,
          sources: sources || undefined,
          library: libraryGiven.length ? libraryGiven : undefined,
          ranOut: cut || undefined,
        };
        updateTurn(assistantId, { assistant: { ...finished, statusText: undefined } });
        state.messages = state.messages.map((m) => (m.id === assistantId ? { ...m, ...finished } : m));

        // Memory: learn durable user facts from this turn. Fire this BEFORE and
        // INDEPENDENTLY of the Holochain transcript write below - memory must
        // work even when transcripts aren't recording (agent not yet
        // provisioned, conductor still warming), and starting it early maximizes
        // the chance it finishes before the user closes the app.
        //
        // Extraction ALWAYS runs on a LOCAL model. For a local chat that's the
        // chat's own model; for an ONLINE chat we fall back to whatever local
        // model is loaded (the turn already went to the cloud for the reply, so
        // local extraction adds no new exposure). Skip only if no local model
        // is available.
        // Provenance: extraction needs the user message's signed action hash to
        // link each learned fact back to its conversation. But the hash comes
        // from the Holochain write below, which runs in parallel and may be slow
        // or fail. So hand extraction a PROMISE for the hash instead of blocking
        // on it - extraction spends seconds generating before it saves, by which
        // time the write has resolved this (or settled it to null if Holochain
        // is down, degrading gracefully to an unlinked fact).
        const settleUserMsgHash = (_h: string | null) => {};

        const localCurrent = props.currentModel.value;
        // Extraction worker (see ON_DEVICE_COMPONENTS.md): the on-device utility
        // model is preferred inside extractAndStoreFacts; this is the FALLBACK
        // for when it isn't installed - a warm offline model, or the online model
        // for an online-capable AI (the turn already went online, so no new
        // exposure). Offline / offline-auto AIs never get an online fallback  - 
        // the hard privacy wall.
        const warmOffline =
          !isOnlineModel && !isExternalModel && preferredModel
            ? preferredModel
            : localCurrent &&
                !localCurrent.startsWith("online:") &&
                !localCurrent.startsWith("external:")
              ? localCurrent
              : null;
        // No model reads the message for facts about the person any more:
        // what an exchange settled is looked at in idle time, and kept as
        // an item the person can see and undo. Their name, said in plain
        // words, is still taken at once, so every AI goes on using it.
        const saidName = nameFromCue(userInput);
        if (saidName) {
          void addAuthoredFact({ predicate: "name_is", value: saidName }).catch((e) => console.warn("[Memory] the name was not saved:", e));
        }

        // Record transcript to Holochain (fire-and-forget)
        const holochainId = selectedAi.aiConfig?.agentPubKey;
        const modelName = preferredModel || currentModel || "unknown";

        // Stamp the routing receipt on the assistant message (the hover strip
        // renders it once the reply finishes).
        state.messages = state.messages.map((m) =>
          m.id === assistantId
            ? { ...m, servedBy: modelName, routingReason: routedReason, routingTask: routedTask, skills: skillsUsed, memoryLine: memoryLine(turnMemory?.counts) ?? undefined, given: givenRecord, givenLine: replyLine, givenLive: foundMemory?.givenTexts?.length ? foundMemory.givenTexts : undefined, quotesNotGiven, lookFurther }
            : m,
        );
        // The root's copy too: a page that folds this reply in later (it
        // finished while the person was elsewhere) shows its Model details.
        updateTurn(assistantId, { assistant: { servedBy: modelName, routingReason: routedReason, routingTask: routedTask, skills: skillsUsed, memoryLine: memoryLine(turnMemory?.counts) ?? undefined, given: givenRecord, givenLine: replyLine, givenLive: foundMemory?.givenTexts?.length ? foundMemory.givenTexts : undefined, quotesNotGiven } });

        if (!holochainId) {
          console.warn("[Holochain] No agent pub key, skipping transcript");
        }

        (async () => {
          if (!holochainId) {
            settleUserMsgHash(null); // no transcript → fact stays unlinked
            return;
          }
          try {
            // The user's side was written at send time - pick up its result.
            const pre = await preRecord;
            if (!pre) {
              settleUserMsgHash(null);
              return;
            }
            const { userAttachment, imageInfos, appVersion } = pre;
            // Hand the signed hash to the in-flight extraction for provenance.
            settleUserMsgHash(pre.userMsgHash);

            // Source-grounding: anchor the answer's factual claims to the attached
            // document (verbatim quote + char span) and link any attached image,
            // recorded on the ASSISTANT message's provenance - the verifiable chain
            // claim → quote+offset → doc SHA-256 → DHT. Local + best-effort.
            const grounded: GroundedSource[] = [];
            for (const img of imageInfos ?? []) {
              grounded.push({
                kind: "image",
                doc_sha256: img.sha256,
                doc_name: img.filename,
              });
            }
            if (userAttachment && displayContent.trim()) {
              const docName = fileContext?.match(/---\s*(.+?)\s*---/)?.[1];
              const autoGround =
                localStorage.getItem("groundDocumentsAuto") === "true";
              if (autoGround && warmOffline) {
                // Flag "verifying sources…" - the doc-grounding pass is a full
                // local inference and can take many seconds on modest hardware.
                state.messages = state.messages.map((m) =>
                  m.id === assistantId ? { ...m, groundingPending: true } : m,
                );
                grounded.push(
                  ...((await groundDocument({
                    documentText: fileContext!,
                    answerText: displayContent,
                    docSha256: userAttachment.sha256,
                    docName,
                    model: warmOffline,
                  })) ?? []),
                );
              } else {
                // Auto-grounding off → stash the context so the on-demand "Verify
                // sources" button can run the pass for this answer later.
                state.messages = state.messages.map((m) =>
                  m.id === assistantId
                    ? {
                        ...m,
                        groundingSource: {
                          documentText: fileContext!,
                          docSha256: userAttachment.sha256,
                          docName,
                        },
                      }
                    : m,
                );
              }
            }
            // Surface grounding on the live message (its Sources panel) and clear
            // the verifying flag.
            state.messages = state.messages.map((m) =>
              m.id === assistantId
                ? {
                    ...m,
                    ...(grounded.length > 0 ? { grounded } : {}),
                    groundingPending: false,
                  }
                : m,
            );

            // Record assistant message - with full provenance: sources, the
            // exact system prompt it ran under, mode, and the runtime/build.
            if (sources?.length) uiLog(`[web] recording the reply with ${sources.length} source(s)`);
            const replySeq = places.reply;
            const assistantMsgHash = await recordMessage(
              holochainId,
              turnConv!,
              "assistant",
              displayContent,
              replySeq,
              modelName,
              finalThinking || undefined,
              tokenUsage ? {
                prompt_tokens: tokenUsage.prompt_tokens,
                completion_tokens: tokenUsage.completion_tokens,
                total_tokens: tokenUsage.total_tokens,
                tokens_per_second: tokensPerSecond,
              } : undefined,
              {
                sources: sources || undefined,
                // Names and counts only - the passages stay out of the record.
                library: libraryGiven.length
                  ? libraryGiven.map(({ doc_id, name, passages, best, idx, asOf }) => ({ doc_id, name, passages, best, ...(idx?.length ? { idx } : {}), ...(asOf ? { asOf } : {}) }))
                  : undefined,
                system_prompt: systemPrompt,
                mode: turnMode,
                grounded: grounded.length > 0 ? grounded : undefined,
                runtime: {
                  // "online" in the receipt means the reply was generated
                  // outside this app - the proxy OR the user's own external
                  // server both qualify.
                  online: isOnlineModel || isExternalModel,
                  app_version: appVersion,
                  max_tokens: maxTokens,
                },
                routing_reason: routedReason,
                routing_task: routedTask,
                // The provider's claim about the backend that answered - the
                // online sibling of the offline model-file hash.
                provider_fingerprint: tokenUsage?.provider_fingerprint || undefined,
                // What memory gave this reply: the search's report and
                // pointers to the exchanges, with the fingerprint of the
                // turn as it was sent.
                given: givenRecord,
                ran_out: cut || undefined,
              },
            );
            // Remember the assistant entry's hash so the on-demand "Verify
            // sources" button can persist its grounding linked to this message.
            if (assistantMsgHash) {
              state.messages = state.messages.map((m) =>
                m.id === assistantId
                  ? { ...m, transcriptHash: assistantMsgHash, sequence: replySeq }
                  : m,
              );
            }
            // "Remember that", said in fixed words: now that the turn is
            // recorded, the exchange before (or this message) is kept and
            // its Kept line shown.
            if (assistantMsgHash && foundMemory?.remember) {
              const at = state.messages.findIndex((m) => m.id === userMessage.id);
              const before = at > 0 ? [...state.messages.slice(0, at)].reverse().find((m) => m.role === "assistant" && !!m.content) : undefined;
              const target = foundMemory.remember === "this" ? { messageId: userMessage.id, role: "user" as const, text: userInput, seq: undefined } : before ? { messageId: before.id, role: "assistant" as const, text: before.content, seq: before.sequence } : null;
              if (target) {
                void import("../utils/memoryKeep")
                  .then(({ keepSaid }) => keepSaid({ ...target, aiId: selectedAi.id, conversation: turnConv ?? undefined }))
                  .catch((e) => console.warn("[memory] keeping what was asked for failed:", e));
              }
            }
            // "That's done", said in fixed words: the one thing this
            // conversation left open is marked done (a rule on the device
            // reads the words; any other message changes nothing).
            if (assistantMsgHash && userInput.trim().length <= 80) {
              void import("../utils/memoryKeep")
                .then(({ doneSaid }) => doneSaid({ messageId: userMessage.id, aiId: selectedAi.id, text: userInput, conversation: turnConv ?? undefined }))
                .catch((e) => console.warn("[memory] closing what was said to be done failed:", e));
            }
            // "That's right", "forget that", "keep this conversation out
            // of memory", said in fixed words (a rule on the device reads
            // them; any other message changes nothing). What the reply
            // before was given in its note is what "that" may mean.
            if (assistantMsgHash && userInput.trim().length <= 120) {
              const at = state.messages.findIndex((m) => m.id === userMessage.id);
              const before = at > 0 ? [...state.messages.slice(0, at)].reverse().find((m) => m.role === "assistant" && !!m.content) : undefined;
              const used = ((before?.given as { note_items?: string[] } | undefined)?.note_items ?? []).filter((id) => typeof id === "string");
              void import("../utils/memoryKeep")
                .then(({ saidControl }) => saidControl({ messageId: userMessage.id, aiId: selectedAi.id, text: userInput, conversation: turnConv ?? undefined, used }))
                .catch((e) => console.warn("[memory] a control said in the chat failed:", e));
            }
            // Lines of the person's notes that answered are kept as rows
            // that point at the note (a rule on the device; no model).
            if (assistantMsgHash && libraryGiven.some((g) => g.idx?.length)) {
              void import("../utils/memoryNotes")
                .then(async ({ noteAnswered }) =>
                  noteAnswered({
                    conversation: turnConv ?? "",
                    agentKey: selectedAi.aiConfig?.agentPubKey ?? null,
                    question: userInput,
                    reply: displayContent,
                    given: libraryGiven,
                  }),
                )
                .catch((e) => console.warn("[memory] keeping the note lines that answered failed:", e));
            }
            console.log(
              `[Holochain] Assistant message recorded (${grounded.length} grounded source${grounded.length === 1 ? "" : "s"})`,
            );

          } catch (e) {
            console.warn("[Holochain] Transcript recording failed:", e);
            settleUserMsgHash(null); // write failed (e.g. mid user-message) → unlinked
          } finally {
            thread?.finish();
          }
        })();
      } catch (err) {
        if (err instanceof Error && err.name === "AbortError") {
          // Stopped by the user: keep what was said (marked stopped) and
          // record it as far as it got, so the record matches what you saw.
          // Stopped before the first word = nothing to keep.
          const partialMsg = state.messages.find((m) => m.id === assistantId);
          const { thinking: partialThinking, contentWithoutThinking: partialText } =
            extractThinkingFromContent(partialMsg?.content ?? "");
          if (partialText.trim() && !partialMsg?.error) {
            turnOutcome = "stopped";
            updateTurn(assistantId, { assistant: { content: partialText, thinking: partialThinking || undefined, isLoading: false, statusText: undefined, stopped: true } });
            state.messages = state.messages.map((m) =>
              m.id === assistantId
                ? {
                    ...m,
                    content: partialText,
                    thinking: partialThinking || m.thinking,
                    isLoading: false,
                    statusText: undefined,
                    stopped: true,
                  }
                : m,
            );
            const stoppedPre = preRecord;
            void (async () => {
              const pre = stoppedPre ? await stoppedPre : null;
              if (!pre || !recordCtx.holochainId || !turnConv) { thread?.finish(); return; }
              try {
                await recordMessage(
                  recordCtx.holochainId,
                  turnConv,
                  "assistant",
                  partialText,
                  places.reply,
                  recordCtx.modelName,
                  partialThinking || undefined,
                  undefined,
                  {
                    mode: recordCtx.turnMode,
                    stopped: true,
                    runtime: {
                      online:
                        recordCtx.modelName.startsWith("online:") ||
                        recordCtx.modelName.startsWith("external:"),
                      app_version: pre.appVersion,
                    },
                  },
                );
                console.log("[Holochain] Stopped reply recorded as far as it got");
              } catch (e) {
                console.warn("[Holochain] Stopped reply not recorded:", e);
              } finally {
                thread?.finish();
              }
            })();
          } else {
            state.messages = state.messages.filter((m) => m.id !== assistantId);
            thread?.finish();
          }
        } else if (fallbackTo && err instanceof Error && err.message === DEVICE_DID_NOT_KNOW) {
          // Not a failure: the reply gives way to the online one (below).
          thread?.finish();
          turnOutcome = "error";
        } else {
          thread?.finish();
          const errorMsg =
            err instanceof Error ? err.message : "Failed to get response";
          console.error("[useChat] Error:", errorMsg);

          // The server counted the turn exactly and it did not fit: grow to
          // that count and resend once (the chat route resends on
          // context_grown), or explain in plain words.
          const ctxHit = errorMsg.includes("exceed_context_size_error")
            ? errorMsg.match(/"n_prompt_tokens":\s*(\d+)/)
            : null;
          if (ctxHit) {
            const need = Number(ctxHit[1]);
            const have = Number(errorMsg.match(/"n_ctx":\s*(\d+)/)?.[1] ?? 0);
            const outcome = await growContextFor(need);
            if (outcome === "grew") {
              state.pendingTurn = {
                userInput,
                chatAction,
                images: images ?? [],
                fileContext,
                visionModel: "",
              };
              // The user turn is already in the records from this attempt.
              state.skipNextUserRecord = true;
              abortWith(JSON.stringify({ code: "context_grown", need }));
            } else if (outcome === "ok") {
              abortWith(JSON.stringify({
                code: "context_exceeded",
                need,
                have,
                model: recordCtx.modelName,
                aiId: selectedAi.id,
                aiLabel: selectedAi.label,
                aiModel: selectedAi.aiConfig?.model ?? null,
                hasAttachment: images.length > 0 || !!fileContext,
                medical: await turnIsMedical(),
              }));
              state.pendingTurn = {
                userInput,
                chatAction,
                images: images ?? [],
                fileContext,
                visionModel: "",
              };
            }
            return;
          }

          const isNoModelError =
            errorMsg.includes("Model file not found") ||
            errorMsg.includes("No model loaded");

          const isModelLoadError =
            // The core's own load for this reply failed (llamaServerApi.ts).
            errorMsg.startsWith("MODEL_") ||
            errorMsg.includes("Model loading") ||
            errorMsg.includes("Model is taking too long") ||
            errorMsg.includes("Server not ready") ||
            errorMsg.includes("Failed to load model") ||
            errorMsg.includes("failed to load model");

          if (isNoModelError) {
            state.error = "NO_MODELS_AVAILABLE";
            state.messages = state.messages.filter(
              (m) => m.id !== assistantId
            );
          } else if (isModelLoadError) {
            // The header must not keep a green chip over a dead server -
            // same red state as the too-large branch.
            props.currentModel.value = preferredModel;
            props.modelTooBig.value = true;
            props.modelIssue.value = "not loaded";
            // As in the too-large branch: a fine-tune override can be the
            // cause when the model carries one, and so can the model.
            let tunedHere = false;
            try {
              const t = await invoke<{ context?: number; moe_cpu_layers?: number }>("tuning_get", { model: preferredModel || "" });
              tunedHere = !!(t && (t.context != null || t.moe_cpu_layers != null));
            } catch { /* no tuning store */ }
            state.error = tunedHere
              ? `This model couldn't be loaded. It has Performance settings of its own: if it loaded before they were set, open Performance on it on the Offline Models page, set the rows back to Auto and try again. If it did not load on Auto either, the diagnostic report in Settings › Help & diagnostics says why.`
              : `This model couldn't be loaded. Pick it again from the model menu to retry; if it fails again, the diagnostic report in Settings › Help & diagnostics says why.`;
            state.messages = state.messages.filter(
              (m) => m.id !== assistantId
            );
          } else if (
            errorMsg.includes("Failed to reach the online-model service") ||
            errorMsg.includes("error sending request")
          ) {
            // Online-model proxy unreachable → a friendly, actionable banner
            // (chat route) instead of the raw reqwest/URL error. For an offline
            // online-only AI it offers a one-tap switch to auto online/offline.
            // Stash the turn so the banner can re-send it (no retyping).
            const offline =
              typeof navigator !== "undefined" && navigator.onLine === false;
            const isOnlineOnly = !!preferredModel?.startsWith("online:");
            state.messages = state.messages.filter((m) => m.id !== assistantId);
            state.pendingTurn = {
              userInput,
              chatAction,
              images: images ?? [],
              fileContext,
              visionModel: "",
            };
            state.error = JSON.stringify({
              code: "online_unreachable",
              offline,
              canSwitchAuto: offline && isOnlineOnly,
              aiId: selectedAi.id,
              aiLabel: selectedAi.label,
            });
          } else if (extractOnlineError(errorMsg)) {
            // Billing/auth from the online proxy ({"code":"allowance_exceeded"}
            // and friends) → the standard action cards, never raw JSON in the
            // bubble.
            state.messages = state.messages.filter((m) => m.id !== assistantId);
            state.error = JSON.stringify(extractOnlineError(errorMsg));
          } else {
            // The online model failed before its first word on an AI that
            // routes automatically: another provider's model of the same kind
            // takes the question, once (never a fallback of a fallback, never
            // a pinned model - that one gets the error and its Retry).
            const code = providerErrorCode(errorMsg);
            const replied = state.messages.find((m) => m.id === assistantId);
            if (
              code &&
              FALLBACK_CODES.has(code) &&
              isAutoMode &&
              !options?.fallback &&
              preferredModel?.startsWith("online:") &&
              !replied?.content?.trim() &&
              !replied?.thinking?.trim()
            ) {
              const fb = await invoke<{ model: string; name: string; failed_name: string; reason: string } | null>("online_fallback", {
                failed: preferredModel,
                code,
                task: routedTask,
                needTokens: await turnTokensFor(state.messages, userInput, fileContext, images.length),
                vision: images.length > 0,
              }).catch(() => null);
              if (fb) {
                uiLog(`[online] ${fb.failed_name} failed (${code}) before its first word - asking ${fb.name}`);
                fallbackTo = { model: fb.model, reason: fb.reason, task: routedTask };
              } else {
                uiLog(`[online] ${preferredModel} failed (${code}); no stand-in fits`);
              }
            }
            // Pinned to that model: never switched, but the error line offers
            // another provider's model one tap away.
            let altModel: { model: string; name: string } | undefined;
            if (
              !fallbackTo &&
              code &&
              FALLBACK_CODES.has(code) &&
              !isAutoMode &&
              !modelOverride &&
              preferredModel?.startsWith("online:") &&
              !replied?.content?.trim()
            ) {
              const fb = await invoke<{ model: string; name: string } | null>("online_fallback", {
                failed: preferredModel,
                code,
                task: routedTask,
                needTokens: await turnTokensFor(state.messages, userInput, fileContext, images.length),
                vision: images.length > 0,
                offerOnly: true,
              }).catch(() => null);
              if (fb) altModel = { model: fb.model, name: fb.name };
            }
            if (fallbackTo) {
              turnOutcome = "error";
            } else {
              // A coded provider failure reads as one plain sentence (the error
              // line keeps its Retry button), never as raw JSON.
              const shown = providerErrorText(errorMsg) ?? errorMsg;
              state.messages = state.messages.map((m) =>
                m.id === assistantId
                  ? {
                      ...m,
                      content: `Error: ${shown}`,
                      error: shown,
                      isLoading: false,
                      altModel,
                    }
                  : m
              );
              turnOutcome = "error";
              updateTurn(assistantId, { assistant: { content: `Error: ${shown}`, error: shown, isLoading: false, altModel } });
            }
          }
        }
      } finally {
        endTurn(assistantId, controller.signal.aborted && turnOutcome === "done" ? "stopped" : turnOutcome);
        // Only when this turn is still the current one: a turn sent right
        // after a stop has its own controller, and this older turn's
        // cleanup must not switch its loading state off.
        if (!abortControllerRef.value || abortControllerRef.value === controller) {
          state.stopAtBoundary = null;
          state.isLoading = false;
          props.isModelLoading.value = false;
          abortControllerRef.value = null;
        }
      }
      // The online model failed before its first word: the failed bubble and
      // its question leave (sending adds the question back), and the task
      // below asks the stand-in once this turn has ended.
      if (fallbackTo) {
        const at = state.messages.findIndex((m) => m.id === assistantId);
        dropTurn(assistantId);
        if (at > 0) state.messages = state.messages.slice(0, at - 1);
        state.fallbackPending = {
          userInput,
          chatAction,
          fileContext,
          images,
          model: fallbackTo.model,
          reason: fallbackTo.reason,
          task: fallbackTo.task,
          status: fallbackTo.status,
          webOnce: options?.webOnce,
          consentGranted,
        };
      }
    }
  );

  // The stand-in for an online model that failed before its first word
  // (fallbackPending, set above): asked once, as soon as the failed turn has
  // ended. The question is already in the records from the failed attempt.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const p = track(() => state.fallbackPending);
    const busy = track(() => state.isLoading);
    if (!p || busy) return;
    state.fallbackPending = null;
    state.skipNextUserRecord = true;
    void sendMessage(p.userInput, p.chatAction, p.fileContext, p.images, p.model, p.consentGranted, {
      webOnce: p.webOnce,
      fallback: { reason: p.reason, task: p.task, status: p.status },
    });
  });

  /** The person has something to say NOW: let the streaming reply finish its
   *  sentence, then stop it. Before the first visible word there is nothing
   *  to finish, so that stops at once. A second call (or Stop) is immediate. */
  const stopAtBoundary = $(() => {
    if (!state.isLoading || !abortControllerRef.value) {
      // Not this page's turn (the page came back to a reply still running):
      // the interjection goes to the turn at the root.
      const live = liveTurnFor(state.conversationHash);
      if (live) requestBoundary(live.id);
      return;
    }
    const streaming = state.messages.find((m) => m.isLoading && m.role === "assistant");
    const visible = streaming?.content ?? "";
    if (!visible.trim() || state.stopAtBoundary !== null) {
      abortControllerRef.value.abort();
      return;
    }
    state.stopAtBoundary = visible.length;
  });

  const stopGeneration = $(async () => {
    // The abort stops this turn's own request by id (llamaServerApi), so a
    // reply sent right after a stop can never be caught by it.
    if (abortControllerRef.value) {
      abortControllerRef.value.abort();
      return;
    }
    // A reply this page attached to (it was started before the page came back).
    const live = liveTurnFor(state.conversationHash);
    if (live && abortTurn(live.id)) return;
    // No turn of ours is known: stop whatever is streaming.
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("cancel_chat_completion", { requestId: null });
    } catch (e) {
      console.error("[useChat] Failed to cancel Rust stream:", e);
    }
  });

  const resetChat = $(() => {
    uiLog(`[turns] New: leaving ${state.conversationHash?.slice(0, 12) ?? "no conversation"}, ${state.messages.length} message(s), loading ${state.isLoading}`);
    // A reply in flight stays at the app root (utils/turns.ts): the page
    // lets go of it - it finishes and records on its own, Stop reaches it
    // from the tray or when its conversation is opened again.
    abortControllerRef.value = null;
    state.messages = [];
    state.error = null;
    state.isLoading = false;
    state.conversationHash = null;
    state.cacheKey = newCacheKey();
    state.messageSequence = 0;
  });

  const retry = $(async (messageId: string, target?: "online" | "device" | "live" | "alt") => {
    const messageIndex = state.messages.findIndex((m) => m.id === messageId);
    if (messageIndex === -1 || messageIndex === 0) return;

    const userMessage = state.messages[messageIndex - 1];
    if (userMessage.role !== "user") return;

    // "Try online" / "Redo on device": resolve the destination through the
    // router so the user's per-slot online picks and offline lean apply, then
    // resend with the concrete model. Falls back to a plain retry if routing
    // can't deliver the asked-for side. "Look it up online" (live) takes the
    // router's own pick for a question about now: the live-web slot.
    let override: string | undefined;
    if (target === "alt") {
      // "Ask <model> instead" on a pinned model's error: that model, this once.
      override = state.messages[messageIndex]?.altModel?.model;
      if (!override) return;
    } else if (target === "live") {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        const r = await invoke<{ model: string; reason: string }>("route_model", {
          mode: "online-offline",
          query: userMessage.content,
          task: state.messages[messageIndex]?.routingTask || "general",
          difficulty: "easy",
          onlineShare: "frontier",
          lean: localStorage.getItem("routingOfflineLean") || "balanced",
          onlineFresh: localStorage.getItem("routingOnlineFresh") || undefined,
          onlineEveryday: localStorage.getItem("routingOnlineEveryday") || undefined,
        });
        if (r.model.startsWith("online:")) override = r.model;
      } catch (e) {
        console.warn("[Router] look-it-up-online resolve failed:", e);
      }
      if (!override) return;
    } else if (target) {
      const task = state.messages[messageIndex]?.routingTask || "general";
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        const r = await invoke<{ model: string; reason: string }>("route_model", {
          mode: target === "online" ? "online-offline" : "offline",
          query: userMessage.content,
          task,
          // "hard" routes straight to the Hard slot (a genuinely fresh
          // question may still take the live-web slot - also online, also
          // what was asked for).
          difficulty: target === "online" ? "hard" : "easy",
          onlineShare: target === "online" ? "frontier" : "local",
          lean: localStorage.getItem("routingOfflineLean") || "balanced",
          onlineFresh: localStorage.getItem("routingOnlineFresh") || undefined,
          onlineEveryday: localStorage.getItem("routingOnlineEveryday") || undefined,
          onlineHard: localStorage.getItem("routingOnlineHard") || undefined,
          onlineHardCode: localStorage.getItem("routingOnlineHardCode") || undefined,
          onlineHardGeneral: localStorage.getItem("routingOnlineHardGeneral") || undefined,
          turnTokens: Math.ceil(
            (state.messages.slice(0, messageIndex).reduce((n, m) => n + (m.content?.length ?? 0), 0) +
              userMessage.content.length +
              4000) / 4,
          ) + (userMessage.images?.length ?? 0) * 1000,
        });
        const wentOnline = r.model.startsWith("online:");
        if (target === "online" ? wentOnline : !wentOnline) override = r.model;
      } catch (e) {
        console.warn("[Router] retry-with-target resolve failed:", e);
      }
    }

    // Evidence for the router: what the user did with the answer that was
    // served (captured before the slice discards it). Redo on device, Try
    // online, or a plain regenerate.
    {
      const answered = state.messages[messageIndex];
      // A live lookup says nothing about the device answer's quality.
      if (answered?.servedBy && !answered.agentTurn && target !== "live" && target !== "alt") {
        const verdict = target === "device" ? "redo_device" : target === "online" ? "try_online" : "regenerate";
        import("@tauri-apps/api/core")
          .then(({ invoke }) =>
            invoke("routing_feedback", {
              verdict,
              task: answered.routingTask || "general",
              side: answered.servedBy!.startsWith("online:") ? "online" : "device",
              model: answered.servedBy,
            }),
          )
          .catch(() => {});
      }
    }
    // The replies being redone leave the turn record too: left there, the
    // page adopted them back, and a retried error stayed on screen under the
    // new answer.
    for (const m of state.messages.slice(messageIndex)) {
      if (m.role === "assistant" && m.id) dropTurn(m.id);
    }
    // The question goes too: sending it adds it back, and kept here it
    // showed twice and reached the model twice in a row.
    state.messages = state.messages.slice(0, messageIndex - 1);
    await sendMessage(userMessage.content, null, undefined, userMessage.images || [], override);
  });

  // On-demand source-grounding for a past document answer (the "Verify sources"
  // button shown when auto-grounding is off). Uses the currently-loaded local
  // model; display-only (the append-only transcript entry already exists).
  const groundMessage$ = $(async (messageId: string) => {
    const msg = state.messages.find((m) => m.id === messageId);
    if (!msg?.groundingSource || msg.groundingPending) return;
    const note = (text: string | undefined) => {
      state.messages = state.messages.map((m) =>
        m.id === messageId ? { ...m, groundingNote: text, groundingPending: false } : m,
      );
      updateTurn(messageId, { assistant: { groundingNote: text, groundingPending: false } });
    };
    const current = props.currentModel.value;
    const model =
      current && !current.startsWith("online:") && !current.startsWith("external:")
        ? current
        : null;
    if (!model) {
      note("Verifying runs on your device - load an offline model first.");
      return;
    }
    // Verification sends the WHOLE document to the local model: make sure
    // it has the reading room (grow if the machine affords it), and say so
    // plainly when it does not - a silent empty result read as a dead button.
    const estTokens = await turnTokensFor([], msg.groundingSource.documentText, msg.content, 0);
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("ensure_context", { minTokens: estTokens, model: null });
    } catch (e) {
      const raw = e instanceof Error ? e.message : String(e);
      let code = "";
      try {
        code = JSON.parse(raw)?.code ?? "";
      } catch {
        /* not structured */
      }
      if (code === "context_exceeded") {
        const label = model.replace(/\.gguf$/i, "");
        note(
          `This document is too long for ${label} to check on this device (about ${estTokens.toLocaleString()} tokens). A shorter document, or a model with more room, can be verified.`,
        );
        return;
      }
    }
    state.messages = state.messages.map((m) =>
      m.id === messageId ? { ...m, groundingPending: true, groundingNote: undefined } : m,
    );
    const grounded = await groundDocument({
      documentText: msg.groundingSource.documentText,
      answerText: msg.content,
      docSha256: msg.groundingSource.docSha256,
      docName: msg.groundingSource.docName,
      model,
    });
    if (grounded === null) {
      note("Couldn't verify on this device - the model did not answer the check. See the log for details.");
      return;
    }
    state.messages = state.messages.map((m) =>
      m.id === messageId
        ? {
            ...m,
            ...(grounded.length > 0 ? { grounded } : {}),
            groundingPending: false,
            groundingNote:
              grounded.length > 0 ? undefined : "No claim in this answer could be matched to a passage in the document.",
          }
        : m,
    );
    // Persist it as an annotation linked to this message, so it survives a
    // reload (auto-grounding rides with the message; on-demand needs this).
    const holochainId = props.selectedAi.value.aiConfig?.agentPubKey;
    if (grounded.length > 0 && holochainId && state.conversationHash && msg.transcriptHash) {
      await recordGroundingAnnotation(
        holochainId,
        state.conversationHash,
        msg.transcriptHash,
        grounded,
      );
    }
  });

  return {
    state,
    sendMessage,
    stopGeneration,
    stopAtBoundary,
    resetChat,
    retry,
    groundMessage$,
  };
}
