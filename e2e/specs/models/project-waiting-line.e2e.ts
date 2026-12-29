// What a person reads while a project's model has not answered yet. A turn
// that sits on "Thinking" names who it is waiting on after 15 seconds:
// "Waiting on your server - no reply yet" for a server of the person's own
// (`waitingLine`, src/utils/actionLabels.ts; an online model's line after 30
// seconds, "Still thinking. A large request can take a minute or two.", is
// the same function and is held by tools/waiting-line.test.mjs).
//
// A second engine on this computer stands in for the server
// (_standInServer.ts), behind a small relay that holds each chat request
// for 40 seconds once the spec arms it.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-2b node e2e/run.mjs models --spec <this file>
import http from "node:http";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { resolve } from "node:path";
import { invoke, invokeLong, waitForChat, ask, resetAiModels, shot } from "./_helpers";
import { SERVED_AS, SERVER_PORT, startStandInServer, stopStandInServer } from "./_standInServer";

const PROFILE = process.env.YOAI_E2E_HOME ?? resolve(import.meta.dirname ?? ".", "../../profile");
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const FOLDER = resolve(PROFILE, `waiting-line-${Date.now().toString(36)}`);
const RELAY_PORT = 18556;
const HOLD_MS = 40_000;

let relay: http.Server | undefined;
let armed = false;

/** Passes everything to the stand-in engine; a chat request waits first. */
function startRelay() {
  relay = http.createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const forward = () => {
        const out = http.request({ host: "127.0.0.1", port: SERVER_PORT, path: req.url, method: req.method, headers: req.headers }, (back) => {
          res.writeHead(back.statusCode ?? 502, back.headers);
          back.pipe(res);
        });
        out.on("error", () => { res.writeHead(502); res.end(); });
        out.end(Buffer.concat(chunks));
      };
      if (armed && req.method === "POST" && /chat\/completions/.test(req.url ?? "")) setTimeout(forward, HOLD_MS);
      else forward();
    });
  }).listen(RELAY_PORT, "127.0.0.1");
}

describe("waiting on a project's model", () => {
  let ready = false;

  before(async function () {
    this.timeout(600_000);
    if (!process.env.YOAI_E2E_LONG || process.platform !== "linux" || !existsSync(HELPER)) return;
    await startStandInServer();
    startRelay();
    await waitForChat();
    const info = await invokeLong<{ healthy: boolean; models: string[] }>("set_external_engine", { url: `http://127.0.0.1:${RELAY_PORT}` }, 300_000);
    expect(info.healthy).toBe(true);
    await browser.execute(async (m: string) => {
      const T = (window as any).__TAURI__;
      const store = await T.store.load(await T.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { model?: string }[];
      for (const a of ais) a.model = m;
      await store.set("custom-ais", ais);
      await store.save();
    }, `external:${SERVED_AS}`);
    mkdirSync(FOLDER, { recursive: true });
    writeFileSync(resolve(FOLDER, "README.md"), "# A made-up project\n");
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    ready = true;
  });

  after(async () => {
    relay?.close();
    stopStandInServer();
    if (!ready) return;
    await Promise.race([
      (async () => {
        await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
        await invoke("stop_build_agent").catch(() => {});
        await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
        await invoke("remove_external_engine").catch(() => undefined);
        await resetAiModels();
      })(),
      new Promise((r) => setTimeout(r, 15_000)),
    ]);
  });

  it("names the server it is waiting on, and does not call it a fault", async function () {
    if (!ready) this.skip();
    this.timeout(400_000);
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(async () => {
      const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
      return s.running && !!s.sessionId;
    }, { timeout: 240_000, interval: 1_000, timeoutMsg: "the project session never came up" });
    armed = true;
    await ask("What does the README say?");
    const seen: string[] = [];
    await browser.waitUntil(async () => {
      const t = await browser.execute(() => document.body.innerText);
      const line = /Waiting on [^\n]* - no reply yet|Still thinking\. A large request can take a minute or two\./.exec(t)?.[0];
      if (line && !seen.includes(line)) seen.push(line);
      return seen.length > 0;
    }, { timeout: 35_000, interval: 1_000, timeoutMsg: "the turn never said who it was waiting on" }).catch(async (e) => {
      await shot("project-waiting-line-missing");
      const last = await browser.execute(() => ((Array.from(document.querySelectorAll('[data-testid="chat-message"][data-role="assistant"]')).pop() as HTMLElement | undefined)?.innerText ?? "").slice(0, 400));
      console.log(`e2e: waiting line | not shown; the turn reads: ${JSON.stringify(last)}`);
      throw e;
    });
    console.log(`e2e: waiting line | ${JSON.stringify(seen)}`);
    await shot("project-waiting-line");
    expect(seen[0]).toBe("Waiting on your server - no reply yet");
    expect(await browser.execute(() => /API error|Failed after/i.test(document.body.innerText))).toBe(false);
    armed = false;
    await browser.execute(() => (document.querySelector('[data-testid="chat-stop"]') as HTMLElement | null)?.click()).catch(() => {});
    await browser.pause(3000);
  });
});
