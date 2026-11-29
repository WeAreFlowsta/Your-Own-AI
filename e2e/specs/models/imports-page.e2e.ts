// The Imports page in Add-ons: a tool whose sessions are on this computer
// has a row that says what is there and reads nothing until the person
// chooses; the options sit one step behind it; "Import once" brings in the
// chosen projects and the row says so; "Realtime sync" turns into "Turn
// off". The import card is here and no longer on the Memory page. Sessions
// are written into the test app's own home folder, from a short word list.
import { mkdirSync, utimesSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { waitForChat, shot } from "./_helpers";

const WORDS = "harbor lantern ticket ledger orchard copper window ferry marble signal garden timber anchor velvet candle meadow".split(" ");
const sentence = (seed: number, n: number) => Array.from({ length: 9 }, (_, i) => WORDS[(seed + n * 7 + i * 3) % WORDS.length]).join(" ") + ` number ${n}.`;
const lines = (cwd: string, seed: number, count: number, startMs: number) =>
  Array.from({ length: count }, (_, i) =>
    JSON.stringify({
      type: i % 2 === 0 ? "user" : "assistant",
      cwd,
      timestamp: new Date(startMs + i * 30_000).toISOString(),
      message: { role: i % 2 === 0 ? "user" : "assistant", content: [{ type: "text", text: sentence(seed, i) }] },
    }),
  ).join("\n") + "\n";

const text = (testId: string) => browser.execute((id: string) => document.querySelector(`[data-testid="${id}"]`)?.textContent?.replace(/\s+/g, " ").trim() ?? null, testId);
const press = async (testId: string) => {
  const el = await $(`[data-testid="${testId}"]`);
  await el.waitForExist({ timeout: 20_000 });
  await browser.execute((id: string) => (document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null)?.click(), testId);
};

describe("the Imports page", () => {
  const home = process.env.YOAI_E2E_HOME ?? resolve(process.cwd(), "e2e/profile");
  const store = join(home, ".claude", "projects");
  const row = "tool-import-claude-code";
  const line = "tool-import-line-claude-code";

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    const start = Date.UTC(2026, 4, 11, 9, 0, 0);
    const then = new Date(Date.now() - 10 * 60_000);
    for (const [dir, cwd, name, seed, count] of [
      ["-scratch-bakery", "/scratch/bakery", "aaaaaaaa-3333-4444-8555-00000000000a", 1, 10],
      ["-scratch-bakery", "/scratch/bakery", "bbbbbbbb-3333-4444-8555-00000000000b", 40, 6],
      ["-scratch-client", "/scratch/client", "cccccccc-3333-4444-8555-00000000000c", 80, 4],
    ] as const) {
      mkdirSync(join(store, dir), { recursive: true });
      const file = join(store, dir, `${name}.jsonl`);
      writeFileSync(file, lines(cwd, seed, count, start));
      utimesSync(file, then, then);
    }
  });

  it("is a kind in Add-ons, and its row says what is there and that nothing is read yet", async function () {
    await browser.url("tauri://localhost/add-ons/");
    const card = await $("h2=Imports");
    await card.waitForExist({ timeout: 30_000 });
    await browser.url("tauri://localhost/add-ons/imports/");
    await (await $(`[data-testid="${row}"]`)).waitForExist({ timeout: 30_000 });
    expect(await text(line)).toBe("3 sessions in 2 projects. Nothing is read until you choose.");
    expect(await (await $(`[data-testid="${row}"]`)).getAttribute("data-mode")).toBe("off");
    // The options are not shown until asked for.
    expect(await (await $('[data-testid="tool-import-panel-claude-code"]')).isExisting()).toBe(false);
    await shot("imports-page-first");
  });

  it("keeps the options one step behind the row, and a project can be left out", async function () {
    await press("tool-import-options-claude-code");
    await (await $('[data-testid="tool-import-panel-claude-code"]')).waitForExist({ timeout: 10_000 });
    const panel = await text("tool-import-panel-claude-code");
    console.log(`e2e: imports page | options | ${panel}`);
    expect(panel).toContain("Goes to");
    expect(panel).toContain("Only what I said");
    expect(panel).toContain("bakery");
    expect(panel).toContain("client");
    await press("tool-import-folder--scratch-client");
    await browser.waitUntil(async () => (await browser.execute(() => (document.querySelector('[data-testid="tool-import-folder--scratch-client"]') as HTMLInputElement | null)?.checked)) === false, { timeout: 20_000, timeoutMsg: "the client project stayed ticked" });
    await shot("imports-page-options");
  });

  it("imports once, says so, and with realtime sync the row offers only Turn off", async function () {
    this.timeout(600_000);
    await press("tool-import-once-claude-code");
    await browser.waitUntil(async () => (await text(line)) === "3 sessions in 2 projects. All brought in.", { timeout: 240_000, interval: 2_000, timeoutMsg: `the row did not say all was brought in: ${await text(line)}` });
    await shot("imports-page-once-done");

    await press("tool-import-realtime-claude-code");
    await browser.waitUntil(async () => (await text(line))?.startsWith("Realtime sync is on to ") ?? false, { timeout: 60_000, interval: 1_000, timeoutMsg: `the row did not say realtime sync is on: ${await text(line)}` });
    console.log(`e2e: imports page | realtime | ${await text(line)}`);
    expect(await text(line)).toMatch(/^Realtime sync is on to .+\. 2 sessions brought in\.$/);
    expect(await (await $('[data-testid="tool-import-off-claude-code"]')).isExisting()).toBe(true);
    expect(await (await $('[data-testid="tool-import-once-claude-code"]')).isExisting()).toBe(false);
    await shot("imports-page-realtime");

    await press("tool-import-off-claude-code");
    await browser.waitUntil(async () => (await (await $(`[data-testid="${row}"]`)).getAttribute("data-mode")) === "off", { timeout: 30_000, timeoutMsg: "realtime sync did not turn off" });
  });

  it("holds the import card, which is no longer on the Memory page", async function () {
    await browser.url("tauri://localhost/add-ons/imports/");
    await browser.waitUntil(async () => browser.execute(() => document.body.innerText.includes("Import your history")), { timeout: 30_000, timeoutMsg: "the import card is not on the Imports page" });
    // A coding tool's sessions come with the replies unless the person says otherwise.
    expect(await browser.execute(() => document.body.innerText.includes("From a file or another tool"))).toBe(true);
    await browser.url("tauri://localhost/your-memory/");
    await browser.waitUntil(async () => browser.execute(() => /\bMap\b/.test(document.body.innerText) && /\bRules\b/.test(document.body.innerText)), { timeout: 30_000, timeoutMsg: "the Memory page did not show its boards" });
    await browser.pause(2_000);
    expect(await browser.execute(() => document.body.innerText.includes("Import your history"))).toBe(false);
  });
});
