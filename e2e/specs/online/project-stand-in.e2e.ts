// A project's online model that does not answer, on an AI that routes
// automatically: the step goes to the next capable model without a
// question, the turn answers, and the routing record says which model
// took over and why. An AI set to one model keeps that model.
//
// Runs with `npm run e2e:online`: the staging proxy (which fails one model
// on purpose, x-yoai-test-fail), signed in as the e2e test identity, on a
// project made for the run. Needs the Build helper on this machine.
import { homedir } from "node:os";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, waitForChat, ask, lastReply, resetAiModels } from "../models/_helpers";
import { APP_LOG as LOG, IDENTITY, PROFILE, decisions, haveIdentity, setAiModel, signInAsTestIdentity } from "./_online";

const RUN = Date.now().toString(36);
const HELPER = resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const FOLDER = resolve(PROFILE, `project-stand-in-${RUN}`);
const WORDS = ["lantern", "orchard", "copper"];
const QUESTION = "Read the three files notes/a.md, notes/b.md and notes/c.md. Each holds one word. Reply with only the three words, in that order, separated by spaces.";

const served = () =>
  browser.execute(() => {
    const m = [...document.querySelectorAll('[data-testid="chat-message"][data-role="assistant"]')].pop() as HTMLElement | undefined;
    return m?.dataset.served ?? "";
  });

const logSince = (from: number) =>
  readFileSync(LOG, "utf8").split("\n").filter((line) => {
    const m = /^\[(\d{4}-\d\d-\d\d)\]\[(\d\d:\d\d:\d\d)\]/.exec(line);
    return !!m && Date.parse(`${m[1]}T${m[2]}Z`) >= from - 1000;
  });

/** A project session of its own: closed, the AI put on `model`, opened again. */
async function openProjectOn(writer: string, model: string) {
  await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
  await invoke("stop_build_agent").catch(() => {});
  await invoke("set_agent_online_override", { model: null }).catch(() => {});
  await setAiModel(writer, model);
  await browser.url("tauri://localhost/chat/");
  await (await $('[data-testid="chat-input"]')).waitForDisplayed({ timeout: 60_000 });
  await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
  await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
  await browser.waitUntil(async () => {
    const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
    return s.running && !!s.sessionId;
  }, { timeout: 180_000, timeoutMsg: "the project session never came up" });
  await invoke("set_agent_permission_mode", { mode: "all" }).catch(() => {});
}

