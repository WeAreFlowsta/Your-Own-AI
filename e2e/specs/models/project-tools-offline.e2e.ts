// Project work on the offline models on this computer, one after another.
// Each is asked, in a real project, for something that takes tools (three
// files to read, each holding one word). A model that manages it must
// answer with the three words. A small model that does not is expected to
// leave the person with the way up: the line above the composer that names
// a model that does better at project work, never a turn that just ends.
// What each model did is printed, so a run is a measurement of the catalog
// as well as a pass.
//
// Needs the Build helper on this machine (skipped otherwise). The models:
// every chat model in the test's models folder, or YOAI_E2E_PROJECT_MODELS
// (file names, comma separated). Long: YOAI_E2E_LONG.
import { homedir } from "node:os";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, invokeLong, waitForChat, ask, lastReply, resetAiModels, shot } from "./_helpers";

const RUN = Date.now().toString(36);
const PROFILE = process.env.YOAI_E2E_HOME ?? resolve(import.meta.dirname ?? ".", "../../profile");
const LOG = resolve(PROFILE, ".local/share/com.solar.yourowai/logs/Your Own AI.log");
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const FOLDER = resolve(PROFILE, `project-tools-offline-${RUN}`);
const WORDS = ["lantern", "orchard", "copper"];
const EACH_MS = Number(process.env.YOAI_E2E_PROJECT_EACH_MS ?? 900_000);

/** Tool calls the rail reported since `from`: how many, and how many failed. */
function toolCallsSince(from: number) {
  let calls = 0;
  let failed = 0;
  for (const line of readFileSync(LOG, "utf8").split("\n")) {
    const m = /^\[(\d{4}-\d\d-\d\d)\]\[(\d\d:\d\d:\d\d)\].*\[rail\] (tool_call|tool_call_update) (\S+) (\S+)/.exec(line);
    if (!m || Date.parse(`${m[1]}T${m[2]}Z`) < from - 1000) continue;
    if (m[3] === "tool_call") calls++;
    else if (m[5] === "failed") failed++;
  }
  return { calls, failed };
}

