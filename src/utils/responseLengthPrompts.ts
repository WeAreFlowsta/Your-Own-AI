/**
 * Disposition + turn-mode prompt utilities.
 *
 * Two axes:
 *  - Disposition (per-AI): a soft *length lean* injected at {{aiResponseLength}}.
 *    NOT a hard cap — the model flexes per question and honors explicit asks.
 *  - Turn mode (per-turn): chat | report | code. Appends the report ceremony /
 *    code-mode block. Set by the sparkle action (explicit) → classifier → chat.
 */

import type { TurnMode } from '../types';

/** The one-turn length a press of "More detail" asks for. Never stored on an AI. */
export const MORE_DETAIL = 'more-detail';
/** What goes with the question itself on that turn (never shown or
 *  recorded): a small local model follows a line beside the question far
 *  better than one inside its instructions (a 2B model wrote 134 words,
 *  then 128, with the instructions alone). */
export const MORE_DETAIL_ASK = "\n\n(They pressed \"More detail\": answer this in full, with the background behind it and an example where one helps.)";

/** Small models read "conversational" as "keep the chat going" and close
 *  on a question of their own; said plainly on Auto and Short. */
const NO_CLOSING_QUESTION =
  " Do not end a reply with a question of your own unless you need the answer to help.";

const HONOR_EXPLICIT =
  " Match your length to what's actually being asked, and honor any explicit length or format the user requests in their message.";

/**
 * The resting length lean injected into the system prompt ({{aiResponseLength}}).
 */
export function getDispositionPrompt(disposition: string): string {
  switch (disposition) {
    case 'thorough':
      return "Response Length: This is a depth-first AI — give thorough, genuinely complete answers. Don't just answer the surface question: develop it fully — the background and context, every relevant angle, the reasoning and evidence behind each point, concrete examples, the trade-offs, the implications, and the caveats. Organize a longer answer into clear sections so it stays readable. Always prefer developing a point to summarizing it, and don't stop short — finish so the reader is left with nothing important missing. This depth applies to any kind of answer, code and explanations included. (Depth and completeness, never filler, padding, or repetition.) Small talk and a quick fact do not need the full treatment: give the answer and a short paragraph of useful context." + HONOR_EXPLICIT;

    // "More detail" under a reply: the same question again, in full, for
    // this one turn (the AI's own length is not changed). Measured: a
    // name-that-thing question gets one line on every length, so the
    // setting alone never gave a person more on a turn like that.
    case MORE_DETAIL:
      return "Response Length: They pressed \"More detail\" on your answer to this question: it was shorter than they wanted. Answer it again in full. Give the direct answer first, then what lies behind it: how it works, where it comes from, who is involved, what it means in practice, and an example where one helps. Let the question set the size: a simple fact needs two or three paragraphs, a how or why question several well-developed ones; headings only if the answer is long enough to need them. Do not mention the earlier answer or the button.";

    // Short, chosen by the person: brief whatever the question, unless the
    // message itself asks for more.
    case 'short':
      return "Response Length: Keep replies brief. Small talk gets a line or two; a quick fact gets the answer first, then a sentence or two of useful context; anything larger gets the essentials in a short paragraph or two." + NO_CLOSING_QUESTION + HONOR_EXPLICIT;

    // Auto ('balanced', and the old default 'conversational'): this line is
    // the same on every turn, so the instructions a local model has warmed
    // stay good; the size for the question in hand goes beside the question
    // (`autoSizeAsk`).
    case 'balanced':
    case 'conversational':
    default:
      return "Response Length: Answer at a natural length for the question — neither clipped nor padded." + NO_CLOSING_QUESTION + HONOR_EXPLICIT;
  }
}

/** Auto's sizes. */
export type AutoSize = 'brief' | 'medium' | 'full';

