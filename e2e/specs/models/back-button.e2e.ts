// Every page has its heading with a Back button beside it, and Back
// returns to the page the person was on before, whichever that was, at
// the place they left it. The chat is where the app starts and has none.
import { waitForChat } from "./_helpers";

const PAGES = [
  "/your-ais/",
  "/your-memory/",
  "/memory-sent/",
  "/memory-update/",
  "/conversations/",
  "/settings/",
  "/setup/",
  "/online-models/",
  "/add-ons/",
  "/add-ons/characters/",
  "/add-ons/components/",
  "/add-ons/imports/",
  "/add-ons/mcp/",
  "/add-ons/skills/",
];

const BACK = '[data-testid="page-back"]';
const here = () => browser.execute(() => location.pathname.replace(/\/+$/, "") + location.search + location.hash);
const open = async (path: string) => {
  await browser.url(`tauri://localhost${path}`);
  await (await $(BACK)).waitForExist({ timeout: 60_000, timeoutMsg: `${path} has no Back button` });
};
// Pressed a moment after the call returns, so the answer to the call is
// not lost to the page change it starts.
const back = async () => {
  await browser.execute((sel: string) => {
    setTimeout(() => (document.querySelector(sel) as HTMLElement | null)?.click(), 50);
  }, BACK);
};
const arrive = async (at: string) => {
  let seen = "";
  try {
    await browser.waitUntil(async () => (seen = await here()) === at, { timeout: 120_000, interval: 1_000 });
  } catch {
    const pages = await browser.execute(() => sessionStorage.getItem("yoai-pages-visited")).catch(() => "?");
    throw new Error(`Back did not arrive at ${at}: the page shown is ${seen}, the pages noted are ${pages}`);
  }
};

describe("the Back button", () => {
  before(async function () {
    this.timeout(600_000);
    await waitForChat();
  });

  it("is beside the heading on every page", async function () {
    this.timeout(900_000);
    const missing: string[] = [];
    for (const path of PAGES) {
      await open(path);
      const found = await browser.execute((sel: string) => {
        const button = document.querySelector(sel);
        const row = button?.parentElement;
        const heading = row?.querySelector("h1, h2");
        return { heading: heading?.textContent?.replace(/\s+/g, " ").trim() ?? "" };
      }, BACK);
      console.log(`e2e: back button | ${path} | heading ${JSON.stringify(found.heading)}`);
      if (!found.heading) missing.push(path);
    }
    expect(missing).toEqual([]);
  });

  it("goes to the page before, whichever it was", async function () {
    this.timeout(600_000);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    // The same page, reached from two different ones.
    await open("/your-ais/");
    await open("/your-memory/");
    await back();
    await arrive("/your-ais");
    await open("/settings/");
    await open("/your-memory/");
    await back();
    await arrive("/settings");
  });

  it("pressed again goes one page further back, and ends at the chat", async function () {
    this.timeout(600_000);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await open("/add-ons/");
    await open("/add-ons/imports/");
    await open("/conversations/");
    await back();
    await arrive("/add-ons/imports");
    await back();
    await arrive("/add-ons");
    await back();
    await arrive("/chat");
    expect(await (await $(BACK)).isExisting()).toBe(false);
  });

  it("from a page opened a second time goes to the page just left", async function () {
    this.timeout(600_000);
    await open("/your-ais/");
    await open("/settings/");
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await open("/settings/");
    await back();
    await arrive("/chat");
  });

  it("returns to a page at the place it was left", async function () {
    this.timeout(600_000);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await open("/settings/#settings-engines");
    await open("/add-ons/components/");
    await back();
    await arrive("/settings#settings-engines");
  });
});
