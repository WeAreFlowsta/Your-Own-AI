// A link in a reply opens in the person's browser, not inside the app's
// window. Reply links carry target="_blank" (src/utils/renderMarkdown.ts),
// and the opener hands a click on one to the system's browser.
//
// The click is only made when the run has a stand-in for the system's
// "open" command, so no real browser window is opened on the screen:
//   D=$(mktemp -d); printf '#!/bin/sh\necho "$@" >> "%s/opened"\n' "$D" > "$D/xdg-open"; chmod +x "$D/xdg-open"
//   PATH="$D:$PATH" YOAI_E2E_OPEN_LOG="$D/opened" node e2e/run.mjs models --spec e2e/specs/models/reply-link.e2e.ts
// Also takes pictures of the Memory and Skills pages (their headings were
// changed with the reply text sizes; looked at by eye).
import { existsSync, readFileSync } from "node:fs";
import { waitForChat, ask, lastReply, shot } from "./_helpers";

// A host the app does not take for a web address to read (no known ending),
// asked for in pieces so the question itself holds no address.
const HOST = "linkhost.invalid/yoai";
const OPEN_LOG = process.env.YOAI_E2E_OPEN_LOG ?? "";

describe("a link in a reply", () => {
  it("is marked to open outside the app, and a click hands it to the system", async function () {
    this.timeout(600_000);
    await waitForChat();
    await ask(`Write one markdown link and nothing else. The link text is "test link". The address is the scheme https, then "://", then "${HOST}".`);
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 300_000, interval: 2000, timeoutMsg: "no reply" });
    const link = await browser.execute((url: string) => {
      const a = Array.from(document.querySelectorAll<HTMLAnchorElement>("a.reply-link")).find((x) => x.href.includes(url));
      return a ? { target: a.target, rel: a.rel, href: a.href } : null;
    }, HOST);
    const drawn = await browser.execute(() => Array.from(document.querySelectorAll<HTMLAnchorElement>("a")).map((a) => `${a.className}|${a.target}|${a.getAttribute("href")}`).filter((t) => /linkhost/.test(t)));
    console.log(`e2e: reply link | ${JSON.stringify(link)} | the reply: ${JSON.stringify(((await lastReply())?.text ?? "").slice(0, 200))} | links drawn: ${JSON.stringify(drawn)}`);
    if (!link) {
      console.log("e2e: reply link | the model did not write the link: nothing to check");
      this.skip();
    }
    expect(link!.target).toBe("_blank");
    expect(link!.rel).toContain("noopener");
    if (!OPEN_LOG) {
      console.log("e2e: reply link | no stand-in for the system's open command: the click is not made");
      return;
    }
    const before = await browser.getUrl();
    await browser.execute((url: string) => {
      Array.from(document.querySelectorAll<HTMLAnchorElement>("a.reply-link")).find((x) => x.href.includes(url))?.click();
    }, HOST);
    await browser.waitUntil(async () => existsSync(OPEN_LOG) && readFileSync(OPEN_LOG, "utf8").includes(HOST), { timeout: 15_000, timeoutMsg: "the click did not reach the system's open command" });
    // The app's own window stayed where it was.
    expect(await browser.getUrl()).toBe(before);
  });

  it("pictures of the Memory and Skills pages", async function () {
    this.timeout(120_000);
    for (const [name, path] of [["memory", "/your-memory/"], ["skills", "/add-ons/skills/"]] as const) {
      await browser.url(`tauri://localhost${path}`);
      await browser.pause(4000);
      await shot(`page-${name}`);
    }
  });
});