describe("a project's online model that does not answer", () => {
  let ready = false;
  let writer = "";
  /** What automatic routing gives project work now, and what would take over. */
  let first = "";

  before(async function () {
    this.timeout(900_000);
    if (!haveIdentity()) {
      console.log(`e2e: no staging test identity at ${IDENTITY} - skipping`);
      return;
    }
    await waitForChat();
    if (!(await invoke<boolean>("path_is_file", { path: HELPER }))) {
      console.log(`e2e: no Build helper at ${HELPER} - skipping`);
      return;
    }
    const session = await signInAsTestIdentity();
    expect(session.signed_in).toBe(true);
    mkdirSync(resolve(FOLDER, "notes"), { recursive: true });
    writeFileSync(resolve(FOLDER, "README.md"), "# A made-up project\n\nThree notes are in the notes folder.\n");
    WORDS.forEach((word, i) => writeFileSync(resolve(FOLDER, "notes", `${"abc"[i]}.md`), `# Note ${"abc"[i]}\n\nThe word kept in this note is ${word}.\n`));
    writer = await browser.execute(async () => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { agentPubKey?: string }[];
      return ais.find((a) => a.agentPubKey)?.agentPubKey ?? "";
    });
    expect(writer).toBeTruthy();
    await invoke("stop_utility_server").catch(() => {});
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
    await invoke("set_agent_online_override", { model: null }).catch(() => {});
    const now = await invoke<{ failed: string; alt: string } | null>("alternate_online_agent");
    expect(now?.failed).toBeTruthy();
    first = now!.failed;
    console.log(`e2e: stand-in | project work routes to ${first}; next in line ${now!.alt}`);
    ready = true;
  });

  afterEach(async () => {
    await invoke("e2e_set_online_failure", { mode: null }).catch(() => {});
  });

  after(async () => {
    await invoke("e2e_set_online_failure", { mode: null }).catch(() => {});
    await invoke("set_agent_online_override", { model: null }).catch(() => {});
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  for (const how of ["busy", "rejected"] as const) {
    it(`goes to the next capable model when the first is ${how}, and stays there for the session`, async function () {
      if (!ready) this.skip();
      this.timeout(900_000);
      await openProjectOn(writer, "auto:online-offline");
      await invoke("e2e_set_online_failure", { mode: `${how}@${first.replace(/^online:/, "")}` });
      const from = Date.now();
      await ask(QUESTION);
      let state = "";
      await browser.waitUntil(async () => (state = (await lastReply())?.state ?? "") === "done", { timeout: 480_000, interval: 2000, timeoutMsg: "the turn never finished" });
      const said = ((await lastReply())?.text ?? "").toLowerCase();
      const by = await served();
      console.log(`e2e: stand-in | ${how} ${first} -> served by ${by}: ${JSON.stringify(said.replace(/\s+/g, " ").slice(-100))}`);
      // The turn answered, from the files, on another model.
      expect(WORDS.every((w) => said.includes(w))).toBe(true);
      expect(by.startsWith("online:")).toBe(true);
      expect(by).not.toBe(first);
      // The record says which model took over and why.
      const noted = (await decisions()).find((d) => d.at_ms >= from - 1000 && d.reason.includes("took over"));
      console.log(`e2e: stand-in | decision ${JSON.stringify(noted)}`);
      expect(noted?.model).toBe(by);
      expect(noted?.reason).toContain(how === "busy" ? "was busy, so" : "refused the request, so");
      // One move for the session, to one model (calls a session sends side
      // by side may each meet the failure): the steps after start there.
      const moves = logSince(from).filter((l) => l.includes("[router] project stand-in:")).map((l) => l.split("-> ").pop());
      console.log(`e2e: stand-in | moves in the turn: ${JSON.stringify(moves)}`);
      expect(moves.length).toBeGreaterThan(0);
      expect(new Set(moves).size).toBe(1);
      expect(moves[0]).toBe(by);
      // A second turn in the same session is answered without another switch.
      const again = Date.now();
      await ask("Which of those three words has the most letters? Reply with only that word.");
      await browser.waitUntil(async () => ((await lastReply())?.state ?? "") === "done", { timeout: 480_000, interval: 2000, timeoutMsg: "the second turn never finished" });
      expect(((await lastReply())?.text ?? "").toLowerCase()).toContain("orchard");
      expect(logSince(again).filter((l) => l.includes("[router] project stand-in:")).length).toBe(0);
      expect(await served()).toBe(by);
    });
  }

  it("keeps the model of an AI set to that model", async function () {
    if (!ready) this.skip();
    this.timeout(600_000);
    await openProjectOn(writer, first);
    await invoke("e2e_set_online_failure", { mode: `rejected@${first.replace(/^online:/, "")}` });
    const from = Date.now();
    await ask(QUESTION);
    // The turn ends with the provider's failure, or is still trying the
    // same model: either way no other model was brought in.
    await browser.waitUntil(async () => ((await lastReply())?.state ?? "") === "done", { timeout: 90_000, interval: 2000 }).catch(() => {});
    const lines = logSince(from);
    expect(lines.filter((l) => l.includes("[router] project stand-in:")).length).toBe(0);
    const said = ((await lastReply())?.text ?? "").toLowerCase();
    expect(WORDS.every((w) => said.includes(w))).toBe(false);
    if (((await lastReply())?.state ?? "") !== "done") {
      await browser.execute(() => (document.querySelector('[data-testid="chat-stop"]') as HTMLElement | null)?.click()).catch(() => {});
    }
  });
});
