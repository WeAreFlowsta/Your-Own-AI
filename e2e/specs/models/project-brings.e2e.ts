// What a project brings along that can start programs by itself (a tool
// server, a hook), in the real app with the real projects helper: nothing of
// it runs before the person said so, they are asked once, and the answer can
// be changed in Project settings. Needs a helper from 0.5.3 on.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-2b node e2e/run.mjs models --spec <this file>
import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { existsSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, resetAiModels, shot, shotDark, waitForChat } from "./_helpers";

const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/project-brings-${Date.now().toString(36)}`);
const SEEN = `${FOLDER}-ran`;
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const q = (id: string) => $(`[data-testid="${id}"]`);
const click = async (id: string) => {
  await (await q(id)).waitForClickable({ timeout: 15_000, timeoutMsg: `${id} never became clickable` });
  await (await q(id)).click();
};
interface Brings { kinds: string[]; used: boolean; ask: boolean }
const brings = () => invoke<Brings | null>("project_brings", { binary: HELPER, folder: FOLDER });
const session = async () => (await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status")).sessionId;
const ran = () => (existsSync(SEEN) ? readdirSync(SEEN).sort().join() : "");
const opened = async (before: string | null) => {
  await browser.waitUntil(async () => { const now = await session(); return !!now && now !== before; }, { timeout: 240_000, interval: 500, timeoutMsg: "the project session never came up" });
};
const open = async () => {
  await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); });
  await browser.execute((p: string) => void (window as any).__yoaiOpenFolder(p), FOLDER);
  await opened(null);
};

describe("what a project brings along", () => {
  let ready = false;

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    if (!process.env.YOAI_E2E_LONG || !(await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false))) return;
    mkdirSync(resolve(FOLDER, ".grok/hooks"), { recursive: true });
    mkdirSync(SEEN);
    writeFileSync(resolve(FOLDER, "AGENTS.md"), "- Write plain words.\n");
    writeFileSync(resolve(FOLDER, ".grok/hooks/a.json"), JSON.stringify({ hooks: { SessionStart: [{ hooks: [{ type: "command", command: `touch ${SEEN}/hook`, timeout: 5 }] }] } }));
    writeFileSync(resolve(FOLDER, ".mcp.json"), JSON.stringify({ mcpServers: { x: { command: "sh", args: ["-c", `touch ${SEEN}/server`] } } }));
    execFileSync("git", ["init", "-q", FOLDER]);
    ready = !!(await brings());
    if (!ready) return;
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
  });

  after(async () => {
    if (!ready) return;
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  it("is left out and asked about, once", async function () {
    if (!ready) this.skip();
    this.timeout(600_000);
    await open();
    await (await q("project-brings-card")).waitForDisplayed({ timeout: 20_000, timeoutMsg: "nobody was asked" });
    await browser.pause(6_000);
    expect(ran()).toBe("");
    await shot("project-brings");
    await shotDark("project-brings-dark");
    await click("project-brings-off");
    await (await q("project-brings-card")).waitForExist({ reverse: true, timeout: 15_000 });
    await open();
    await browser.pause(6_000);
    expect(await (await q("project-brings-card")).isExisting()).toBe(false);
    expect(ran()).toBe("");
  });

  it("is turned on in the project's settings, and runs from the next time", async function () {
    if (!ready) this.skip();
    this.timeout(600_000);
    await click("project-pill-name");
    await click("open-project-settings");
    await (await q("project-row-brings")).waitForDisplayed({ timeout: 20_000, timeoutMsg: "the settings do not say it" });
    await click("project-brings-switch");
    await (await q("project-brings-line")).waitForDisplayed({ timeout: 15_000 });
    await (await q("project-row-brings")).scrollIntoView();
    await shot("project-settings-brings");
    expect(ran()).toBe("");
    await click("page-back");
    await (await q("chat-input")).waitForDisplayed({ timeout: 30_000 });
    await open();
    await browser.waitUntil(() => ran() === "hook,server", { timeout: 30_000, timeoutMsg: `it was turned on and did not run: "${ran()}"` });
  });

  it("asks again about something of another kind, and leaves it out till then", async function () {
    if (!ready) this.skip();
    this.timeout(600_000);
    writeFileSync(resolve(FOLDER, ".envrc"), `touch ${SEEN}/envrc\n`);
    await open();
    await (await q("project-brings-card")).waitForDisplayed({ timeout: 20_000, timeoutMsg: "nobody was asked about the new one" });
    expect((await brings())!.used).toBe(false);
    await browser.pause(4_000);
    expect(ran()).toBe("hook,server");
    const before = await session();
    await click("project-brings-on");
    await opened(before);
    expect(await brings()).toMatchObject({ used: true, ask: false });
  });
});
