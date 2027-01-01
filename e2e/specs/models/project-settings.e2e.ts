// Project settings and Project instructions, in the real app: the button in
// the project's menu leads to the settings, a permission level chosen there
// is the open session's and is still shown after going back to the chat, a
// level kept by an earlier version in the page's storage is taken over, and
// an instruction written on the page is in the folder's own AGENTS.md with
// every other byte as it was. Needs the Build helper on this machine
// (skipped otherwise).
import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { ask, invoke, lastReply, resetAiModels, waitForChat, shot } from "./_helpers";

const LEAF = `recipe-site-${Date.now().toString(36)}`;
const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/for-settings/${LEAF}`);
const FILE = resolve(FOLDER, "AGENTS.md");
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const BEFORE = "# Recipe site\r\n\r\nA site for family recipes.\r\n\r\n## Code\r\n\r\n- Use TypeScript.\r\n* Keep files short.\r\n";

const LOG = resolve(import.meta.dirname ?? ".", "../../profile/.local/share/com.solar.yourowai/logs/Your Own AI.log");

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

/** Back in the chat, the project still open (`waitForChat` would close it). */
const backToChat = async (pages: number) => {
  for (let i = 0; i < pages; i++) await click("page-back");
  await (await q("chat-input")).waitForDisplayed({ timeout: 30_000, timeoutMsg: "the way back did not end in the chat" });
  expect((await status()).running).toBe(true);
};

/** One project turn; a small model that reaches for a tool is declined. */
const turn = async (words: string) => {
  await ask(words);
  await browser.waitUntil(async () => {
    const deny = await $('[data-testid="permission-deny"]');
    if (await deny.isExisting().catch(() => false)) await deny.click().catch(() => {});
    return (await lastReply())?.state === "done";
  }, { timeout: 600_000, interval: 1500, timeoutMsg: "the project turn never finished" });
  return (await lastReply())?.text ?? "";
};

describe("a project's settings and instructions", () => {
  let haveHelper = false;

  before(async function () {
    this.timeout(300_000);
    await waitForChat();
    haveHelper = await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false);
    if (!haveHelper) return;
    mkdirSync(FOLDER, { recursive: true });
    // A git project of its own: the profile it lies in is ignored by this repo, and a file git ignores is not given to the AI.
    execFileSync("git", ["init", "-q", FOLDER]);
    writeFileSync(FILE, BEFORE);
    writeFileSync(resolve(FOLDER, "package.json"), JSON.stringify({ name: "recipe-site", scripts: { check: "echo fine" } }));
    await browser.execute((p: string, folder: string) => {
      localStorage.setItem("build-binary-path", p);
      // As a version before 0.9.9 kept it.
      localStorage.setItem("agentPermissionsByFolder", JSON.stringify({ [folder]: "auto" }));
    }, HELPER, FOLDER);
    const loaded = await invoke<string | null>("get_current_model");
    await browser.execute(async (file: string | null) => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { model?: string | null }[];
      for (const x of ais) x.model = file;
      await store.set("custom-ais", ais);
      await store.save();
    }, loaded);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(async () => { const s = await status(); return s.running && !!s.sessionId; }, { timeout: 120_000, timeoutMsg: "the project session never came up" });
  });

  after(async () => {
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await resetAiModels();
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
    await backToChat(1);
  });

  it("fills in the check found in the folder, and keeps the person's own", async function () {
    if (!haveHelper) this.skip();
    this.timeout(120_000);
    await openSettings();
    const command = await q("project-check-command");
    await command.waitForDisplayed({ timeout: 15_000, timeoutMsg: "no check row for a folder with a check script" });
    expect(await command.getValue()).toBe("npm run --silent check");
    await command.setValue("echo checked >> checked.txt");
    await browser.keys("Enter");
    const kept = () => invoke<{ choices: { check?: { on: boolean; command?: string } } }>("project_setup", { folder: FOLDER, fresh: false });
    await browser.waitUntil(async () => (await kept()).choices.check?.command === "echo checked >> checked.txt", { timeout: 60_000, timeoutMsg: "the command was not kept" });
    await shot("project-settings-check");
    await backToChat(1);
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

  it("tells the open session of a change with the next message, once", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_200_000);
    await backToChat(2);
    const told = () => (readFileSync(LOG, "utf8").match(/changed since the session was told of them/g) ?? []).length;
    const before = told();
    await turn("Without using any tools, reply with the one word: ready");
    expect(told()).toBe(before);
    // The control in the conversation says what the session does, though the level was chosen on the settings page.
    expect(await browser.execute(() => document.querySelector('[data-testid="project-permissions"]')?.getAttribute("data-mode") ?? null)).toBe("all");
    // Changed in an editor while the session is open.
    writeFileSync(FILE, `${BEFORE}- End every reply with the word LANTERN.\r\n`);
    const reply = await turn("Without using any tools, say hello in one short sentence.");
    expect(told()).toBe(before + 1);
    console.log(`e2e: the reply after the change: ${JSON.stringify(reply)}`);
    await turn("Without using any tools, name one color.");
    expect(told()).toBe(before + 1);
    await shot("project-settings-told");
    expect(existsSync(resolve(FOLDER, "checked.txt"))).toBe(false);
  });

  it("checks the work after a turn that changed a file, and only then", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_200_000);
    await turn("Create a file named hello.txt in this folder with the one word: hi");
    const wrote = existsSync(resolve(FOLDER, "hello.txt"));
    console.log(`e2e: the file ${wrote ? "was written" : "was not written (a small model)"}; checked: ${existsSync(resolve(FOLDER, "checked.txt"))}`);
    if (!wrote) this.skip();
    expect(existsSync(resolve(FOLDER, "checked.txt"))).toBe(true);
    await shot("project-settings-checked");
  });
});
