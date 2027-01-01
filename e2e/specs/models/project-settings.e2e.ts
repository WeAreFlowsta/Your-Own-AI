// Project settings and Project instructions, in the real app: the button in
// the project's menu leads to the settings, a permission level chosen there
// is the open session's and is still shown after going back to the chat, a
// level kept by an earlier version in the page's storage is taken over, and
// an instruction written on the page is in the folder's own AGENTS.md with
// every other byte as it was. Needs the Build helper on this machine
// (skipped otherwise).
import { homedir } from "node:os";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, waitForChat, shot } from "./_helpers";

const LEAF = `recipe-site-${Date.now().toString(36)}`;
const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/for-settings/${LEAF}`);
const FILE = resolve(FOLDER, "AGENTS.md");
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const BEFORE = "# Recipe site\r\n\r\nA site for family recipes.\r\n\r\n## Code\r\n\r\n- Use TypeScript.\r\n* Keep files short.\r\n";

const q = (id: string) => $(`[data-testid="${id}"]`);
const text = (id: string) => browser.execute((i: string) => (document.querySelector(`[data-testid="${i}"]`) as HTMLElement | null)?.innerText ?? null, id);
const pressed = (id: string) => browser.execute((i: string) => document.querySelector(`[data-testid="${i}"]`)?.getAttribute("aria-pressed") ?? null, id);
const status = () => invoke<{ running: boolean; sessionId: string | null; permissionMode: string }>("build_agent_status");
const click = async (id: string) => {
  await (await q(id)).waitForClickable({ timeout: 15_000, timeoutMsg: `${id} never became clickable` });
  await (await q(id)).click();
};
const openSettings = async () => {
  await click("project-pill-name");
  await click("open-project-settings");
  await (await q("project-settings-page")).waitForDisplayed({ timeout: 15_000, timeoutMsg: "the settings page never opened" });
};

describe("a project's settings and instructions", () => {
  let haveHelper = false;

  before(async function () {
    this.timeout(300_000);
    await waitForChat();
    haveHelper = await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false);
    if (!haveHelper) return;
    mkdirSync(FOLDER, { recursive: true });
    writeFileSync(FILE, BEFORE);
    await browser.execute((p: string, folder: string) => {
      localStorage.setItem("build-binary-path", p);
      // As a version before 0.9.9 kept it.
      localStorage.setItem("agentPermissionsByFolder", JSON.stringify({ [folder]: "auto" }));
    }, HELPER, FOLDER);
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(async () => { const s = await status(); return s.running && !!s.sessionId; }, { timeout: 120_000, timeoutMsg: "the project session never came up" });
  });

  after(async () => {
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
  });

  it("takes over a level an earlier version kept, and keeps nothing readable", async function () {
    if (!haveHelper) this.skip();
    expect((await status()).permissionMode).toBe("auto");
    expect(await browser.execute(() => localStorage.getItem("agentPermissionsByFolder"))).toBe(null);
    expect(await invoke<string | null>("project_level", { folder: FOLDER })).toBe("auto");
  });

  it("opens from the menu, filled in, and a level chosen there is the open session's", async function () {
    if (!haveHelper) this.skip();
    this.timeout(120_000);
    await openSettings();
    await browser.waitUntil(async () => !!(await text("project-row-instructions-tech"))?.includes("AGENTS.md · 3 instructions"), { timeout: 15_000, timeoutMsg: "the row never named the file and its count" });
    expect(await pressed("project-level-auto")).toBe("true");
    await shot("project-settings-1");
    await click("project-level-all");
    await browser.waitUntil(async () => (await status()).permissionMode === "all", { timeout: 10_000, timeoutMsg: "the open session did not take the level" });
    expect(await invoke<string | null>("project_level", { folder: FOLDER })).toBe("all");
    // Back in the chat the control says what the session does.
    await click("page-back");
    await browser.waitUntil(async () => browser.execute(() => document.querySelector('[data-testid="project-permissions"]')?.getAttribute("data-mode") === "all"), { timeout: 20_000, timeoutMsg: "back in the chat the level shown was not the session's" });
  });

  it("writes one instruction into the folder's own file and leaves every other byte", async function () {
    if (!haveHelper) this.skip();
    this.timeout(120_000);
    await openSettings();
    await click("project-open-instructions");
    await browser.waitUntil(async () => (await $$('[data-testid="instruction"]').length) === 3, { timeout: 15_000, timeoutMsg: "the instructions were not listed" });
    await shot("project-instructions-1");
    await (await $$('[data-testid="instruction-edit"]'))[1].click();
    await (await q("instruction-field")).setValue("Use TypeScript everywhere.");
    await click("instruction-save");
    await browser.waitUntil(() => readFileSync(FILE, "utf8") === BEFORE.replace("Use TypeScript.", "Use TypeScript everywhere."), { timeout: 10_000, timeoutMsg: "the file is not the old one with one line changed" });
    // Changed by another program while it is on screen: nothing is written over.
    writeFileSync(FILE, BEFORE);
    await (await $$('[data-testid="instruction-delete"]'))[2].click();
    await (await q("instructions-notice")).waitForDisplayed({ timeout: 10_000, timeoutMsg: "no word that the file had changed" });
    expect(readFileSync(FILE, "utf8")).toBe(BEFORE);
  });
});
