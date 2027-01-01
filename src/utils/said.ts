/** What a person reads when something failed; the technical part goes to
 *  the app's log. */
import { uiLog } from "./uiLog";

export function said(words: string, e: unknown): string {
  uiLog(`[said] ${words} ${String(e).slice(0, 300)}`);
  return words;
}
