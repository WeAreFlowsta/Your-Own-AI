// A server of the person's own takes part in chat routing, and Settings
// shows how to steer it. On the built app, decide-only: a second engine on
// this computer stands in for the server, serving a small model under the
// name of a strong coding model, so Auto has grades for it.
//
//   YOAI_E2E_MODELS_DIR=<a folder holding Qwen3.8-2B-Q4_K_M.gguf>
//   YOAI_E2E_LONG=1 node e2e/run.mjs models --spec <this file>
import { spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForChat, invoke, invokeLong, scrollTo, shot } from "./_helpers";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ENGINE = path.resolve(HERE, "../../../src-tauri/bin/llama-server-x86_64-unknown-linux-gnu");
const LOCAL = "Qwen3.8-2B-Q4_K_M.gguf";
const SERVED_AS = "Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf";
const PORT = 18555;
const URL_BASE = `http://127.0.0.1:${PORT}`;

type Route = { model: string; reason: string };
const route = (extra: Record<string, unknown> = {}) =>
  invoke<Route>("route_model", { mode: "offline", query: "Write a function that reverses a linked list.", task: "code", difficulty: "easy", lean: "balanced", ...extra });

async function settings() {
  await browser.url("tauri://localhost/settings/");
  await browser.pause(2_500);
}
const blockShown = () => browser.execute(() => !!document.querySelector('[data-testid="routing-your-server"]'));
async function choose(row: string, id: string) {
  const sel = `[data-testid="server-pref-${row}-${id}"]`;
  await scrollTo(sel);
  await (await $(sel)).click();
  await browser.waitUntil(async () => browser.execute((s: string) => document.querySelector(s)?.getAttribute("aria-pressed") === "true", sel), { timeout: 10_000, timeoutMsg: `${row} did not take ${id}` });
  // The router reads the store mirror, written just after the click.
  await browser.pause(1_000);
}

describe("your own server in chat routing", () => {
  let server: ChildProcess | undefined;

  before(async function () {
    if (!process.env.YOAI_E2E_LONG || process.platform !== "linux") return;
    const dir = process.env.YOAI_E2E_MODELS_DIR ?? "";
    const file = path.join(dir, LOCAL);
    if (!fs.existsSync(file)) throw new Error(`the stand-in server needs ${LOCAL} in YOAI_E2E_MODELS_DIR`);
    process.once("exit", stop);
    server = spawn(ENGINE, ["-m", file, "--alias", SERVED_AS, "--port", String(PORT), "--host", "127.0.0.1", "-c", "8192", "-ngl", "0"], { stdio: "ignore" });
    const until = Date.now() + 180_000;
    for (;;) {
      const ok = await fetch(`${URL_BASE}/health`).then((r) => r.ok).catch(() => false);
      if (ok) break;
      if (Date.now() > until) throw new Error("the stand-in server did not come up within 3 minutes");
      await new Promise((r) => setTimeout(r, 1_000));
    }
  });

  // The stand-in goes first and by its own id: a call into an app that has
  // already closed can wait forever, and left the engine running once.
  const stop = () => {
    if (server?.pid && server.exitCode === null) process.kill(server.pid, "SIGKILL");
    server = undefined;
  };
  after(async () => {
    stop();
    await Promise.race([invoke("remove_external_engine").catch(() => undefined), new Promise((r) => setTimeout(r, 5_000))]);
  });

  it("takes a turn when stronger, follows the person's word, and Settings shows the choice only when connected", async function () {
    if (!process.env.YOAI_E2E_LONG || process.platform !== "linux") this.skip();
    this.timeout(900_000);
    await waitForChat();
    try {
      await invoke("remove_external_engine");
    } catch {
      /* none connected */
    }

    // No server: nothing about it in Routing, and this computer answers.
    await settings();
    expect(await blockShown()).toBe(false);
    const alone = await route();
    console.log(`e2e: no server | ${alone.model} | ${alone.reason}`);
    expect(alone.model.startsWith("external:")).toBe(false);

    // Connected: the app reads its models and times a short reply.
    const info = await invokeLong<{ healthy: boolean; models: string[]; tps: number | null; models_info: { id: string; overall: number | null }[] }>("set_external_engine", { url: URL_BASE }, 300_000);
    console.log(`e2e: connected | models ${JSON.stringify(info.models)} | ${info.tps ? Math.round(info.tps) : "?"} tok/s | grades ${JSON.stringify(info.models_info)}`);
    expect(info.healthy).toBe(true);
    expect(info.models).toContain(SERVED_AS);

    await settings();
    expect(await blockShown()).toBe(true);
    await scrollTo('[data-testid="routing-your-server"]');
    await browser.pause(300);
    await shot("own-server-01-routing-block");

    // Auto: the server's model is graded clearly stronger for code.
    await choose("chatServerPref", "auto");
    const auto = await route();
    console.log(`e2e: auto | ${auto.model} | ${auto.reason}`);
    expect(auto.model).toBe(`external:${SERVED_AS}`);
    expect(auto.reason).toContain("your server: stronger for this task");

    // "This computer": never the server.
    await choose("chatServerPref", "device");
    const here = await route();
    console.log(`e2e: this computer | ${here.model} | ${here.reason}`);
    expect(here.model.startsWith("external:")).toBe(false);

    // "Your server": every offline chat turn, whatever the grades say.
    await choose("chatServerPref", "server");
    const there = await route({ query: "Say hello.", task: "general" });
    console.log(`e2e: your server | ${there.model} | ${there.reason}`);
    expect(there.model).toBe(`external:${SERVED_AS}`);
    expect(there.reason).toContain("you chose it for chat");

    // The dial position for hard and up-to-date questions: an easy
    // question stays on the person's own hardware.
    await choose("chatServerPref", "auto");
    const easy = await route({ mode: "online-offline", onlineShare: "hard" });
    console.log(`e2e: hard-only dial, easy question | ${easy.model} | ${easy.reason}`);
    expect(easy.model.startsWith("online:")).toBe(false);

    // The engines panel says what Auto does with it.
    // (The panel reads the server once it is on screen.)
    await scrollTo("#settings-engines");
    await browser.waitUntil(async () => browser.execute(() => (document.querySelector("#settings-engines") as HTMLElement | null)?.innerText.includes("Settings › Routing › Your server") === true), { timeout: 30_000, interval: 1_000, timeoutMsg: "the engines panel did not say where to steer the server" });
    await shot("own-server-02-engines-panel");

    // Disconnected: the block goes, this computer answers again.
    await invoke("remove_external_engine");
    await settings();
    expect(await blockShown()).toBe(false);
    const after = await route();
    console.log(`e2e: disconnected | ${after.model} | ${after.reason}`);
    expect(after.model.startsWith("external:")).toBe(false);
  });
});
