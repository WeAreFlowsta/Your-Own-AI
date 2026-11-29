/**
 * Where "Back" goes: the page the person was on before this one.
 *
 * The app keeps the pages visited in this run, oldest first. Moving
 * around inside one page (a tab, a section) changes that page's entry and
 * adds none, so Back returns to the page before at the place it was left.
 * Pressing Back leaves the current page: pressed again, it goes one page
 * further, and ends at the chat. Reaching a page any other way adds it,
 * so Back from there is always the page the person was just on.
 */

const KEY = "yoai-pages-visited";
const MOST = 50;
/** Where Back goes when nothing came before. */
export const HOME = "/chat/";

/** A page's path without what follows it, and without a closing slash. */
export function pathOf(href: string): string {
  const path = href.split("#")[0].split("?")[0].replace(/\/+$/, "");
  return path === "" ? "/" : path;
}

/** Pages that are not places to go back to: the start, which only sends
 *  the person on, and the first-run welcome. */
function passedThrough(path: string): boolean {
  return path === "/" || path === "/welcome";
}

/** The pages visited once `href` is the page shown. `byBack`: it was
 *  reached with the Back button, which leaves the page it was pressed on. */
export function visited(pages: string[], href: string, byBack = false): string[] {
  const path = pathOf(href);
  if (passedThrough(path)) return pages;
  const top = pages[pages.length - 1];
  if (top !== undefined && pathOf(top) === path) return [...pages.slice(0, -1), href];
  const before = pages[pages.length - 2];
  if (byBack && before !== undefined && pathOf(before) === path) return [...pages.slice(0, -2), href];
  if (byBack) return [...pages.slice(0, -1), href];
  return [...pages, href].slice(-MOST);
}

/** Where Back goes from the page shown. */
export function backFrom(pages: string[]): string {
  return pages.length >= 2 ? pages[pages.length - 2] : HOME;
}

let held: string[] | null = null;

function pages(): string[] {
  if (held) return held;
  try {
    const raw = JSON.parse(sessionStorage.getItem(KEY) ?? "[]");
    held = Array.isArray(raw) ? raw.filter((p): p is string => typeof p === "string") : [];
  } catch {
    held = [];
  }
  return held;
}

/** Back was pressed, and leads to this page. */
let leadingBackTo: string | null = null;

/** Called whenever the page shown changes. */
export function notePage(href: string): void {
  const byBack = leadingBackTo !== null && pathOf(leadingBackTo) === pathOf(href);
  if (pathOf(href) !== pathOf(pages()[pages().length - 1] ?? "")) leadingBackTo = null;
  held = visited(pages(), href, byBack);
  try {
    sessionStorage.setItem(KEY, JSON.stringify(held));
  } catch {
    /* kept for this page load only */
  }
}

/** The page Back leads to now. Asked for when Back is pressed: the next
 *  page shown is then reached by Back. */
export function backTarget(): string {
  leadingBackTo = backFrom(pages());
  return leadingBackTo;
}
