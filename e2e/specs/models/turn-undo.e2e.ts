// "Undo this turn's changes", in the real app with a real model: a turn that
// made one file and changed another is put back, and nothing else in the
// folder is touched. Needs the projects helper.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b node e2e/run.mjs models --spec <this file>
import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { ask, invoke, lastReply, resetAiModels, shot, waitForChat } from "./_helpers";

const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/undo-${Date.now().toString(36)}`);
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const at = (name: string) => resolve(FOLDER, name);
const read = (name: string) => readFileSync(at(name), "utf8");
const BEFORE = "apples\npears\nplums\n";

/** The helper from 0.5.3 on: an undo there looks at the file first. */
const helperKnowsFolders = () => {
  try {
    return execFileSync(HELPER, ["permissions", "--folder", FOLDER, "list"], { env: { ...process.env, YOUR_OWN_AI_BUILD_HOME: resolve(FOLDER, "../undo-helper-home") } }).toString().includes('"brings"');
  } catch {
    return false;
  }
};

describe("a turn's file changes are put back", () => {
  let ready = false;

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    ready = !!process.env.YOAI_E2E_LONG && (await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false));
    if (!ready) return;
    mkdirSync(FOLDER, { recursive: true });
    execFileSync("git", ["init", "-q", FOLDER]);
    writeFileSync(at("fruit.txt"), BEFORE);
    writeFileSync(at("mine.txt"), "my own note\n");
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

  it("removes the file it made and restores the one it changed", async function () {
    if (!ready) this.skip();
    this.timeout(1_000_000);
    await ask("Do two things in this folder. First create a file named list.txt with the one line: bread. Then change the file fruit.txt so that the word pears becomes cherries.");
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 900_000, interval: 1_500, timeoutMsg: "the turn never finished" });
    if (!existsSync(at("list.txt"))) throw new Error("the model made no list.txt");
    if (!read("fruit.txt").includes("cherries")) throw new Error(`the model did not change fruit.txt: ${JSON.stringify(read("fruit.txt"))}`);
    writeFileSync(at("mine.txt"), "my own note, written after the turn\n");
    const undo = await $('[data-testid="turn-undo"]');
    await undo.waitForClickable({ timeout: 30_000, timeoutMsg: "Undo never became clickable" });
    await shot("turn-changes");
    await undo.click();
    await browser.waitUntil(async () => !existsSync(at("list.txt")) && read("fruit.txt") === BEFORE, {
      timeout: 30_000,
      timeoutMsg: `not put back: list.txt ${existsSync(at("list.txt")) ? "is still there" : "is gone"}`,
    });
    await (await $('[data-testid="turn-undone"]')).waitForDisplayed({ timeout: 15_000 });
    await shot("turn-undone");
    expect(await browser.execute(() => document.body.innerText)).toMatch(/Undone: \d+ changes? from this turn put back/);
    expect(read("mine.txt")).toBe("my own note, written after the turn\n");
    // The project's changes list both, and say they were undone.
    const listed = async () => (await invoke<{ path: string; state: string }[]>("project_changes", { folder: FOLDER })).map((f) => `${f.path} ${f.state}`).sort().join();
    await browser.waitUntil(async () => (await listed()) === "fruit.txt undone,list.txt undone", { timeout: 20_000, timeoutMsg: `the project's changes do not say undone: ${await listed()}` });
  });

  it("leaves a file alone that the person changed since, and says so", async function () {
    const newer = ready && helperKnowsFolders();
    if (!newer) this.skip();
    this.timeout(1_000_000);
    // The same change again: the session was told it was undone, so it is not "already done".
    await ask("Do two things in this folder. First create a file named shop.txt with the one line: milk. Then change the file fruit.txt so that the word pears becomes cherries.");
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 900_000, interval: 1_500, timeoutMsg: "the turn never finished" });
    if (!existsSync(at("shop.txt")) || !read("fruit.txt").includes("cherries")) throw new Error(`the model did not do both: shop.txt ${existsSync(at("shop.txt"))}, fruit.txt ${JSON.stringify(read("fruit.txt"))}`);
    const mine = `${read("fruit.txt")}figs, from me\n`;
    writeFileSync(at("fruit.txt"), mine);
    const undo = await $('[data-testid="turn-undo"]');
    await undo.waitForClickable({ timeout: 30_000 });
    await undo.click();
    await browser.waitUntil(async () => !existsSync(at("shop.txt")), { timeout: 30_000, timeoutMsg: "the new file is still there" });
    await browser.waitUntil(async () => (await browser.execute(() => document.body.innerText)).includes("Left alone, because you changed it since: fruit.txt."), { timeout: 15_000, timeoutMsg: "it does not say what was left alone" });
    await shot("turn-undone-left-alone");
    expect(read("fruit.txt")).toBe(mine);
  });
});
