// Up and Down in the message field: stepping through what the person has
// already sent in the open conversation, the way a terminal does.
//
// Up shows the message before, Down the one after, and Down past the newest
// puts back what was in the field when the stepping began (nothing, if it
// was empty). Nothing is stored for this: the list is read from the
// conversation that is on screen.

/** Where the stepping stands: which sent message is shown, the words it was
 *  shown as, and what the field held before the first Up. */
export interface Recall {
  at: number;
  shown: string;
  draft: string;
}

/** What a key does: the field's new text and the new standing, or null when
 *  the key is not ours and moves the caret as usual. */
export type RecallStep = { text: string; recall: Recall | null } | null;

const same = (a: string, b: string) => a.replace(/\n+$/, '') === b.replace(/\n+$/, '');

/** The person's own messages of a conversation, oldest first. One sent
 *  several times in a row is listed once; one with no words (a picture
 *  alone) is left out. */
export function sentTexts(messages: ReadonlyArray<{ role: string; content: string }>): string[] {
  const out: string[] = [];
  for (const m of messages) {
    if (m.role !== 'user') continue;
    const text = (m.content ?? '').trim();
    if (!text || out[out.length - 1] === text) continue;
    out.push(text);
  }
  return out;
}

/** One press of Up or Down.
 *
 *  `current` is the field's text and `wraps` says it runs over more than one
 *  line on screen. While the field shows a recalled message unchanged, both
 *  keys step. Otherwise only Up acts, and only from an empty field or a
 *  draft of one line: in a longer draft the arrows belong to the caret. A
 *  recalled message that has been edited is a draft like any other. */
export function stepSent(sent: ReadonlyArray<string>, current: string, recall: Recall | null, key: 'up' | 'down', wraps: boolean): RecallStep {
  const stepping = recall !== null && recall.at >= 0 && recall.at < sent.length && sent[recall.at] === recall.shown && same(current, recall.shown);
  if (stepping) {
    const at = key === 'up' ? recall.at - 1 : recall.at + 1;
    // Up on the oldest stays there; the key is still ours.
    if (at < 0) return { text: recall.shown, recall };
    // Down past the newest: back to what was there before.
    if (at >= sent.length) return { text: recall.draft, recall: null };
    return { text: sent[at], recall: { at, shown: sent[at], draft: recall.draft } };
  }
  if (key !== 'up' || sent.length === 0) return null;
  if (current.replace(/\n+$/, '').includes('\n') || (wraps && current.trim() !== '')) return null;
  const at = sent.length - 1;
  return { text: sent[at], recall: { at, shown: sent[at], draft: current.replace(/\n+$/, '') } };
}
