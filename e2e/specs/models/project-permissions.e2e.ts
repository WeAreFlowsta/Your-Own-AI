// What a person allowed for good in a project, and what they always want to
// be asked about, in the real app with the real projects helper:
// - a permission given by a version before 0.9.9 still holds, in a copy of the
//   project too;
// - it is listed in Project settings, and "Ask again" makes the open session
//   ask again;
// - a command on "Always ask me before" asks even with Everything on, the
//   card says so, and "Stop asking about this" takes it off again;
// - the card says what will happen in plain words, with the exact command, and
//   its next time is "Ask me again" or "Always allow ..".
// Needs the Build helper on this machine (skipped otherwise) and a model.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b node e2e/run.mjs models --spec <this file>
import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { askToRun, invoke, lastReply, resetAiModels, shot, waitForChat } from "./_helpers";

const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/project-permissions-${Date.now().toString(36)}`);
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
// It counts its own runs, so that it ran is read from the folder and an
// answer from memory is no answer.
const COMMAND = "node tick.cjs";
const ANEW = "It prints a new number every time, so run it again now";
const ticks = (at = FOLDER) => (existsSync(resolve(at, "ticks.txt")) ? Number(readFileSync(resolve(at, "ticks.txt"), "utf8")) : 0);

const q = (id: string) => $(`[data-testid="${id}"]`);
const click = async (id: string) => {
  await (await q(id)).waitForClickable({ timeout: 15_000, timeoutMsg: `${id} never became clickable` });
  await (await q(id)).click();
};
const cards = () => browser.execute(() => document.querySelectorAll("[data-agent-permission-card]").length);
/** The card shows once it knows what the disk says about the places named. */
const cardText = async () => {
  const text = () => browser.execute(() => (document.querySelector("[data-agent-permission-card]") as HTMLElement | null)?.innerText ?? "");
  await browser.waitUntil(async () => !!(await text()).trim(), { timeout: 10_000, timeoutMsg: "the card never showed its words" });
  return text();
};
/** To the turn's end. An AI that runs the command once more is asked about
 *  again, which is right: that is allowed too. */
const finished = (why: string) => browser.waitUntil(async () => {
  const allow = await q("permission-allow");
  if (await allow.isExisting().catch(() => false)) await allow.click().catch(() => {});
  return (await lastReply())?.state === "done";
}, { timeout: 420_000, interval: 1_000, timeoutMsg: why });
interface Allowed { supported: boolean; allowed: { kind: string; value: string }[]; refused: { kind: string; value: string }[] }
const allowed = () => invoke<Allowed>("project_allowed", { binary: HELPER, folder: FOLDER });
const choices = async () => (await invoke<{ choices: { ask?: Record<string, unknown> } }>("project_setup", { folder: FOLDER, fresh: false })).choices.ask ?? {};
const level = (mode: string) => invoke("set_agent_permission_mode", { mode });

/** From the chat to the settings of the open project, and back. */
const openSettings = async () => {
  // The button under the composer comes with a conversation on the page.
  if (await (await q("project-permissions")).isExisting()) {
    await click("project-permissions");
    await click("project-permissions-more");
  } else {
    await click("project-pill-name");
    await click("open-project-settings");
  }
  await (await q("project-settings-page")).waitForDisplayed({ timeout: 15_000, timeoutMsg: "the settings page never opened" });
};
const back = async () => {
  await click("page-back");
  await (await q("chat-input")).waitForDisplayed({ timeout: 30_000 });
};

describe("what is allowed for good, and what always asks", () => {
  let haveHelper = false;

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    haveHelper = !!process.env.YOAI_E2E_LONG && (await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false));
    if (!haveHelper) return;
    mkdirSync(FOLDER, { recursive: true });
    execFileSync("git", ["init", "-q", FOLDER]);
    writeFileSync(resolve(FOLDER, "README.md"), "# A made-up project\n");
    writeFileSync(resolve(FOLDER, "tick.cjs"), 'const fs = require("fs");\nconst n = (fs.existsSync("ticks.txt") ? Number(fs.readFileSync("ticks.txt", "utf8")) : 0) + 1;\nfs.writeFileSync("ticks.txt", String(n));\nconsole.log("run number " + n);\n');
    // A copy to work on needs something to start from.
    execFileSync("git", ["-C", FOLDER, "add", "-A"]);
    execFileSync("git", ["-C", FOLDER, "-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "the start"]);
    // The helper's own file, as 0.9.8 left it: nothing in it of what came after.
    const store = resolve(import.meta.dirname ?? ".", "../../profile/.your-own-ai-build/sessions", encodeURIComponent(FOLDER));
    mkdirSync(store, { recursive: true });
    writeFileSync(resolve(store, "permission_your-own-ai.toml"), `edit_policy = "ask"\nallow_bash_execute = false\nallowed_bash_commands = ["${COMMAND}"]\ndisallowed_bash_commands = ["node --version"]\nallowed_bash_globs = []\nallowed_web_fetch_domains = []\nallowed_mcp_tools = []\nallowed_mcp_servers = []\ndisallowed_mcp_tools = []\ndisallowed_web_fetch_domains = []\nvalidated_mcp_server_grants_version = 1\n`);
    await browser.execute((p: string) => {
      localStorage.setItem("build-binary-path", p);
      localStorage.setItem("agent-view-project", "detailed");
    }, HELPER);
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
  });

  after(async () => {
    if (!haveHelper) return;
    await browser.execute(() => {
      localStorage.removeItem("build-binary-path");
      localStorage.removeItem("agent-view-project");
    }).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  it("still allows what an earlier version allowed", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_300_000);
    expect(await allowed()).toEqual({ supported: true, allowed: [{ kind: "command", value: COMMAND }], refused: [{ kind: "command", value: "node --version" }] });
    let asked = false;
    const attempt = await askToRun(COMMAND, async () => {
      if ((await cards()) > 0) asked = true;
      return asked || ticks() > 0;
    }, ANEW);
    expect(asked).toBe(false);
    expect(attempt).toBeGreaterThan(0);
    await finished("the first turn never finished");
  });

  it("still allows it where the work is done in a copy", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_300_000);
    const { id: project } = await invoke<{ id: string }>("project_setup", { folder: FOLDER, fresh: false });
    const anew = async (on: boolean) => {
      await invoke("set_project_choice", { project, choice: "copy", value: { on } });
      await click("new-chat");
      await browser.waitUntil(async () => {
        const s = await invoke<{ running: boolean; sessionId: string | null; copy: unknown }>("build_agent_status");
        return s.running && !!s.sessionId && !s.copy;
      }, { timeout: 240_000, interval: 1_000, timeoutMsg: "no new session in the project" });
    };
    await anew(true);
    const before = ticks();
    const copy = async () => (await invoke<{ copy: { folder: string } | null }>("build_agent_status")).copy?.folder;
    let asked = false;
    const attempt = await askToRun(COMMAND, async () => {
      if ((await cards()) > 0) asked = true;
      const at = await copy();
      return asked || (!!at && ticks(at) > before);
    }, ANEW);
    expect(asked).toBe(false);
    expect(attempt).toBeGreaterThan(0);
    await finished("the turn in the copy never finished");
    // It ran in the copy, and the project's own list is as it was.
    expect(ticks()).toBe(before);
    expect((await allowed()).allowed).toEqual([{ kind: "command", value: COMMAND }]);
    await anew(false);
  });

  it("lists it, and asks again in the open session once it is taken back", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_300_000);
    await openSettings();
    await browser.waitUntil(async () => (await (await q("project-allowed-one")).getText().catch(() => "")).includes(COMMAND), { timeout: 15_000, timeoutMsg: "the permission was not listed" });
    await shot("permissions-listed");
    await click("project-ask-again");
    await browser.waitUntil(async () => !(await (await q("project-allowed")).isExisting()), { timeout: 15_000, timeoutMsg: "it stayed listed" });
    expect((await allowed()).allowed).toEqual([]);
    // What a card refused for good before 0.9.9 is there too, and goes the same way.
    expect(await (await q("project-refused-one")).getText()).toContain("node --version");
    await click("project-ask-again");
    await browser.waitUntil(async () => !(await (await q("project-refused")).isExisting()), { timeout: 15_000, timeoutMsg: "the refusal stayed listed" });
    expect((await allowed()).refused).toEqual([]);
    await back();
    const before = ticks();
    expect(await askToRun(COMMAND, async () => (await cards()) > 0, ANEW)).toBeGreaterThan(0);
    expect(ticks()).toBe(before);
    expect(await cards()).toBe(1);
    const words = await cardText();
    expect(words).toContain("Your AI wants to run a program");
    expect(words).toContain("Runs the program tick.cjs.");
    expect(words).toContain("We can't tell from here what it changes.");
    expect(words).toContain(COMMAND);
    // The work above it does not show the same request again.
    expect(await (await q("permission-waiting")).isExisting()).toBe(false);
    expect(await browser.execute(() => document.querySelector('[data-testid="chat-input"]')?.parentElement?.innerText ?? "")).toContain("Not sure? Ask");
    await click("permission-next");
    await shot("permissions-next-time");
    expect(await (await q("permission-next-list")).getText()).toMatch(/^Ask me again\s+Always allow this command in this project/);
    await click("permission-next-follow");
    await click("permission-allow");
    await finished("the turn never finished after Allow");
    expect(ticks()).toBeGreaterThan(before);
    expect(await choices()).toEqual({});
    expect((await allowed()).allowed).toEqual([]);
  });

  it("asks about a listed command with Everything on, until it is taken off", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_900_000);
    await level("all");
    await openSettings();
    await click("project-ask-publish");
    await browser.waitUntil(async () => (await choices()).publish === true, { timeout: 30_000, timeoutMsg: "the switch was not kept" });
    await shot("permissions-everything");
    await back();
    // There is no remote: it would do nothing even if it ran.
    const push = "git push --dry-run";
    expect(await askToRun(push, async () => (await cards()) > 0)).toBeGreaterThan(0);
    const text = await cardText();
    await shot("permissions-publish-card");
    expect(text).toContain("Your AI wants to publish code");
    expect(text).toContain("Tries out sending this project's saved changes to its online copy, and sends nothing.");
    expect(text).not.toContain("Auto stopped here");
    expect(await (await q("permission-next")).getAttribute("data-now")).toBe("ask");
    await click("permission-next");
    expect(await (await q("permission-next-list")).getText()).toMatch(/^Always ask me\s+Stop asking about this$/);
    await click("permission-next-follow");
    await click("permission-allow");
    await finished("the turn never finished after the publish card");
    expect(await choices()).toEqual({});
    // Off the list: with Everything on it runs.
    let asked = false;
    await askToRun(`${push} origin main`, async () => {
      if ((await cards()) > 0) asked = true;
      return asked;
    });
    expect(asked).toBe(false);
  });
});
