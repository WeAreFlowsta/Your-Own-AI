// "Draft it for me", in the real app with a real model: the person's AI
// writes a first version of a project's instructions from what is in the
// folder; nothing is in the folder before Save, stopping leaves nothing,
// and what is saved is what was shown. Also what Project settings says of
// the best model. Needs a model, not the projects helper.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, resetAiModels, shot, waitForChat } from "./_helpers";

const LEAF = `bird-list-${Date.now().toString(36)}`;
const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/for-draft/${LEAF}`);
const FILE = resolve(FOLDER, "AGENTS.md");

const q = (id: string) => $(`[data-testid="${id}"]`);
const text = (id: string) => browser.execute((i: string) => (document.querySelector(`[data-testid="${i}"]`) as HTMLElement | null)?.innerText ?? "", id);
const click = async (id: string) => {
  await (await q(id)).waitForClickable({ timeout: 15_000, timeoutMsg: `${id} never became clickable` });
  await (await q(id)).click();
};
const open = async (page: string) => {
  await browser.execute((f: string) => sessionStorage.setItem("project-page-folder", f), FOLDER);
  await browser.url(`tauri://localhost/${page}/`);
};

describe("a first version of a project's instructions", () => {
  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    mkdirSync(resolve(FOLDER, "src"), { recursive: true });
    execFileSync("git", ["init", "-q", FOLDER]);
    writeFileSync(resolve(FOLDER, "README.md"), "# Bird list\n\nA small page where a bird club keeps the birds its members have seen. It must work on old phones. Written in TypeScript. Dates are written day first.\n");
    writeFileSync(resolve(FOLDER, "package.json"), JSON.stringify({ name: "bird-list", scripts: { check: "tsc --noEmit", build: "vite build" }, devDependencies: { typescript: "5", vite: "7" } }, null, 2));
    writeFileSync(resolve(FOLDER, "src/birds.ts"), "export const birds: string[] = [];\n");
    const loaded = await invoke<string | null>("get_current_model");
    await browser.execute(async (file: string | null) => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { model?: string | null }[];
      for (const x of ais) x.model = file;
      await store.set("custom-ais", ais);
      await store.save();
    }, loaded);
  });

  after(async () => {
    await resetAiModels();
  });

  it("says which model is best for the project", async function () {
    this.timeout(120_000);
    await open("project-settings");
    await (await q("project-row-model")).waitForExist({ timeout: 60_000, timeoutMsg: "no row about the best model" });
    await browser.waitUntil(() => browser.execute(() => !document.body.innerText.includes("Loading thumbnails")), { timeout: 30_000 });
    await browser.execute(() => document.querySelector('[data-testid="project-row-model"]')?.scrollIntoView({ block: "center" }));
    console.log(`e2e: best model | ${(await text("project-row-model")).replace(/\n+/g, " | ")}`);
    await shot("project-best-model");
  });

  it("stops when asked to, and leaves nothing", async function () {
    this.timeout(120_000);
    await open("project-instructions");
    await click("instructions-draft");
    await (await q("instructions-draft-stop")).waitForDisplayed({ timeout: 15_000 });
    await browser.pause(3_000);
    await shot("project-draft-writing");
    await click("instructions-draft-stop");
    await (await q("instructions-draft")).waitForClickable({ timeout: 15_000, timeoutMsg: "the two buttons did not come back" });
    await browser.pause(2_000);
    expect(await (await q("instructions-trouble")).isExisting()).toBe(false);
    expect(await (await q("instructions-is-draft")).isExisting()).toBe(false);
    expect(existsSync(FILE)).toBe(false);
  });

  it("shows a draft first, and saves what is shown", async function () {
    this.timeout(1_200_000);
    // Reached from Project settings, left while it is written, and come back to.
    await open("project-settings");
    await click("project-open-instructions");
    await click("instructions-draft");
    const began = Date.now();
    await (await q("instructions-draft-stop")).waitForDisplayed({ timeout: 15_000 });
    await click("page-back");
    await (await q("project-row-instructions")).waitForDisplayed({ timeout: 15_000 });
    await browser.pause(2_000);
    await click("project-open-instructions");
    await browser.waitUntil(async () => (await (await q("instructions-draft-stop")).isExisting()) || (await (await q("instructions-is-draft")).isExisting()), { timeout: 15_000, timeoutMsg: "leaving the page lost the draft" });
    await browser.waitUntil(async () => (await (await q("instructions-is-draft")).isExisting()) || (await (await q("instructions-trouble")).isExisting()), { timeout: 900_000, interval: 1_000, timeoutMsg: "no draft came" });
    console.log(`e2e: the draft took ${Math.round((Date.now() - began) / 1000)} s`);
    expect(await text("instructions-trouble")).toBe("");
    await shot("project-draft-shown");
    expect(existsSync(FILE)).toBe(false);
    const all = (await $$('[data-testid="instruction"]')).length;
    expect(all).toBeGreaterThan(1);
    // One taken out of the draft: still in no file.
    await browser.execute(() => (document.querySelector('[data-testid="instruction-delete"]') as HTMLElement).click());
    await (await q("instruction-deleted")).waitForExist({ timeout: 15_000 });
    expect(existsSync(FILE)).toBe(false);
    await browser.execute(() => document.querySelector('[data-testid="instructions-draft-save"]')?.scrollIntoView({ block: "center" }));
    await click("instructions-draft-save");
    await browser.waitUntil(() => existsSync(FILE), { timeout: 15_000, timeoutMsg: "nothing was written" });
    const wrote = readFileSync(FILE, "utf8");
    console.log(`e2e: the file:\n${wrote}`);
    expect(wrote).toContain(`# ${LEAF}`);
    expect(wrote).not.toMatch(/## [^\n]*\n\s*(## |$(?![\s\S]))/);
    expect(wrote).not.toMatch(/npm run (?!check\b|build\b)\w/);
    await browser.waitUntil(async () => !(await (await q("instructions-is-draft")).isExisting()), { timeout: 15_000 });
    expect((await $$('[data-testid="instruction"]')).length).toBe(all - 1);
    await shot("project-draft-saved");
  });
});
