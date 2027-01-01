// "Work on a copy", in the real app: with the switch on, a new project
// conversation works in a copy of the git project. The person's own files
// and git see nothing of it, the project's permission level counts in it,
// a conversation goes back to its own copy, and one that began before the
// switch stays in the project. Needs the Build helper (skipped otherwise).
import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { ask, invoke, lastReply, resetAiModels, shot, shotDark, waitForChat } from "./_helpers";

const LEAF = `fruit-list-${Date.now().toString(36)}`;
const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/for-copies/${LEAF}`);
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const BEFORE = "apples\npears\nplums\n";
const at = (name: string) => resolve(FOLDER, name);
const git = (...args: string[]) => execFileSync("git", ["-C", FOLDER, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args]).toString();

interface Status { running: boolean; sessionId: string | null; folder: string | null; copy: { id: string; folder: string } | null; permissionMode: string }
const status = () => invoke<Status>("build_agent_status");
const click = async (id: string) => {
  const b = await $(`[data-testid="${id}"]`);
  await b.waitForClickable({ timeout: 20_000, timeoutMsg: `${id} never became clickable` });
  await b.click();
};
const up = async (what: string, is: (s: Status) => boolean = () => true) => {
  let s = await status();
  await browser.waitUntil(async () => { s = await status(); return s.running && !!s.sessionId && is(s); }, {
    timeout: 240_000, interval: 1_000, timeoutMsg: `${what}: ${JSON.stringify(s)}`,
  });
  return s;
};
const turn = async (words: string) => {
  await ask(words);
  await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 900_000, interval: 1_500, timeoutMsg: "the turn never finished" });
};

describe("work on a copy", () => {
  let ready = false;
  let copy = { id: "", folder: "" };

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    ready = await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false);
    if (!ready) return;
    mkdirSync(FOLDER, { recursive: true });
    git("init", "-q");
    writeFileSync(at("fruit.txt"), "apples\npears\n");
    git("add", "-A");
    git("commit", "-qm", "the list");
    // Work of the person's own, not committed.
    writeFileSync(at("fruit.txt"), BEFORE);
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
    await invoke("set_project_level", { folder: FOLDER, level: "all" });
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await up("the project session never came up");
  });

  after(async () => {
    if (!ready) return;
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  it("is a switch in the project's settings, off until it is turned on", async function () {
    if (!ready) this.skip();
    this.timeout(120_000);
    await click("project-pill-name");
    await click("open-project-settings");
    const row = await $('[data-testid="project-row-copy"]');
    await row.waitForDisplayed({ timeout: 20_000, timeoutMsg: "no row for working on a copy" });
    expect(await (await $('[data-testid="project-copy-switch"]')).getAttribute("aria-checked")).toBe("false");
    await click("project-copy-switch");
    await browser.waitUntil(async () => {
      const s = await invoke<{ choices: { copy?: { on: boolean } } }>("project_setup", { folder: FOLDER, fresh: false });
      return s.choices.copy?.on === true;
    }, { timeout: 30_000, timeoutMsg: "the choice was not kept" });
    await row.scrollIntoView();
    await shot("project-copy-switch");
    await click("page-back");
    // Nothing is copied by turning it on.
    expect((await up("the session did not stay")).copy).toBe(null);
  });

  it("works in a copy from the first message on, and the person's own files and git see nothing", async function () {
    if (!ready) this.skip();
    this.timeout(1_000_000);
    const before = { status: git("status", "--porcelain"), log: git("log", "--all", "--oneline"), branches: git("branch", "-a") };
    await turn("Change the file fruit.txt in this folder so that the word pears becomes cherries. Use your tool to edit the file.");
    const s = await up("no session in a copy", (x) => !!x.copy);
    copy = s.copy!;
    expect(s.folder).toBe(FOLDER);
    expect(s.permissionMode).toBe("all");
    const there = resolve(copy.folder, "fruit.txt");
    const now = readFileSync(there, "utf8");
    console.log(`e2e: copy | in the copy: ${JSON.stringify(now)}`);
    if (!now.includes("cherries")) throw new Error(`the model did not change the file in the copy: ${JSON.stringify(now)}`);
    expect(now).toContain("plums");
    expect(readFileSync(at("fruit.txt"), "utf8")).toBe(BEFORE);
    expect({ status: git("status", "--porcelain"), log: git("log", "--all", "--oneline"), branches: git("branch", "-a") }).toEqual(before);
    await shot("project-copy-first-turn");
  });

  const says = (id: string) => browser.execute((i: string) => (document.querySelector(`[data-testid="${i}"]`) as HTMLElement | null)?.innerText ?? null, id);
  const stage = (is: string) => browser.waitUntil(async () => (await browser.execute(() => document.querySelector('[data-testid="copy-card"]')?.getAttribute("data-stage"))) === is, {
    timeout: 20_000, timeoutMsg: `the card never came to "${is}"`,
  });

  it("brings the changes in with one press, and puts them back with another", async function () {
    if (!ready) this.skip();
    this.timeout(120_000);
    await stage("waiting");
    expect(await says("copy-says")).toBe("1 file changed here. Your own file is as it was.");
    expect(await says("copy-file")).toContain("fruit.txt");
    await shot("project-copy-card");
    await shotDark("project-copy-card-dark");
    const made = readFileSync(resolve(copy.folder, "fruit.txt"), "utf8");
    await click("copy-bring-in");
    await browser.waitUntil(async () => readFileSync(at("fruit.txt"), "utf8") === made, { timeout: 20_000, timeoutMsg: "the change was not brought in" });
    await browser.waitUntil(async () => (await says("copy-line"))?.includes("1 file brought into your project."), { timeout: 20_000, timeoutMsg: "nothing said it was brought in" });
    expect(await (await $('[data-testid="copy-card"]')).isExisting()).toBe(false);
    // Nothing is committed for the person.
    expect(git("log", "--all", "--oneline").trim().split("\n").length).toBe(1);
    await shot("project-copy-brought");
    // The project's changes name it now that it is in the project.
    const listed = (path: string) => browser.waitUntil(async () => (await invoke<{ path: string; state: string; changes: { copy: boolean }[] }[]>("project_changes", { folder: FOLDER })).map((f) => `${f.path} ${f.state} ${f.changes[0].copy}`).join() === path, {
      timeout: 20_000, timeoutMsg: `the project's changes were not ${path || "empty"}`,
    });
    await listed("fruit.txt same true");
    expect(await (await $('[data-testid="copy-quiet"]')).isExisting()).toBe(false);
    await click("copy-undo");
    await browser.waitUntil(async () => readFileSync(at("fruit.txt"), "utf8") === BEFORE, { timeout: 20_000, timeoutMsg: "the project's file was not put back" });
    await stage("waiting");
    await listed("");
  });

  it("writes nothing when the person changed the same place, and says which file", async function () {
    if (!ready) this.skip();
    this.timeout(120_000);
    const mine = BEFORE.replace("pears", "green pears");
    writeFileSync(at("fruit.txt"), mine);
    await click("copy-bring-in");
    await stage("both");
    expect(await says("copy-card")).toContain("You changed one of these files too");
    expect(await says("copy-file")).toContain("Changed in both");
    expect(readFileSync(at("fruit.txt"), "utf8")).toBe(mine);
    await shot("project-copy-both");
    await shotDark("project-copy-both-dark");
    await click("copy-not-now");
    await stage("waiting");
    expect(readFileSync(at("fruit.txt"), "utf8")).toBe(mine);
  });

  it("starts a new conversation in the project, and goes back into the copy with the old one", async function () {
    if (!ready) this.skip();
    this.timeout(600_000);
    // The conversation is in the list once its record has been read into the text cache.
    await browser.waitUntil(async () => ((await invoke<{ conversationCount: number }>("project_overview", { folder: FOLDER }).catch(() => null))?.conversationCount ?? 0) > 0, {
      timeout: 300_000, interval: 3_000, timeoutMsg: "the conversation never showed in the project's overview",
    });
    await click("new-chat");
    await up("the new conversation is still in the copy", (x) => !x.copy);
    expect(existsSync(copy.folder)).toBe(true);
    await click("project-pill-name");
    await click("project-menu-conversation");
    const back = await up("the old conversation did not go back into its copy", (x) => !!x.copy);
    expect(back.copy!.id).toBe(copy.id);
  });

  it("discards the copy after asking, and leaves the project as it was", async function () {
    if (!ready) this.skip();
    this.timeout(300_000);
    const mine = readFileSync(at("fruit.txt"), "utf8");
    await stage("waiting");
    await click("copy-discard");
    const panel = await $('[data-testid="copy-discard-confirm"]');
    await panel.waitForDisplayed({ timeout: 15_000 });
    await shot("project-copy-discard");
    await browser.execute(() => {
      const all = [...document.querySelectorAll('[data-testid="copy-discard-confirm"] button')] as HTMLElement[];
      all.find((b) => b.innerText.trim() === "Discard")!.click();
    });
    await up("the session did not come back after discarding", (x) => !x.copy);
    expect(existsSync(copy.folder)).toBe(false);
    expect(readFileSync(at("fruit.txt"), "utf8")).toBe(mine);
    expect(git("worktree", "list").trim().split("\n").length).toBe(1);
    expect(git("for-each-ref", "refs/your-own-ai").trim()).toBe("");
    await (await $('[data-testid="copy-card"]')).waitForExist({ reverse: true, timeout: 15_000 });
  });

  it("runs the project's own check in the copy, and lists a copy that was left", async function () {
    if (!ready) this.skip();
    this.timeout(1_200_000);
    const { id: project } = await invoke<{ id: string }>("project_setup", { folder: FOLDER, fresh: false });
    await invoke("set_project_choice", { project, choice: "check", value: { on: true, command: "echo checked >> checked.txt" } });
    await click("new-chat");
    await up("the project did not open again");
    await turn("Create a file named hello.txt in this folder with the one word: hi");
    const s = await up("no session in a copy", (x) => !!x.copy);
    expect(s.copy!.id).not.toBe(copy.id);
    copy = s.copy!;
    const there = (n: string) => existsSync(resolve(copy.folder, n));
    // A small model can do something else the first time.
    if (!there("hello.txt")) await turn("That is not what I asked for. Write a file named hello.txt in this folder. Its only content is the word: hi");
    if (!there("hello.txt")) throw new Error("the model did not write the file in the copy");
    expect(there("checked.txt")).toBe(true);
    expect(existsSync(at("hello.txt"))).toBe(false);
    expect(existsSync(at("checked.txt"))).toBe(false);
    await click("new-chat");
    await up("the new conversation is still in the copy", (x) => !x.copy);
    await click("project-pill-name");
    await click("open-project-settings");
    const left = await $('[data-testid="project-copy-left"]');
    await left.waitForDisplayed({ timeout: 20_000, timeoutMsg: "the copy that was left is not listed" });
    expect(await left.getText()).toContain("2 files");
    await left.scrollIntoView();
    await shot("project-copy-left");
    await shotDark("project-copy-left-dark");
    await click("project-copy-open");
    expect((await up("the conversation did not go back into its copy", (x) => !!x.copy)).copy!.id).toBe(copy.id);
    await stage("waiting");
  });
});
