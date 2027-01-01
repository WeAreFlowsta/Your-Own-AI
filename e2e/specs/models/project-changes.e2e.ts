// "What changed, and who did it", in the real app with a real model: one
// file edited and one made by a command are both listed with their AI, a
// change by hand afterward is told apart, and a file's page says what was
// asked and leads back to that place in the conversation. Needs the helper.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b node e2e/run.mjs models --spec <this file>
import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { ask, invoke, lastReply, resetAiModels, shot, waitForChat } from "./_helpers";

const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/changes-${Date.now().toString(36)}`);
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const at = (name: string) => resolve(FOLDER, name);
const BEFORE = "apples\npears\nplums\n";

const click = async (id: string) => {
  const b = await $(`[data-testid="${id}"]`);
  await b.waitForClickable({ timeout: 20_000, timeoutMsg: `${id} never became clickable` });
  await b.click();
};
const rows = () => browser.execute(() => [...document.querySelectorAll('[data-testid="changes-file"]')].map((r) => ({ path: r.getAttribute("data-path"), state: r.getAttribute("data-state"), text: (r as HTMLElement).innerText })));
const row = (path: string, state: string) => browser.waitUntil(async () => (await rows()).some((r) => r.path === path && r.state === state), {
  timeout: 60_000, timeoutMsg: `${path} was never listed as ${state}`,
});
const says = (id: string) => browser.execute((i: string) => (document.querySelector(`[data-testid="${i}"]`) as HTMLElement | null)?.innerText ?? null, id);

describe("what changed in a project, and who did it", () => {
  let ready = false;

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    ready = !!process.env.YOAI_E2E_LONG && (await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false));
    if (!ready) return;
    mkdirSync(FOLDER, { recursive: true });
    execFileSync("git", ["init", "-q", FOLDER]);
    writeFileSync(at("fruit.txt"), BEFORE);
    execFileSync("git", ["-C", FOLDER, "add", "-A"]);
    execFileSync("git", ["-C", FOLDER, "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", "the list"]);
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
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
    await browser.waitUntil(async () => {
      const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
      return s.running && !!s.sessionId;
    }, { timeout: 240_000, interval: 1_000, timeoutMsg: "the project session never came up" });
    await invoke("set_agent_permission_mode", { mode: "all" });
  });

  after(async () => {
    if (!ready) return;
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  it("lists an edited file and one a command made, with the AI that did it", async function () {
    if (!ready) this.skip();
    this.timeout(1_000_000);
    await ask("Do two things in this folder. First use your edit tool to change the file fruit.txt so that the word pears becomes cherries. Then run this command in the terminal: cp fruit.txt copied.txt");
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 900_000, interval: 1_500, timeoutMsg: "the turn never finished" });
    if (!readFileSync(at("fruit.txt"), "utf8").includes("cherries")) throw new Error("the model did not change fruit.txt");
    readFileSync(at("copied.txt"));
    await click("project-pill-name");
    await shot("project-menu-changes");
    await click("open-project-changes");
    await row("fruit.txt", "same");
    await row("copied.txt", "same");
    console.log(`e2e: changes | ${JSON.stringify(await rows())}`);
    expect((await rows()).length).toBe(2);
    expect((await rows())[0].text).toContain("Today,");
    // A command of the AI's names the file it made, so it is the AI's.
    expect((await rows()).filter((r) => /While .+ worked/.test(r.text)).length).toBe(0);
    await browser.waitUntil(async () => !(await $('[data-testid="changes-reading"]').isExisting()), { timeout: 120_000, timeoutMsg: "the records were never read to the end" });
    expect(await says("changes-trouble")).toBe(null);
    expect((await rows()).length).toBe(2);
    await shot("project-changes");
  });

  it("tells a change by hand apart from the AI's", async function () {
    if (!ready) this.skip();
    this.timeout(120_000);
    writeFileSync(at("fruit.txt"), "only figs\n");
    writeFileSync(at("mine.txt"), "made by hand between two turns\n");
    rmSync(at("copied.txt"));
    await click("page-back");
    // Not waitForChat: it closes the open project.
    await browser.waitUntil(async () => (await browser.execute(() => location.pathname)) === "/chat/", { timeout: 20_000, timeoutMsg: "Back did not lead to the chat" });
    await click("project-pill-name");
    await click("open-project-changes");
    await row("fruit.txt", "since");
    await row("copied.txt", "gone");
    await shot("project-changes-since");
  });

  it("says of one file what was asked and how it was done, and leads back to the conversation", async function () {
    if (!ready) this.skip();
    this.timeout(180_000);
    await (await $('[data-path="fruit.txt"] button')).click();
    await (await $('[data-testid="file-change-facts"]')).waitForDisplayed({ timeout: 20_000 });
    const facts = await says("file-change-facts");
    console.log(`e2e: one file | ${JSON.stringify(facts)}`);
    expect(await says("file-changes-state")).toMatch(/^This file was changed after .+ last worked on it\.$/);
    expect(await says("change-asked")).toContain("the word pears becomes cherries");
    expect(await says("change-what")).toMatch(/\+\d+ -\d+ lines/);
    expect(await says("change-model")).toContain(", offline");
    expect(await says("change-allowed")).toBeTruthy();
    await shot("file-changes");
    // The export says what goes in before it is saved.
    await click("change-export");
    await (await $('[data-testid="export-change"]')).waitForDisplayed({ timeout: 10_000 });
    expect(await says("export-change")).toContain("all 2 files of this change");
    await shot("file-changes-export");
    await click("export-change-cancel");
    const theme = (t: "dark" | "light") => browser.execute((t) => {
      for (const el of [document.documentElement, document.body]) {
        el.classList.remove("theme-light", "theme-dark");
        el.classList.add(`theme-${t}`);
        el.classList.toggle("dark", t === "dark");
      }
    }, t);
    await theme("dark");
    await browser.pause(400);
    await shot("file-changes-dark");
    await theme("light");
    await click("change-open-conversation");
    await browser.waitUntil(async () => ((await browser.execute(() => document.body.innerText)) as string).includes("cp fruit.txt copied.txt"), { timeout: 60_000, timeoutMsg: "the conversation did not open" });
  });
});
