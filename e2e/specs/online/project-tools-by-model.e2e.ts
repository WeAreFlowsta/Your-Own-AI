// Project work on the online models, one after another: each is asked, in a
// real project, for something that takes several tool calls at once (three
// files to read, each holding one word), and must come back with the three
// words and with no tool call that failed. A model that asks for its tools
// together must have them arrive as separate calls (some providers number
// them alike in the stream; the proxy keeps them apart).
//
// Runs with `npm run e2e:online`: the staging proxy, signed in as the e2e
// test identity, on a project made for the run. Needs the Build helper on
// this machine. The models: YOAI_E2E_PROJECT_MODELS (ids, comma separated),
// or one per provider from the staging catalog. A model costs a cent or two.
import { homedir } from "node:os";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, waitForChat, ask, lastReply, resetAiModels } from "../models/_helpers";
import { APP_LOG as LOG, IDENTITY, PROFILE, PROXY, haveIdentity, setAiModel, signInAsTestIdentity } from "./_online";

const RUN = Date.now().toString(36);
const HELPER = resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const FOLDER = resolve(PROFILE, `project-tools-${RUN}`);
const WORDS = ["lantern", "orchard", "copper"];

type Listed = { id: string; owned_by: string; category?: string; categories?: string[]; routing?: { tools?: boolean; slots?: string[] } | null };
/** One model per provider that the catalog gives the agent slot to (or that takes tools), cheapest-looking first by the catalog's own order. */
async function modelsToTry(): Promise<string[]> {
  const asked = (process.env.YOAI_E2E_PROJECT_MODELS ?? "").split(",").map((s) => s.trim()).filter(Boolean);
  if (asked.length) return asked;
  const listed = (await fetch(`${PROXY}/v1/models`).then((r) => r.json())) as { data: Listed[] };
  // Models that hold a conversation: a web-search model takes no tools
  // (its turn in a project is a different question, and not this test's).
  const forSearch = (c: string) => c === "search" || c === "web_search" || c === "image";
  const chat = listed.data.filter((m) => (m.categories ?? [m.category ?? "chat"]).some((c) => !forSearch(c)) && m.routing?.tools !== false);
  const byProvider = new Map<string, string>();
  for (const m of chat) if (!byProvider.has(m.owned_by)) byProvider.set(m.owned_by, m.id);
  return [...byProvider.values()];
}

/** Tool calls the rail reported since `from`: how many, and how many failed. */
function toolCallsSince(from: number) {
  let calls = 0;
  let failed = 0;
  const names: string[] = [];
  for (const line of readFileSync(LOG, "utf8").split("\n")) {
    const m = /^\[(\d{4}-\d\d-\d\d)\]\[(\d\d:\d\d:\d\d)\].*\[rail\] (tool_call|tool_call_update) (\S+) (\S+)/.exec(line);
    if (!m || Date.parse(`${m[1]}T${m[2]}Z`) < from - 1000) continue;
    if (m[3] === "tool_call") { calls++; names.push(m[4]); }
    else if (m[5] === "failed") failed++;
  }
  return { calls, failed, names: names.join(",") };
}

describe("project work on the online models", () => {
  let ready = false;
  let writer = "";
  let models: string[] = [];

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
    models = await modelsToTry();
    console.log(`e2e: project tools | models: ${models.join(", ")}`);
    expect(models.length).toBeGreaterThan(0);
    ready = true;
  });

  after(async () => {
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  it("reads three files and answers from them, with no tool call that failed, on each", async function () {
    if (!ready) this.skip();
    this.timeout(models.length * 600_000 + 600_000);
    const results: { model: string; ok: boolean; said: string; calls: number; failed: number; names: string; secs: number }[] = [];
    for (const model of models) {
      // A project session of its own for each model: closed, the AI put on
      // the model, opened again.
      await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
      await invoke("stop_build_agent").catch(() => {});
      await setAiModel(writer, `online:${model}`);
      await browser.url("tauri://localhost/chat/");
      await (await $('[data-testid="chat-input"]')).waitForDisplayed({ timeout: 60_000 });
      await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
      await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
      await browser.waitUntil(async () => {
        const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
        return s.running && !!s.sessionId;
      }, { timeout: 180_000, timeoutMsg: `${model}: the project session never came up` });
      // Nothing asks: the run is about the tools, not the permission card.
      await invoke("set_agent_permission_mode", { mode: "all" }).catch(() => {});
      const from = Date.now();
      await ask("Read the three files notes/a.md, notes/b.md and notes/c.md. Each holds one word. Reply with only the three words, in that order, separated by spaces.");
      let state = "";
      await browser.waitUntil(async () => (state = (await lastReply())?.state ?? "") === "done", { timeout: 480_000, interval: 2000, timeoutMsg: `${model}: the turn never finished` }).catch(() => {});
      const said = ((await lastReply())?.text ?? "").toLowerCase();
      const tools = toolCallsSince(from);
      const ok = state === "done" && WORDS.every((w) => said.includes(w));
      results.push({ model, ok, said: said.replace(/\s+/g, " ").slice(-120), ...tools, secs: Math.round((Date.now() - from) / 1000) });
      console.log(`e2e: project tools | ${model} | ${ok ? "answered right" : "DID NOT ANSWER RIGHT"} in ${results[results.length - 1].secs} s | ${tools.calls} tool call(s), ${tools.failed} failed (${tools.names})`);
      if (state !== "done") await browser.execute(() => (document.querySelector('[data-testid="chat-stop"]') as HTMLElement | null)?.click()).catch(() => {});
    }
    console.log(`e2e: project tools | results: ${JSON.stringify(results)}`);
    // Every model: the answer from the files, and not one failed call.
    expect(results.filter((r) => !r.ok).map((r) => r.model)).toEqual([]);
    expect(results.filter((r) => r.failed > 0).map((r) => `${r.model}: ${r.failed}`)).toEqual([]);
  });
});
