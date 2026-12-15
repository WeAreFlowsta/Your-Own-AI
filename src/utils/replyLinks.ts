// Links inside a reply: only web addresses are followed.

let installed = false;

/** Watch clicks on links in replies, once for the whole window. A web
 *  address opens the way the Sources list's links do (a new window, which
 *  is the person's browser); anything else a reply's link names is not
 *  followed, so a click never takes the app's own window somewhere. */
export function installReplyLinks(): void {
  if (installed || typeof document === "undefined") return;
  installed = true;
  document.addEventListener("click", (e) => {
    const a = (e.target as Element | null)?.closest?.(".markdown-content a[href]") as HTMLAnchorElement | null;
    if (a && !webAddress(a.getAttribute("href") ?? "")) e.preventDefault();
  });
}

/** An http or https address, and nothing else. */
export function webAddress(href: string): boolean {
  try {
    const u = new URL(href);
    return u.protocol === "https:" || u.protocol === "http:";
  } catch {
    return false;
  }
}
