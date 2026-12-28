// A project that nothing on this computer can run: the line above the
// message field. With one small model installed (it cannot hold a project's
// first request here), the turn is not sent and the line says what the
// catalog has for this computer:
//   - a model that would run the project: it is named, with one button
//     "Download (size)" (PROJECT_DOOR=get; run with YOAI_TEST_PRETEND_RAM_GB=16
//     YOAI_TEST_PRETEND_VRAM_GB=8 YOAI_TEST_PRETEND_FREE_GB=200);
//   - the same with no room on the drive: the room it needs, no button
//     (PROJECT_DOOR=no-space; the same with YOAI_TEST_PRETEND_FREE_GB=3);
//   - none (this 4 GB card, the default): it says so, no button.
// The button is not pressed here: it would start a download of several GB
// (what the press does to the line is held by tools/no-room.test.mjs).
//
// Needs the Build helper on this machine (skipped otherwise) and a models
// folder holding only a model too small for a project
// (YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-3b). Long: YOAI_E2E_LONG.
import { homedir } from "node:os";
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, invokeLong, waitForChat, ask, lastReply, resetAiModels, shot } from "./_helpers";

const RUN = Date.now().toString(36);
const PROFILE = process.env.YOAI_E2E_HOME ?? resolve(import.meta.dirname ?? ".", "../../profile");
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const FOLDER = resolve(PROFILE, `project-door-${RUN}`);
const DOOR = process.env.PROJECT_DOOR ?? "none";

describe("a project nothing here can run", () => {
  let haveHelper = false;
  let model = "";

  before(async function () {
    if (!process.env.YOAI_E2E_LONG) return;
    this.timeout(900_000);
    await waitForChat();
    haveHelper = await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false);
    if (!haveHelper) return;
    mkdirSync(FOLDER, { recursive: true });
    writeFileSync(resolve(FOLDER, "README.md"), "# A made-up project\n");
    const here = (await invoke<{ name: string }[]>("list_local_models")).map((m) => m.name).filter((n) => !/embed|bge-|mmproj/i.test(n));
    expect(here.length).toBe(1);
    model = here[0];
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
    await invoke("stop_utility_server").catch(() => {});
  });

  after(async () => {
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  it("is not sent, and the line says what the catalog has for this computer", async function () {
    if (!process.env.YOAI_E2E_LONG || !haveHelper) this.skip();
    this.timeout(1_200_000);
    await browser.execute(async (file: string) => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { model?: string }[];
      for (const x of ais) x.model = file;
      await store.set("custom-ais", ais);
      await store.save();
    }, model);
    await invokeLong("load_model", { filename: model, withVision: false, reason: "e2e project door" }, 900_000);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(async () => {
      const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
      return s.running && !!s.sessionId;
    }, { timeout: 240_000, timeoutMsg: "the project session never came up" });
    await ask("What does the README say?");
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 120_000, interval: 2000 });
    const read = () => browser.execute(() => ({
      noRoom: ((document.querySelector('[data-notice="hint-no-room"]') as HTMLElement | null)?.innerText ?? "").replace(/\s+/g, " ").trim(),
      offer: ((document.querySelector('[data-testid="project-offer"] span') as HTMLElement | null)?.innerText ?? "").replace(/\s+/g, " ").trim(),
      button: ((document.querySelector('[data-testid="project-offer-download"]') as HTMLElement | null)?.innerText ?? "").trim(),
      engineError: /API error|exceeds the available context/i.test(document.body.innerText),
    }));
    await browser.waitUntil(async () => !!(await read()).offer, { timeout: 30_000, timeoutMsg: "no offer above the message field" });
    const seen = await read();
    console.log(`e2e: project door (${DOOR}) | ${JSON.stringify(seen)}`);
    await shot(`project-door-${DOOR}`);
    expect(seen.noRoom).toMatch(/^This was not sent\./);
    expect(seen.engineError).toBe(false);
    expect(seen.offer).not.toMatch(/Offline Models page/);
    if (DOOR === "get") {
      expect(seen.offer).toMatch(/ can run this project on this computer\./);
      expect(seen.button).toMatch(/^Download \(\d+\.\d GB\)$/);
    } else if (DOOR === "no-space") {
      expect(seen.offer).toMatch(/ can run this project, and its download needs \d+ GB free/);
      expect(seen.button).toBe("");
    } else {
      expect(seen.offer).toMatch(/^No offline model that runs projects fits this computer\./);
      expect(seen.button).toBe("");
    }
  });
});
