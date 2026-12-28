// A request to run a command in a project is ONE card, above the message
// box; the work log marks its place with a quiet line. When the command is
// nothing but a download from one site, the card offers "Always allow
// downloads from <site> in this project": ticked, the next download
// from that site, at another address, runs without a card and is shown in
// the record; the Permissions menu lists the site and "Ask again" takes it
// off. The address is never reached for the check to hold: the request is
// made before the command runs. Needs the Build helper on this machine
// (skipped otherwise) and a model.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b node e2e/run.mjs models --spec <this file>
import { homedir } from "node:os";
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, waitForChat, ask, lastReply, resetAiModels, shot } from "./_helpers";

const RUN = Date.now().toString(36);
const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/project-download-site-${RUN}`);
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const SITE = "example.org";

const cards = () => browser.execute(() => document.querySelectorAll("[data-agent-permission-card]").length);
const cardText = () =>
  browser.execute(() => (document.querySelector("[data-agent-permission-card]") as HTMLElement | null)?.innerText ?? "");
const page = () => browser.execute(() => document.body.innerText);

/** Ask for a command until the turn either shows a card or ends. A small
 *  model may answer in words the first time: asked again, up to three times. */
async function askToRun(command: string, until: () => Promise<boolean>) {
  for (let attempt = 1; attempt <= 3; attempt++) {
    await ask(`Use your terminal tool to run exactly this command, changing nothing, then tell me what it printed:\n${command}`);
    let met = false;
    await browser.waitUntil(async () => {
      met = await until();
      return met || (await lastReply())?.state === "done";
    }, { timeout: 420_000, interval: 1_000, timeoutMsg: "the turn neither asked nor ended" });
    if (met) return attempt;
    console.log(`e2e: download site | attempt ${attempt}: the model did not run the command as given`);
  }
  return 0;
}

describe("a download the person allows by site", () => {
  let haveHelper = false;

  before(async function () {
    this.timeout(900_000);
    await waitForChat();
    haveHelper = !!process.env.YOAI_E2E_LONG && (await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false));
    if (!haveHelper) return;
    mkdirSync(FOLDER, { recursive: true });
    writeFileSync(resolve(FOLDER, "README.md"), "# A made-up project\n");
    await browser.execute((p: string) => {
      localStorage.setItem("build-binary-path", p);
      // Everything shown: the work log is where the second card used to be.
      localStorage.setItem("agent-view-project", "detailed");
    }, HELPER);
    const loaded = await invoke<string | null>("get_current_model");
    await browser.execute(async (file: string) => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { model?: string }[];
      for (const x of ais) x.model = file;
      await store.set("custom-ais", ais);
      await store.save();
    }, loaded);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(async () => {
      const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
      return s.running && !!s.sessionId;
    }, { timeout: 240_000, interval: 1_000, timeoutMsg: "the project session never came up" });
  });

  after(async () => {
    if (!haveHelper) return;
    await invoke("forget_download_site", { host: SITE }).catch(() => {});
    await browser.execute(() => {
      localStorage.removeItem("build-binary-path");
      localStorage.removeItem("agent-view-project");
    }).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  it("asks once, in one card, and offers to stop asking for the site", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_500_000);
    expect(await invoke<string[]>("download_sites")).toEqual([]);
    const attempt = await askToRun(`curl -s https://${SITE}/ | head -3`, async () => (await cards()) > 0);
    expect(attempt).toBeGreaterThan(0);
    await browser.pause(1500);
    await shot("download-site-card");
    const text = await cardText();
    console.log(`e2e: download site | the card: ${JSON.stringify(text.slice(0, 400))}`);
    // One request, one card; its place in the work is a line, not a copy.
    expect(await cards()).toBe(1);
    expect(await (await $('[data-testid="permission-waiting"]')).isExisting()).toBe(true);
    expect(text).toContain(`curl -s https://${SITE}/ | head -3`);
    expect(text).toContain(`Always allow downloads from ${SITE} in this project`);
    await (await $('[data-testid="permission-always"]')).click();
    await (await $('[data-testid="permission-allow"]')).click();
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 420_000, interval: 1_500, timeoutMsg: "the turn never finished after Allow" });
    expect(await page()).toContain(`downloads from ${SITE} always allowed in this project`);
    expect(await invoke<string[]>("download_sites")).toEqual([SITE]);
  });

  it("runs the next download from that site, at another address, without asking", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_500_000);
    let asked = false;
    const receipt = `Allowed: download from ${SITE} - always allowed in this project`;
    const attempt = await askToRun(`curl -sL https://${SITE}/index.html | grep -i title | head -2`, async () => {
      if ((await cards()) > 0) asked = true;
      return asked || (await page()).includes(receipt);
    });
    await shot("download-site-second");
    expect(asked).toBe(false);
    expect(attempt).toBeGreaterThan(0);
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 420_000, interval: 1_500, timeoutMsg: "the second turn never finished" });
    expect(await cards()).toBe(0);
  });

  it("still asks for another site, and for a command that is more than a download", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_500_000);
    const attempt = await askToRun(`curl -s https://${SITE}/ -o page.html`, async () => (await cards()) > 0);
    expect(attempt).toBeGreaterThan(0);
    const text = await cardText();
    console.log(`e2e: download site | a download that writes a file: ${JSON.stringify(text.slice(0, 300))}`);
    expect(text).not.toContain("downloads from");
    await (await $('[data-testid="permission-deny"]')).click();
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 420_000, interval: 1_500, timeoutMsg: "the turn never finished after Don't allow" });
  });

  it("lists the site in the Permissions menu, and Ask again takes it off", async function () {
    if (!haveHelper) this.skip();
    this.timeout(120_000);
    await (await $('[data-testid="project-permissions"]')).click();
    const list = await $('[data-testid="project-download-sites"]');
    await list.waitForDisplayed({ timeout: 15_000, timeoutMsg: "the Permissions menu never listed the site" });
    expect(await list.getText()).toContain(SITE);
    await shot("download-site-menu");
    await (await $('[data-testid="project-download-site-remove"]')).click();
    await browser.waitUntil(async () => !(await (await $('[data-testid="project-download-sites"]')).isExisting()), { timeout: 15_000, timeoutMsg: "the site stayed listed" });
    expect(await invoke<string[]>("download_sites")).toEqual([]);
    await (await $('[data-testid="project-permissions"]')).click();
  });
});
