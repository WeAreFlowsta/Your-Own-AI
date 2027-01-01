// The project in the header. Its name alone stands there (the path, long
// and shown twice before, is in the menu); the menu is the project at a
// glance: name, where it is, what it is doing, the way back into its
// recent conversations, the door to its memory, and Close. What is set
// while working (permissions) is under the composer and not repeated.
// With no project open, the recent ones are listed by name with where
// they are beneath, and one button chooses another folder. Needs the
// Build helper on this machine (skipped otherwise) and a model.
import { homedir } from "node:os";
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, invokeLong, waitForChat, ask, lastReply, resetAiModels, shot } from "./_helpers";

const RUN = Date.now().toString(36);
const LEAF = `harbor-notes-${RUN}`;
const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/a-long-way-down/for-the-menu/${LEAF}`);
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const QUESTION = "Without using any tools, reply with the one word: ready";

type Overview = { id: string; conversations: { hash: string; title: string | null; aiName: string }[]; conversationCount: number; keptCount: number };

const press = (testid: string) =>
  browser.execute((id: string) => (document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null)?.click(), testid);
const text = (testid: string) =>
  browser.execute((id: string) => (document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null)?.innerText ?? null, testid);
const exists = (sel: string) => browser.execute((s: string) => !!document.querySelector(s), sel);
const sessionUp = async () => {
  const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
  return s.running && !!s.sessionId;
};
/** A small model may ask to run something: declined, as a person who wants the answer would. */
const untilDone = async (timeout: number) => {
  await browser.waitUntil(async () => {
    const deny = await $('[data-testid="permission-deny"]');
    if (await deny.isExisting().catch(() => false)) await deny.click().catch(() => {});
    return (await lastReply())?.state === "done";
  }, { timeout, interval: 1500, timeoutMsg: "the project turn never finished" });
};
const openMenu = async () => {
  if (!(await exists('[data-testid="project-menu"]'))) await (await $('[data-testid="project-pill"]')).click();
  await (await $('[data-testid="project-menu"]')).waitForDisplayed({ timeout: 10_000, timeoutMsg: "the project's menu never opened" });
};
const closeMenu = async () => {
  if (await exists('[data-testid="project-menu"]')) await (await $('[data-testid="project-pill-name"]')).click();
  await browser.waitUntil(async () => !(await exists('[data-testid="project-menu"]')), { timeout: 10_000, timeoutMsg: "the project's menu never closed" });
};

describe("the project in the header and its menu", () => {
  let haveHelper = false;

  before(async function () {
    this.timeout(900_000);
    await waitForChat();
    haveHelper = await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false);
    if (!haveHelper) return;
    mkdirSync(FOLDER, { recursive: true });
    // A project of its own: else it is part of this repo, and so is the helper's folder in the test's home.
    execFileSync("git", ["init", "-q", FOLDER]);
    writeFileSync(resolve(FOLDER, "README.md"), "# Harbor notes\n\nThe ferry leaves the harbor at dawn.\n");
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
    const loaded = await invoke<string | null>("get_current_model");
    await browser.execute(async (file: string) => {
      const t = (window as any).__TAURI__;
      const path = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
      const store = await t.store.load(path);
      const ais = ((await store.get("custom-ais")) || []) as { model?: string }[];
      for (const x of ais) x.model = file;
      await store.set("custom-ais", ais);
      await store.save();
    }, loaded);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
  });

  after(async () => {
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  it("shows the project's name in the header, not its path, and nothing to close it by accident", async function () {
    if (!haveHelper) this.skip();
    this.timeout(300_000);
    // Before any project: the button that starts one, named for what it
    // starts, and (only until a first project exists) what a project is.
    await (await $('[data-testid="projects-button"]')).waitForDisplayed({ timeout: 30_000 });
    await press("projects-button");
    await (await $('[data-testid="projects-menu"]')).waitForDisplayed({ timeout: 10_000 });
    expect(((await text("choose-project-folder")) ?? "").trim()).toBe("New project");
    const none = !(await exists('[data-testid="recent-project"]'));
    console.log(`e2e: project menu | before any project: ${none ? "no recent projects" : "recent projects listed"}`);
    expect(await exists('[data-testid="projects-what"]')).toBe(none);
    if (none) expect(await text("projects-what")).toBe("A project is a folder your AI works in with you.");
    await shot("project-menu-0-before");
    await press("projects-button");
    await browser.waitUntil(async () => !(await exists('[data-testid="projects-menu"]')), { timeout: 10_000, timeoutMsg: "the projects menu never closed" });

    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(sessionUp, { timeout: 120_000, timeoutMsg: "the project session never came up" });
    await (await $('[data-testid="project-pill"]')).waitForDisplayed({ timeout: 30_000 });
    expect(await text("project-pill-name")).toBe(LEAF);
    const pill = (await text("project-pill")) ?? "";
    expect(pill).not.toContain("/");
    expect(pill).not.toContain("a-long-way-down");
    // No button inside the name: Close is in the menu.
    expect(await exists('[data-testid="project-pill"] > button')).toBe(false);
    await shot("project-menu-1-name");
  });

  it("offers once to write the instructions a new project does not have", async function () {
    if (!haveHelper) this.skip();
    this.timeout(240_000);
    await (await $('[data-testid="project-first-time"]')).waitForDisplayed({ timeout: 15_000, timeoutMsg: "no line about the missing instructions" });
    await shot("project-first-time");
    await (await $('[data-testid="project-first-time-not-now"]')).click();
    await browser.waitUntil(async () => !(await exists('[data-testid="project-first-time"]')), { timeout: 5_000, timeoutMsg: "Not now left the line there" });
    // It was answered: not there again when the page is made anew.
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(sessionUp, { timeout: 120_000, timeoutMsg: "the project session never came up again" });
    await (await $('[data-testid="project-pill"]')).waitForDisplayed({ timeout: 30_000 });
    await browser.pause(2_000);
    expect(await exists('[data-testid="project-first-time"]')).toBe(false);
  });

  it("opens to the project at a glance: name, where it is, what it is doing, and no permissions", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_200_000);
    await invoke("stop_utility_server").catch(() => {});
    await ask(QUESTION);
    await untilDone(900_000);
    await openMenu();
    expect(await text("project-menu-name")).toBe(LEAF);
    const path = ((await text("project-menu-path")) ?? "").replace(/‎/g, "");
    expect(path).toContain(`a-long-way-down/for-the-menu/${LEAF}`);
    expect(await text("project-menu-status")).toBe("Ready");
    const all = (await text("project-menu")) ?? "";
    expect(all).toContain("Open folder");
    expect(all).toContain("Memory");
    expect(all).toContain("Changes");
    expect(all).toContain("Close project");
    expect(all).not.toContain("Permissions");
    expect(all).not.toContain("Everything");
    // The folder button opens only a folder: a file is turned away, nothing is run.
    const refused = await invokeLong("open_project_folder", { folder: resolve(FOLDER, "README.md") }).then(() => "", (e) => String(e?.message ?? e));
    expect(refused).toContain("not on this computer");
    await closeMenu();
  });

  it("lists the project's conversations from what this computer holds, at once, and leads back into one", async function () {
    if (!haveHelper) this.skip();
    this.timeout(600_000);
    // The conversation is in the list once its record has been read into the text cache.
    let seen: Overview | null = null;
    let took = 0;
    await browser.waitUntil(async () => {
      // Timed inside the page: the call itself, not the test's own waiting.
      const r = await browser.execute(async (folder: string) => {
        const started = performance.now();
        const v = await (window as any).__TAURI__.core.invoke("project_overview", { folder }).catch(() => null);
        return { v, ms: Math.round(performance.now() - started) };
      }, FOLDER);
      seen = r.v as Overview | null;
      took = r.ms;
      return !!seen && seen.conversationCount > 0;
    }, { timeout: 300_000, interval: 3000, timeoutMsg: `the project's conversation never showed in its overview: ${JSON.stringify(seen)}` });
    console.log(`e2e: project menu | overview read in ${took} ms: ${JSON.stringify(seen)}`);
    expect(took).toBeLessThan(500);
    expect(seen!.id.length).toBeGreaterThan(0);

    await openMenu();
    await (await $('[data-testid="project-menu-conversation"]')).waitForDisplayed({ timeout: 20_000, timeoutMsg: "no conversation row in the menu" });
    const rows = (await text("project-menu-conversations")) ?? "";
    expect(rows).toContain("Recent conversations");
    // Each row: its title, then the AI it was held with and when.
    const row = (await text("project-menu-conversation")) ?? "";
    expect(row).toContain("ready");
    expect(row).toContain(seen!.conversations[0].aiName);
    expect(row).toMatch(/now|min ago/);
    // The AI's own face (or its initial) stands at the start of the row.
    expect(await exists('[data-testid="project-menu-conversation"] > img, [data-testid="project-menu-conversation"] > span.rounded-full')).toBe(true);
    // Close and Project memory are buttons at the foot, each the size of a real action.
    const foot = await browser.execute(() => {
      const r = (id: string) => (document.querySelector(`[data-testid="${id}"]`) as HTMLElement).getBoundingClientRect();
      const menu = r("project-menu");
      return { close: r("project-close").height, memory: r("open-project-memory").height, closeLeftOfMemory: r("project-close").right <= r("open-project-memory").left, width: menu.width, inside: r("project-menu").right <= window.innerWidth + 1 && menu.left >= -1 };
    });
    console.log(`e2e: project menu | the foot: ${JSON.stringify(foot)}`);
    expect(foot.close).toBeGreaterThanOrEqual(32);
    expect(foot.memory).toBeGreaterThanOrEqual(32);
    expect(foot.closeLeftOfMemory).toBe(true);
    expect(foot.inside).toBe(true);
    await shot("project-menu-2-open");

    // From another page, the row leads back into the conversation in chat.
    await closeMenu();
    await browser.url("tauri://localhost/settings/");
    await (await $('[data-testid="project-pill"]')).waitForDisplayed({ timeout: 30_000 });
    await openMenu();
    await (await $('[data-testid="project-menu-conversation"]')).waitForDisplayed({ timeout: 20_000 });
    await press("project-menu-conversation");
    await browser.waitUntil(async () => (await browser.getUrl()).includes("/chat"), { timeout: 20_000, timeoutMsg: "the row did not lead to chat" });
    await browser.waitUntil(async () => browser.execute((q: string) => [...document.querySelectorAll('[data-testid="chat-message"][data-role="user"]')].some((m) => (m as HTMLElement).innerText.includes(q)), QUESTION), { timeout: 120_000, timeoutMsg: "the conversation was not opened in chat" });

    // And from chat itself, after a new conversation was begun.
    await press("new-chat");
    await browser.waitUntil(async () => browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length === 0), { timeout: 30_000, timeoutMsg: "a new conversation did not begin" });
    await openMenu();
    await (await $('[data-testid="project-menu-conversation"]')).waitForDisplayed({ timeout: 20_000 });
    await press("project-menu-conversation");
    await browser.waitUntil(async () => browser.execute((q: string) => [...document.querySelectorAll('[data-testid="chat-message"][data-role="user"]')].some((m) => (m as HTMLElement).innerText.includes(q)), QUESTION), { timeout: 120_000, timeoutMsg: "the conversation was not opened from chat's own menu" });
    expect(await exists('[data-testid="project-menu"]')).toBe(false);
  });

  it("closes the project from its menu, and lists it by name among the recent ones", async function () {
    if (!haveHelper) this.skip();
    this.timeout(600_000);
    await browser.waitUntil(sessionUp, { timeout: 180_000, timeoutMsg: "the project was not open before closing it" });
    await openMenu();
    await press("project-close");
    await browser.waitUntil(async () => !(await exists('[data-testid="project-pill"]')), { timeout: 60_000, timeoutMsg: "the project did not close" });

    await (await $('[data-testid="projects-button"]')).waitForDisplayed({ timeout: 20_000 });
    await press("projects-button");
    await (await $('[data-testid="projects-menu"]')).waitForDisplayed({ timeout: 10_000 });
    await (await $('[data-testid="recent-project"]')).waitForDisplayed({ timeout: 20_000, timeoutMsg: "no recent project listed" });
    const first = ((await text("recent-project")) ?? "").replace(/‎/g, "");
    const lines = first.split("\n").map((l) => l.trim()).filter(Boolean);
    expect(lines[0]).toBe(LEAF);
    expect(lines[1]).toContain(`for-the-menu/${LEAF}`);
    expect(((await text("choose-project-folder")) ?? "").trim()).toBe("New project");
    // The button stands first, the recent ones under it; with a recent project there, no line of explanation.
    const order = await browser.execute(() => {
      const top = (id: string) => (document.querySelector(`[data-testid="${id}"]`) as HTMLElement).getBoundingClientRect().top;
      return top("choose-project-folder") < top("recent-projects");
    });
    expect(order).toBe(true);
    expect(await exists('[data-testid="projects-what"]')).toBe(false);
    await shot("project-menu-3-recent");

    // A recent project opens again from its row.
    await press("recent-project");
    await browser.waitUntil(sessionUp, { timeout: 180_000, timeoutMsg: "the recent project did not open again" });
    await (await $('[data-testid="project-pill"]')).waitForDisplayed({ timeout: 30_000 });
    expect(await text("project-pill-name")).toBe(LEAF);
  });
});
