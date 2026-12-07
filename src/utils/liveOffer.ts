/**
 * The live-information offer ("This may be out of date ...") is for
 * questions about the world as it is now. A question about the person's
 * own things is not one of those when memory has something for it.
 * Words only: no imports, so it can be tested by itself.
 */

/** Does the question speak of the person's own things ("do I have", "my
 *  booking", "did we decide")? Fixed words, no model. */
export function asksAboutTheirOwn(question: string): boolean {
  return /(^|[^\p{L}\p{N}'])(i|i'm|i've|i'd|my|mine|me|we|we've|our|ours)(?=$|[^\p{L}\p{N}])/iu.test(question.replace(/\u2019/g, "'"));
}
