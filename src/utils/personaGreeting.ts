/**
 * A personality says how it answers a greeting ("To "how are you" answer
 * warmly ..."). Sent with every turn, that line reads to a small model as
 * something to do now: it answered a greeting nobody gave, in front of the
 * reply to a question about something else. So the line is given only when
 * the person's message is a greeting, decided here and not by a model.
 *
 * Mirrored in `src-tauri/src/persona_greeting.rs` for the turns the local
 * endpoint builds; `scripts/check-greeting-line.mjs` holds both to the same
 * examples and checks every bundled personality's line is found.
 */

/** The sentence that says how to answer a greeting: from its opening words
 *  to the end of that sentence (a full stop, or the end of the line). */
export const GREETING_LINE = /[ \t]*To "how are you"[^\n]*?(?:\.(?=\s|$)|(?=\n)|$)/gi;

const OPENERS = "hi|hey|hello|hiya|howdy|yo|greetings|good morning|good afternoon|good evening|good day|g'day|morning|evening";
const ASKS = "how are you|how are you doing|how are you today|how're you|how are things|how is it going|how's it going|how have you been|how you doing|how do you do|what's up|whats up|sup|you ok|are you ok|you alright";
const GREETING = new RegExp(`^(?:(?:${OPENERS})(?: there)?(?: [a-z'-]+)?(?: (?:${ASKS}))?|(?:${ASKS})(?: [a-z'-]+)?)$`);

/** Is this message a greeting and nothing more? */
export function isGreeting(message: string): boolean {
  const said = message
    .toLowerCase()
    .replace(/[‘’]/g, "'")
    .replace(/[^a-z' -]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  return said.length > 0 && said.length <= 60 && GREETING.test(said);
}

/** A personality's text for one turn: with its greeting line when the
 *  person's message is a greeting, without it for anything else. */
export function personaForTurn(text: string, message: string): string {
  if (isGreeting(message)) return text;
  return text.replace(GREETING_LINE, "").replace(/[ \t]+\n/g, "\n").replace(/ {2,}/g, " ");
}