describe("project work on the offline models here", () => {
  let haveHelper = false;
  let models: string[] = [];

  before(async function () {
    if (!process.env.YOAI_E2E_LONG) return;
    this.timeout(900_000);
    await waitForChat();
    haveHelper = await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false);
    if (!haveHelper) return;
    mkdirSync(resolve(FOLDER, "notes"), { recursive: true });
    writeFileSync(resolve(FOLDER, "README.md"), "# A made-up project\n\nThree notes are in the notes folder.\n");
    WORDS.forEach((word, i) => writeFileSync(resolve(FOLDER, "notes", `${"abc"[i]}.md`), `# Note ${"abc"[i]}\n\nThe word kept in this note is ${word}.\n`));
    const asked = (process.env.YOAI_E2E_PROJECT_MODELS ?? "").split(",").map((s) => s.trim()).filter(Boolean);
    const here = (await invoke<{ name: string }[]>("list_local_models")).map((m) => m.name).filter((n) => !/embed|bge-|mmproj/i.test(n));
    models = asked.length ? asked.filter((a) => here.includes(a)) : here;
    console.log(`e2e: offline project tools | models: ${models.join(", ")}`);
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
    await invoke("stop_utility_server").catch(() => {});
  });

  after(async () => {
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  it("answers from the project's files, or leaves the person with the way to a model that can", async function () {
    if (!process.env.YOAI_E2E_LONG || !haveHelper) this.skip();
    this.timeout(models.length * (EACH_MS + 600_000) + 600_000);
    expect(models.length).toBeGreaterThan(0);
    const results: { model: string; outcome: string; calls: number; failed: number; secs: number; offer: string; noRoom?: string; engineError?: boolean }[] = [];
    for (const model of models) {
      await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
      await invoke("stop_build_agent").catch(() => {});
      // Every AI on this one file: the project session serves on it.
      await browser.execute(async (file: string) => {
        const t = (window as any).__TAURI__;
        const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
        const ais = ((await store.get("custom-ais")) || []) as { model?: string }[];
        for (const x of ais) x.model = file;
        await store.set("custom-ais", ais);
        await store.save();
      }, model);
      await invokeLong("load_model", { filename: model, withVision: false, reason: "e2e offline project tools" }, 900_000).catch((e) => console.log(`e2e: offline project tools | ${model} did not load: ${String(e).slice(0, 120)}`));
      await browser.url("tauri://localhost/chat/");
      await waitForChat();
      await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
      await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
      const up = await browser.waitUntil(async () => {
        const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
        return s.running && !!s.sessionId;
      }, { timeout: 240_000 }).then(() => true, () => false);
      if (!up) {
        results.push({ model, outcome: "the project session never came up", calls: 0, failed: 0, secs: 0, offer: "" });
        continue;
      }
      await invoke("set_agent_permission_mode", { mode: "all" }).catch(() => {});
      const from = Date.now();
      await ask("Read the three files notes/a.md, notes/b.md and notes/c.md. Each holds one word. Reply with only the three words, in that order, separated by spaces.");
      let state = "";
      await browser.waitUntil(async () => (state = (await lastReply())?.state ?? "") === "done", { timeout: EACH_MS, interval: 3000 }).catch(() => {});
      if (state !== "done") {
        // Still going at the limit: stopped, as a person would.
        await browser.execute(() => (document.querySelector('[data-testid="chat-stop"]') as HTMLElement | null)?.click()).catch(() => {});
        await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 120_000 }).catch(() => {});
      }
      await browser.pause(2500);
      const said = ((await lastReply())?.text ?? "").toLowerCase();
      const right = WORDS.every((w) => said.includes(w));
      const offer = await browser.execute(() => ((document.querySelector('[data-testid="project-offer"]') as HTMLElement | null)?.innerText ?? "").replace(/\s+/g, " ").trim());
      const tools = toolCallsSince(from);
      // A model whose window cannot hold a project here: the turn is not
      // sent and says why in the app's words; the engine's own refusal
      // ("API error ...", in red) is never what the person reads.
      const noRoom = await browser.execute(() => ((document.querySelector('[data-notice="hint-no-room"]') as HTMLElement | null)?.innerText ?? "").replace(/\s+/g, " ").trim());
      const engineError = await browser.execute(() => /API error|exceeds the available context/i.test(document.body.innerText));
      if (noRoom) await shot(`project-tools-offline-no-room`);
      const outcome = right ? "answered right" : noRoom ? "not sent: no room on this computer" : state === "done" ? "ended without the answer" : "still going at the limit";
      results.push({ model, outcome, ...tools, secs: Math.round((Date.now() - from) / 1000), offer: offer.slice(0, 160), noRoom: noRoom.slice(0, 200), engineError });
      console.log(`e2e: offline project tools | ${model} | ${outcome} in ${results[results.length - 1].secs} s | ${tools.calls} tool call(s), ${tools.failed} failed | the way up: ${offer ? JSON.stringify(offer.slice(0, 160)) : "not shown"}`);
    }
    console.log(`e2e: offline project tools | results: ${JSON.stringify(results)}`);
    // The engine's refusal is never shown, and a turn that was not sent called no tool.
    expect(results.filter((r) => r.engineError).map((r) => r.model)).toEqual([]);
    expect(results.filter((r) => r.noRoom && r.calls > 0).map((r) => r.model)).toEqual([]);
    for (const r of results.filter((x) => x.noRoom)) console.log(`e2e: offline project tools | ${r.model} | said: ${JSON.stringify(r.noRoom)}`);
    // A model either does the work, or the person is shown the way up.
    expect(results.filter((r) => r.outcome !== "answered right" && !r.offer).map((r) => `${r.model}: ${r.outcome}`)).toEqual([]);
  });
});
