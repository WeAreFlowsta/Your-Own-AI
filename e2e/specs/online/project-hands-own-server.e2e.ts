// A frontier model leads a project and the person's own hardware does the
// rest. With an online leader and a server of the person's own that holds a
// model graded for hands-on work, the helpers that change files, build and
// test (`general-purpose`) are mapped to the hands worker, and a hands
// worker's call is answered by the server. "Project work runs on: this
// computer" keeps it off the server, and then, with no model at the bar
// here, it takes the leader's route as before.
//
// A second engine on this computer stands in for the server
// (models/_standInServer.ts). The app's own models must be small ones:
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-2b node e2e/run.mjs online --spec <this file>
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { resolve } from "node:path";
import { invoke, invokeLong, resetAiModels, waitForChat } from "../models/_helpers";
import { SERVED_AS, SERVER_URL, startStandInServer, stopStandInServer } from "../models/_standInServer";
import { APP_LOG, PROFILE, haveIdentity, setAiModel, setRoutingPrefs, signInAsTestIdentity } from "./_online";

const HELPER = resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const FOLDER = resolve(PROFILE, `hands-project-${Date.now().toString(36)}`);
const AGENT_MODEL = "online:gpt-6-luna";
type Route = { role?: string; where?: string; model?: string; server?: boolean; online?: boolean };

