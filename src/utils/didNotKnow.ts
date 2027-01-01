/**
 * Did the reply say that the AI does not know the thing, or that it
 * cannot look it up? Fixed words, no model, no model names. In Online and
 * Offline with a plan such a reply from the person's own hardware is not
 * the last word: the question is asked online once (a report, 2026-12-29:
 * the device had never heard of two software libraries, said so, and
 * nothing more happened). A miss costs nothing but the old behavior.
 *
 * Families of wording, not whole sentences: models say this in many ways
 * ("I don't have any information connecting them", "it doesn't appear in
 * any recognized registry", "I can't provide technical details on it").
 * A refusal is not one: "I can't provide medical advice" names no
 * information it lacks, and must never send a question online.
 * Words only: no imports, so it can be tested by itself.
 */

const I_CANNOT = "\\bi(?: (?:do not|don't|cannot|can't|could not|couldn't|am not able to|am unable to|was not able to|wasn't able to|was unable to)|'m not able to|'m unable to)";
const WHAT = "(?:any |much |more |enough |specific |technical |reliable |further |current |verified |up-to-date |real-time |direct )*(?:information|info|details|detail|knowledge|data|records?|results|anything|access to (?:the )?(?:internet|web|real-time|live|current))";
const FAMILIES: RegExp[] = [
  // "I don't have any information", "I couldn't find details", "I can't provide technical details"
  new RegExp(`${I_CANNOT} (?:have|find|locate|provide|give|offer|share|confirm|verify|see|access|retrieve) ${WHAT}\\b`),
  // "I have no information", "there is no record of", "without more information about"
  new RegExp(`\\b(?:i have|there is|there's|i found|i can find|i could find) no ${WHAT}\\b`),
  // "I'm not familiar with", "I am not aware of", "I don't recognize", "I don't know of / what / about"
  /\bi(?:'m| am) not (?:familiar with|aware of|sure what|certain what)\b/,
  /\bi (?:do not|don't) (?:recognize|recognise|know of|know about|know what|know which|know who|know anything)\b/,
  // "doesn't appear in any recognized ...", "does not seem to exist", "isn't a known library"
  /\b(?:does not|doesn't|do not|don't|did not|didn't) (?:appear|seem to exist|exist|show up|ring a bell)\b/,
  /\b(?:is not|isn't|are not|aren't) (?:a |an )?(?:known|recognized|recognised|widely known|well-known|documented|something i (?:know|recognize|recognise))\b/,
  // It cannot look anything up.
  new RegExp(`${I_CANNOT} (?:actively )?(?:browse|search|access|look up|look anything up|check) (?:the |on the )?(?:[a-z-]+,? ){0,3}(?:web|internet|online|real-time)`),
  /\b(?:beyond|after|past|outside) my (?:knowledge|training)(?: cutoff| data)?\b/,
  /\bmy knowledge cutoff\b/,
  // It cannot see the present: "I don't have real-time tracking", "I don't track live trains"
  new RegExp(`${I_CANNOT} (?:have|track|follow|monitor|see|check|offer|provide) (?:any |direct |access to )*(?:real-time|real time|live|up-to-the-minute)\\b`),
  /\b(?:i have|there is|there's|with) no (?:access to )?(?:real-time|real time|live)\b/,
  /\bmy (?:knowledge|training|training data|information) (?:is cut off|was cut off|cuts off|ends|ended|stops|stopped|only goes)\b/,
  /\b(?:as of|since|at the time of) my (?:last|latest|most recent) (?:update|training|knowledge)\b/,
];

/** A reply that admits not knowing is short; a long one that happens to
 *  hold one of the phrases has answered. */
export const DID_NOT_KNOW_AT_MOST = 700;

export function saysItDoesNotKnow(reply: string): boolean {
  const text = reply.replace(/[\u2018\u2019]/g, "'").replace(/\s+/g, " ").trim().toLowerCase();
  if (!text || text.length > DID_NOT_KNOW_AT_MOST) return false;
  return FAMILIES.some((f) => f.test(text));
}
