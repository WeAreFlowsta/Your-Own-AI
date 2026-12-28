/**
 * Length dispositions
 *
 * The AI's resting *length lean* — a soft default, not a hard cap. The model
 * calibrates around it per question (and honors explicit asks in the message);
 * the token budget is generous for all so nothing truncates. The actual length
 * is shaped by the prompt lean, not by maxTokens.
 */

import type { ResponseLengthOption, LengthDisposition } from '../types';

// Generous ceiling for every disposition — the prompt does the shaping, this just
// prevents truncation (incl. long code / thorough answers).
const GENEROUS_MAX_TOKENS = 8192;

export const responseLengthOptions: ResponseLengthOption[] = [
  {
    id: 'balanced',
    name: 'Auto',
    description: 'The right length for each question',
    maxTokens: GENEROUS_MAX_TOKENS,
  },
  {
    id: 'short',
    name: 'Short',
    description: 'Brief replies, unless you ask for more',
    maxTokens: GENEROUS_MAX_TOKENS,
  },
  {
    id: 'thorough',
    name: 'Detailed',
    description: 'Full, in-depth answers with structure',
    maxTokens: GENEROUS_MAX_TOKENS,
  },
];

/** The setting a stored value stands for: Auto ('balanced'), 'short' or
 *  'thorough'. Anything else, the old default 'conversational' included,
 *  is Auto. */
export function lengthSetting(stored: string | undefined | null): 'balanced' | 'short' | 'thorough' {
  return stored === 'short' || stored === 'thorough' ? stored : 'balanced';
}

export function getResponseLengthById(id: string): ResponseLengthOption | undefined {
  return responseLengthOptions.find(opt => opt.id === lengthSetting(id));
}

/** The default: Auto. */
export function getDefaultResponseLength(): ResponseLengthOption {
  return responseLengthOptions[0];
}

export function getResponseLengthName(id: string): string {
  const option = getResponseLengthById(id);
  return option?.name || 'Auto';
}

/** Default for new/seeded AIs. */
export const DEFAULT_DISPOSITION: LengthDisposition = 'balanced';
