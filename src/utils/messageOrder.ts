/**
 * A conversation's messages in order, and the two places a turn takes in it.
 *
 * Until 0.9.9 a reply took its number only when it was recorded: after the
 * question's own record, and after the check against an attached file. A
 * question sent in that time took the same number, and the conversation
 * opened again with both questions first and the answers after them.
 */

/** The places of one turn, both taken when it starts. */
export interface TurnPlaces {
  question: number;
  reply: number;
  /** The first place free after the turn. */
  next: number;
}

export const placesFrom = (next: number): TurnPlaces => ({ question: next, reply: next + 1, next: next + 2 });

/**
 * The messages with a turn's own two in their place: a reply that is done or
 * running here, and not among the recorded ones yet. The answer goes under
 * its question, which may not be the last one: the answer to the question
 * after it can be recorded first.
 */
export function withTurn<T extends { role: string; content: string }>(messages: T[], user: T, answer: T | null): T[] {
  const same = (m: T) => m.role === "user" && m.content === user.content;
  if (!messages.some(same)) return [...messages, user, ...(answer ? [answer] : [])];
  if (!answer) return messages;
  let at = messages.length;
  for (let i = messages.length - 1; i >= 0; i--) {
    if (same(messages[i]) && messages[i + 1]?.role !== "assistant") { at = i + 1; break; }
  }
  return [...messages.slice(0, at), answer, ...messages.slice(at)];
}

/**
 * By number. A number held twice by an answer and a question is from before
 * (see above): the answer belongs to the question before it, so it goes
 * first. Otherwise two devices wrote while apart: the time settles it, then
 * the hash, the same way everywhere. `read_order` in commands_holochain.rs
 * is the same rule.
 */
export function inOrder(
  a: { sequence: number; role: string; timestamp: number; hash: string },
  b: { sequence: number; role: string; timestamp: number; hash: string },
): number {
  return (
    a.sequence - b.sequence ||
    Number(a.role === "user") - Number(b.role === "user") ||
    a.timestamp - b.timestamp ||
    a.hash.localeCompare(b.hash)
  );
}