const ASKS_A_LENGTH = /\b(brief(ly)?|short(er|ly)?|quick(ly)?|concise(ly)?|tl;?dr|in (a|one|two|three|a few) (word|sentence|line|paragraph)s?|one[- ]liner|in detail|detailed|in depth|at length|thorough(ly)?|comprehensive|long(er)?|\d+ (words?|sentences?|paragraphs?|lines?|bullet points?|bullets))\b/i;
const FULL = /\b(explain|compare|comparison|contrast|differences? between|pros and cons|trade-?offs?|advi[cs]e|teach me|walk me through|help me (understand|decide|choose|plan)|what are the (options|ways|steps)|versus|vs\.?|tell me about|history of|overview of|how do(es)? .{1,60} work|how can i get better|how do i get better|how do i (learn|improve|become))\b/i;
const MEDIUM = /\b(how|why|what causes|what happens|what does .{1,40} mean|should (i|we)|what should (i|we))\b/i;
const BRIEF_START = /^(who|whom|whose|when|where|which|what(?:'s| is| was| are| were)?|is|are|was|were|do|does|did|can|could|will|would|has|have|how (many|much|old|long|far|tall|big|often))\b/i;
const SMALL_TALK = /^(hi|hey|hello|yo|hiya|howdy|good (morning|afternoon|evening|night)|thanks?( you)?|thank you|cheers|ok(ay)?|cool|nice|great|bye|goodbye|see you|how are you|how's it going|what's up|sup)\b/i;

/** The size Auto gives a question, from the question's own words: no model
 *  is asked. `null` when the message sets its own length or format, is long
 *  (pasted text, a brief of its own), or is nothing these rules know (any
 *  language but English among them): the instructions' natural-length line
 *  then stands alone. */
export function autoSize(question: string): AutoSize | null {
  const q = question.trim().replace(/\s+/g, ' ');
  if (!q) return null;
  const words = q.split(' ').length;
  if (words > 60 || ASKS_A_LENGTH.test(q)) return null;
  if (SMALL_TALK.test(q) && words <= 8) return 'brief';
  if (FULL.test(q)) return 'full';
  if (MEDIUM.test(q) && !/^how (many|much|old|long|far|tall|big|often)\b/i.test(q)) return 'medium';
  if (BRIEF_START.test(q) && words <= 18) return 'brief';
  return null;
}

const AUTO_ASK: Record<AutoSize, string> = {
  brief: "\n\n(Length for this one: short. The answer first, then at most a sentence or two of useful context.)",
  medium: "\n\n(Length for this one: a few short paragraphs. The answer first, then how or why it is so.)",
  full: "\n\n(Length for this one: a fuller answer, about four to six paragraphs. Cover what matters, with an example where one helps, and stop there.)",
};

/** Detailed, on a quick fact or small talk: the instructions already say
 *  such a question gets the answer and a short paragraph, and a small local
 *  model wrote 590 to 2,500 words all the same (Ministral 3 3B, 2026-12-29).
 *  Said beside the question, it is followed. "" for any other question. */
export function detailedQuickAsk(question: string): string {
  return autoSize(question) === 'brief'
    ? "\n\n(Length for this one: it is a quick question. Give the answer, then at most one short paragraph of context.)"
    : "";
}

/** What rides with the question as it is sent on a chat turn, for an AI's
 *  length setting (`lengthSetting`): Auto's size, Detailed's line for a
 *  quick question, nothing on Short. */
export function lengthAsk(setting: string, question: string): string {
  return setting === 'balanced' ? autoSizeAsk(question) : setting === 'thorough' ? detailedQuickAsk(question) : "";
}

/** What goes with the question as it is sent on an Auto turn (never shown
 *  or recorded), or "" when the rules give no size. Beside the question
 *  for the reason `MORE_DETAIL_ASK` is: a small local model follows it
 *  there. */
export function autoSizeAsk(question: string): string {
  const size = autoSize(question);
  return size ? AUTO_ASK[size] : "";
}

/**
 * The per-turn mode's extra system-prompt block. Appended after the base prompt.
 * Report mode owns the <think> ceremony + structure; code mode the code-first block.
 */
export function getModePrompt(mode: TurnMode | null | undefined, nativeThinking = false): string {
  switch (mode) {
    case 'report':
      // A model that thinks natively (its template declares a thinking switch;
      // report mode turns it on per request) must not ALSO be asked for <think>
      // tags in the answer: the server already files its thinking under
      // reasoning_content, and the instruction's literal tags got echoed into
      // the report (2026-10-12, Qwen3.5-4B-Opus-Distilled). The ceremony stays
      // for models with no native thinking - it is how their thoughts surface.
      // The native text names no thinking tag at all: a model that read
      // "do not write <think> tags" or "close the </think> tag" weighed those
      // words in its thinking and wrote the closing tag out, and the engine
      // ended the thinking there - the rest of the thought showed as the
      // reply (1 report in 5 with the ceremony, 3 in 5 with the tags only
      // named, 0 in 8 with none named; the same model, 2026-12-09).
      return nativeThinking
        ? "\n\nReport Mode: Produce a long-form, in-depth report — comprehensive and genuinely substantial, the kind that runs several full sections and saves the reader hours. This overrides any brevity lean: go wide and deep. Be honest about uncertainty and assumptions, and never invent facts, figures, or sources to sound authoritative.\n\nThink it through first - the angles, the trade-offs, the structure you'll use. Your thinking is shown to the reader separately, so the report itself opens straight on the bottom line; do not describe your plan inside the report.\n\nIn the report:\n- Open with a one- or two-sentence bottom line.\n- Then develop the topic across several substantial sections with ## headings. Make each section genuinely developed — multiple full paragraphs that explain the how and the why, with concrete detail, examples, evidence, and trade-offs; use bullet points, bold for key terms, and tables where they help. Never write one-line or single-sentence sections.\n- Cover every important angle thoroughly, and surface caveats and nuances honestly.\n- Close with a short, actionable takeaway.\n- Keep a light touch of your own voice — it's a report, not a different personality.\n\nKeep developing the report in full depth until the topic is genuinely and completely covered — this is a detailed long-form report, not a summary."
        : "\n\nReport Mode: Produce a long-form, in-depth report — comprehensive and genuinely substantial, the kind that runs several full sections and saves the reader hours. This overrides any brevity lean: go wide and deep. Be honest about uncertainty and assumptions, and never invent facts, figures, or sources to sound authoritative.\n\nFirst think it through inside <think></think> tags — the angles, the trade-offs, the structure you'll use — then write the report. The thinking is shown to the reader separately.\n\nFormat:\n<think>\n[Your reasoning: key angles, trade-offs, structure plan]\n</think>\n\n[Your report]\n\nIn the report:\n- Open with a one- or two-sentence bottom line.\n- Then develop the topic across several substantial sections with ## headings. Make each section genuinely developed — multiple full paragraphs that explain the how and the why, with concrete detail, examples, evidence, and trade-offs; use bullet points, bold for key terms, and tables where they help. Never write one-line or single-sentence sections.\n- Cover every important angle thoroughly, and surface caveats and nuances honestly.\n- Close with a short, actionable takeaway.\n- Keep a light touch of your own voice — it's a report, not a different personality.\n\nKeep developing the report in full depth until the topic is genuinely and completely covered — this is a detailed long-form report, not a summary. You MUST close the </think> tag before the report.";

    case 'code':
      return "\n\nCode Mode: The user has requested code. Prioritise providing complete, working code over explanation. Include helpful comments within the code. After the code, briefly explain key decisions or usage if needed. If the request involves multiple files or steps, present them in logical order.";

    case 'chat':
    default:
      return "";
  }
}

/**
 * Map a sparkle action to the turn mode it invokes. null → no explicit mode (chat).
 */
export function getTurnModeFromAction(action: string | null): TurnMode | null {
  if (action === 'Write a report...') return 'report';
  if (action === 'Write code...') return 'code';
  return null;
}
