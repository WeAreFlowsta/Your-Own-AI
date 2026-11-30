// Where the chat's view rests, in a chat and in a project alike.
//
// When a question is sent it goes to the top of the page, with the reply
// starting under it. While the reply is shorter than the page nothing
// moves. Once it is longer, the view follows it: its end stays just above
// the bottom of the page. The same holds for whatever changes the height
// afterward (the page resized, a project's steps shown or folded away,
// pictures arriving), and for a conversation that has just been opened,
// which rests on its end.
//
// A person who scrolls up is left where they are: the view follows again
// when they come back down to where it would rest.

/** Space kept between the end of the reply and the bottom of the page. */
export const END_MARGIN = 16;
/** How far above the resting place still counts as being at it: a few
 *  pixels, so any scroll upward by the person is theirs to keep. */
export const FOLLOW_SLACK = 8;

/** Space kept above whatever is at the top of the page: the question's
 *  bubble is never flush with the edge, and an AI's picture, which stands a
 *  few pixels above its own message on a wide window, is never cut. */
export const TOP_GAP = 12;
/** How much of the reply (its picture and its row of buttons) stays in
 *  view under a question taller than the page. */
export const REPLY_IN_VIEW = 140;

/**
 * Where a newly sent question is put: its top just under the top of the
 * page. A question taller than the page (a long paste) is put further up,
 * so the start of the reply under it is in view. `replyTop`: the top of
 * the reply's message.
 */
export function anchorTop(questionTop: number, replyTop: number, pageHeight: number): number {
  return Math.max(questionTop - TOP_GAP, replyTop - (pageHeight - REPLY_IN_VIEW));
}

/**
 * The scroll position the view rests at. All in the scrolled content's own
 * coordinates: `anchor` is where the last question was put (`anchorTop`),
 * `endBottom` the end of its reply's words, `pageHeight` the height of the
 * visible page and `maxTop` the furthest it can scroll.
 */
export function restingTop(anchor: number, endBottom: number, pageHeight: number, maxTop: number): number {
  const followsEnd = endBottom - pageHeight + END_MARGIN;
  return Math.max(0, Math.min(maxTop, Math.max(anchor, followsEnd)));
}

/** Move a scrolling list to `top` at once, itself and nothing around it.
 *  (`scrollIntoView` also moves whatever the list sits in, when that has a
 *  few pixels more than it shows: the top of the chat then slides under
 *  the header.) */
export function moveList(list: HTMLElement, top: number) {
  const smooth = list.style.scrollBehavior;
  list.style.scrollBehavior = "auto";
  list.scrollTop = top;
  list.style.scrollBehavior = smooth;
}

/** Is a view at `scrollTop` at its resting place (or past it)? Above it by
 *  more than the slack, the person has gone up to read. */
export function atRest(scrollTop: number, resting: number): boolean {
  return scrollTop >= resting - FOLLOW_SLACK;
}
