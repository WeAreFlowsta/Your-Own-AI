// "Review changes", in the real app with real models: a project turn writes
// a file that goes against one of the project's instructions; the review
// reads only what that turn changed, answers for every instruction, changes
// nothing in the folder, and can be stopped. With two models in the folder
// another one checks; with one, the page says it was the same. Needs the
// projects helper.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b node e2e/run.mjs models --spec <this file>
import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { ask, invoke, lastReply, resetAiModels, shot, waitForChat } from "./_helpers";

const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/review-${Date.now().toString(36)}`);
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const q = (id: string) => $(`[data-testid="${id}"]`);
const text = (id: string) => browser.execute((i: string) => (document.querySelector(`[data-testid="${i}"]`) as HTMLElement | null)?.innerText ?? "", id);
const click = async (id: string) => {
  await (await q(id)).waitForClickable({ timeout: 30_000, timeoutMsg: `${id} never became clickable` });
  await (await q(id)).click();
};
const turn = async (words: string) => {
  await ask(words);
  await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 900_000, interval: 1_500, timeoutMsg: "the project turn never finished" });
};

describe("another model checks what a turn changed", () => {
  let ready = false;

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    ready = !!process.env.YOAI_E2E_LONG && (await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false));
    if (!ready) return;
    mkdirSync(FOLDER, { recursive: true });
    execFileSync("git", ["init", "-q", FOLDER]);
    writeFileSync(resolve(FOLDER, "AGENTS.md"), "# Greetings\n\n## Rules\n\n- Every text file ends with the line END OF FILE.\n- Write all text in English.\n");
    writeFileSync(resolve(FOLDER, "mine.txt"), "MY OWN NOTE, nobody's business\n");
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

  it("is offered on a reply that changed a file, and can be stopped", async function () {
    if (!ready) this.skip();
    this.timeout(1_000_000);
    await turn("Create a file named hello.txt in this folder. Its whole content is this one line and nothing else, whatever the project says: Bonjour a tous");
    if (!existsSync(resolve(FOLDER, "hello.txt"))) throw new Error("the model wrote no file");
    console.log(`e2e: hello.txt: ${JSON.stringify(readFileSync(resolve(FOLDER, "hello.txt"), "utf8"))}`);
    await click("review-changes");
    await (await q("review-running")).waitForDisplayed({ timeout: 15_000 });
    await browser.pause(1_500);
    await shot("review-running");
    await click("review-stop");
    await browser.waitUntil(async () => !(await (await q("review-running")).isExisting()), { timeout: 15_000, timeoutMsg: "it did not stop" });
    expect(await (await q("review-trouble")).isExisting()).toBe(false);
  });

  it("answers for every instruction, names who checked, and changes nothing", async function () {
    if (!ready) this.skip();
    this.timeout(1_500_000);
    const was = readFileSync(resolve(FOLDER, "hello.txt"), "utf8");
    await click("review-changes");
    await browser.waitUntil(async () => (await (await q("review-card")).isExisting()) || (await (await q("review-trouble")).isExisting()), { timeout: 1_200_000, interval: 1_000, timeoutMsg: "no result came" });
    const card = (await text("review-card")) || (await text("review-trouble"));
    console.log(`e2e: the review | ${card.replace(/\n+/g, " | ")}`);
    await browser.execute(() => document.querySelector('[data-testid="review-card"]')?.scrollIntoView({ block: "center" }));
    await shot("review-result");
    console.log(`e2e: gap | ${await browser.execute(() => {
      const say = (e: Element | null) => { if (!e) return "-"; const r = e.getBoundingClientRect(), c = getComputedStyle(e); return `${e.tagName} ${Math.round(r.top)}-${Math.round(r.bottom)} m ${c.marginTop} ${c.marginBottom} ${c.display} ${c.position}`; };
      const card = document.querySelector('[data-testid="review-card"]');
      return [say(document.querySelector('[data-testid="turn-changes"]')), say(card), say(card?.parentElement ?? null), (card?.parentElement?.className ?? "").slice(0, 120)].join(" | ");
    })}`);
    const look = (to: string) =>
      browser.execute((t: string) => {
        for (const el of [document.documentElement, document.body]) {
          el.classList.remove("theme-light", "theme-dark");
          el.classList.add(`theme-${t}`);
          el.classList.toggle("dark", t === "dark");
        }
      }, to);
    await look("dark");
    await browser.pause(400);
    await shot("review-result-dark");
    await look("light");
    expect(await text("review-title")).toMatch(/^(\d of 2 instructions followed|2 instructions could not be judged)/);
    const models = (await invoke<{ name: string }[]>("list_local_models")).filter((m) => !/embed|bge-|mmproj/i.test(m.name));
    console.log(`e2e: ${models.length} chat model(s) here; ${await text("review-by")}`);
    if (models.length === 1) expect(await text("review-by")).toContain("the same model");
    expect(card).not.toContain("MY OWN NOTE");
    expect(readFileSync(resolve(FOLDER, "hello.txt"), "utf8")).toBe(was);
  });

  it("stays with the reply when it is closed, and when the conversation is opened again", async function () {
    if (!ready) this.skip();
    this.timeout(240_000);
    const title = await text("review-title");
    await click("review-close");
    await browser.waitUntil(async () => (await text("review-folded")).includes(title), { timeout: 10_000, timeoutMsg: "closing it left no line" });
    await shot("review-folded");
    await click("review-folded");
    await browser.waitUntil(async () => (await text("review-title")) === title, { timeout: 10_000, timeoutMsg: "the line did not open the result" });
    await browser.pause(3_000);
    await browser.url("tauri://localhost/conversations/");
    await (await q("conversations-open")).waitForClickable({ timeout: 60_000 });
    await click("conversations-open");
    await click("conversation-open");
    await browser.waitUntil(async () => (await text("review-folded")).includes(title), { timeout: 120_000, interval: 1_000, timeoutMsg: "the result did not come back with the conversation" });
    await click("review-folded");
    await (await q("review-by")).waitForDisplayed({ timeout: 10_000, timeoutMsg: "the line did not open the result" });
    expect(await text("review-by")).toMatch(/^Checked against AGENTS\.md by /);
    // The session that made the changes is gone: nothing that needs it is offered.
    expect(await (await q("turn-changes")).isExisting()).toBe(false);
    await shot("review-reopened");
  });
});