function table(toml: string, header: string): string[] {
  const at = toml.indexOf(header);
  if (at < 0) return [];
  const rest = toml.slice(at + header.length);
  const end = rest.search(/\n\[/);
  return (end < 0 ? rest : rest.slice(0, end)).split("\n").map((l) => l.trim()).filter(Boolean);
}

describe("hands-on project work on the person's own server", () => {
  let ready = false;
  let name = "";
  let port = 0;

  before(async function () {
    this.timeout(600_000);
    if (!process.env.YOAI_E2E_LONG || process.platform !== "linux" || !haveIdentity()) return;
    await startStandInServer();
    await waitForChat();
    const session = await signInAsTestIdentity();
    expect(session.tier).toBe("pro");
    const ai = (await browser.execute(async () => {
      const T = (window as any).__TAURI__;
      const store = await T.store.load(await T.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const a = (((await store.get("custom-ais")) || []) as { agentPubKey?: string; name?: string }[]).find((x) => x.agentPubKey);
      return { key: a?.agentPubKey ?? "", name: a?.name ?? "" };
    })) as { key: string; name: string };
    name = ai.name;
    await setAiModel(ai.key, "auto:online-offline");
    await setRoutingPrefs({ routingOnlineAgent: AGENT_MODEL, routingOnlineShare: "frontier", routingProjectThrifty: "0", projectServerPref: null, routingProjectDeviceSubagents: null });
    const info = await invokeLong<{ healthy: boolean; models: string[] }>("set_external_engine", { url: SERVER_URL }, 300_000);
    console.log(`e2e: server connected | ${JSON.stringify(info.models)}`);
    expect(info.healthy).toBe(true);
    port = await invoke<number>("inference_port");
    await browser.execute(async () => {
      const w = window as any;
      w.__yoaiRoutes = [];
      await w.__TAURI__.event.listen("agent-route", (e: any) => w.__yoaiRoutes.push(e.payload));
    });
    ready = true;
  });

  after(async () => {
    stopStandInServer();
    if (!ready) return;
    await Promise.race([
      (async () => {
        await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
        await invoke("stop_build_agent").catch(() => {});
        await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
        await invoke("remove_external_engine").catch(() => undefined);
        await setRoutingPrefs({ routingOnlineAgent: null, routingOnlineShare: null, routingProjectThrifty: null, projectServerPref: null, routingPlaceHands: null, routingPlaceLead: null });
        await resetAiModels();
      })(),
      new Promise((r) => setTimeout(r, 15_000)),
    ]);
  });

  const helperRoutes = async () => ((await browser.execute(() => (window as any).__yoaiRoutes ?? [])) as Route[]).filter((r) => r.role === "device-worker");
  const call = async (kind: string) => {
    const r = await fetch(`http://127.0.0.1:${port}/v1/chat/completions`, {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: "Bearer local" },
      body: JSON.stringify({ model: `${name}:${kind}`, messages: [{ role: "user", content: "Reply with the number 4 and nothing else." }], max_tokens: 8, stream: false }),
    });
    const j = (await r.json().catch(() => null)) as any;
    return { status: r.status, model: j?.model ?? null, error: j?.error?.message ?? null };
  };

  it("answers a hands-on helper on the server, and places a reading helper there or with the leader", async function () {
    if (!ready) this.skip();
    this.timeout(300_000);
    const hands = await call("agent-hands");
    console.log(`e2e: hands-on call ${JSON.stringify(hands)}`);
    expect(hands.status).toBe(200);
    let seen = await helperRoutes();
    console.log(`e2e: route ${JSON.stringify(seen)}`);
    expect(seen.length).toBe(1);
    expect(seen[0].where).toBe("your server");
    expect(seen[0].server).toBe(true);
    expect(seen[0].model).toBe(`external:${SERVED_AS}`);
    // A reading helper: the small model loaded here is below its bar. The
    // server takes it only when it holds the window the helper was told
    // (this computer's); the stand-in holds 8k, so on most runs the call
    // takes the leader's route. Either way it is placed in one of the two,
    // and a call the server took is answered by the server.
    const reading = await call("agent-device");
    console.log(`e2e: reading call ${JSON.stringify(reading)}`);
    seen = await helperRoutes();
    expect(seen.length).toBe(2);
    expect(["your server", "the leader's route"]).toContain(seen[1].where ?? "");
    if (seen[1].where === "your server") {
      expect(reading.status).toBe(200);
      expect(seen[1].model).toBe(`external:${SERVED_AS}`);
    }
  });

  it("writes the helper map with the hands worker when a project opens", async function () {
    if (!ready || !existsSync(HELPER)) this.skip();
    this.timeout(300_000);
    mkdirSync(FOLDER, { recursive: true });
    writeFileSync(resolve(FOLDER, "README.md"), "# Hands test\n");
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
    await browser.url("tauri://localhost/chat/");
    await (await $('[data-testid="chat-input"]')).waitForDisplayed({ timeout: 60_000 });
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(async () => {
      const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
      return s.running && !!s.sessionId;
    }, { timeout: 120_000, interval: 1_000, timeoutMsg: "the agent session never came up" });
    const toml = readFileSync(resolve(PROFILE, ".your-own-ai-build", "config.toml"), "utf8");
    const helpers = table(toml, "[subagents.models]");
    const worker = table(toml, "[model.hands-worker]");
    console.log(`e2e: [subagents.models] ${JSON.stringify(helpers)}`);
    console.log(`e2e: [model.hands-worker] ${JSON.stringify(worker)}`);
    expect(helpers).toContain('"plan" = "planning"');
    expect(helpers).toContain('"general-purpose" = "hands-worker"');
    expect(worker).toContain(`model = "${name.toLowerCase()}:agent-hands"`);
    // Told the server's window (the stand-in holds 8k).
    expect(worker).toContain("context_window = 8192");
  });

  it("keeps a hands-on helper off the server when project work is set to this computer", async function () {
    if (!ready) this.skip();
    this.timeout(300_000);
    await browser.execute(async () => {
      const w = window as any;
      if (w.__yoaiRoutes === undefined) {
        w.__yoaiRoutes = [];
        await w.__TAURI__.event.listen("agent-route", (e: any) => w.__yoaiRoutes.push(e.payload));
      }
    });
    const before = (await helperRoutes()).length;
    await setRoutingPrefs({ projectServerPref: "device" });
    const hands = await call("agent-hands");
    console.log(`e2e: this computer only, hands-on call ${JSON.stringify(hands)}`);
    // What is checked is where the call was sent. Online it may come back
    // 402 when the test identity's allowance for the month is used up.
    expect([200, 402]).toContain(hands.status);
    const seen = (await helperRoutes()).slice(before);
    console.log(`e2e: route ${JSON.stringify(seen)}`);
    expect(seen.length).toBe(1);
    expect(seen[0].where).toBe("the leader's route");
    expect(seen[0].server).toBe(false);
    expect(seen[0].model).toBe(AGENT_MODEL);
    const said = readFileSync(APP_LOG, "utf8").split("\n").filter((l) => l.includes("hands-on helper for"));
    console.log(`e2e: decisions\n${said.slice(-2).map((l) => l.replace(/^.*\[inference\] /, "  ")).join("\n")}`);
    expect(said.some((l) => l.includes("takes your server"))).toBe(true);
    expect(said.some((l) => l.includes("takes the leader's route"))).toBe(true);
  });

  // Settings > Routing, "Where each job runs": a job's own choice wins
  // over the one setting for all project work.
  it("puts each project job where the job list says", async function () {
    if (!ready) this.skip();
    this.timeout(300_000);
    const fresh = async () => {
      await browser.execute(() => { (window as any).__yoaiRoutes = []; });
    };
    // Project work as a whole on this computer, the hands-on job on the server: the job wins.
    await setRoutingPrefs({ projectServerPref: "device", routingPlaceHands: "server" });
    await fresh();
    const there = await call("agent-hands");
    let seen = await helperRoutes();
    console.log(`e2e: hands-on job on the server ${JSON.stringify(there)} ${JSON.stringify(seen)}`);
    expect(there.status).toBe(200);
    expect(seen[0].where).toBe("your server");
    expect(seen[0].model).toBe(`external:${SERVED_AS}`);
    // The hands-on job on this computer, project work as a whole on the server: the job wins.
    await setRoutingPrefs({ projectServerPref: "server", routingPlaceHands: "device" });
    await fresh();
    const here = await call("agent-hands");
    seen = await helperRoutes();
    console.log(`e2e: hands-on job on this computer ${JSON.stringify(here)} ${JSON.stringify(seen)}`);
    expect([200, 402]).toContain(here.status);
    expect(seen[0].server).toBe(false);
    // Leading the work on the server: the server's model leads (decided, nothing is run).
    await setRoutingPrefs({ projectServerPref: null, routingPlaceHands: null, routingPlaceLead: "server" });
    const lead = await invoke<{ model: string; reason: string }>("route_model", { mode: "online-offline", query: "Add a test for the parser.", task: "code", difficulty: "unknown", lean: "balanced", onlineShare: "frontier", agent: true });
    console.log(`e2e: lead on the server | ${lead.model} | ${lead.reason}`);
    expect(lead.model).toBe(`external:${SERVED_AS}`);
    expect(lead.reason).toBe("project work on your server (your choice)");
    // Back on Recommended: the online model leads.
    await setRoutingPrefs({ routingPlaceLead: null });
    const online = await invoke<{ model: string; reason: string }>("route_model", { mode: "online-offline", query: "Add a test for the parser.", task: "code", difficulty: "unknown", lean: "balanced", onlineShare: "frontier", agent: true });
    console.log(`e2e: lead on Recommended | ${online.model} | ${online.reason}`);
    expect(online.model.startsWith("online:")).toBe(true);
  });
});
