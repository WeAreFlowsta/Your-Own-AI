// What the person ends up with when their own hardware does not know.
//
// The other routing specs judge where a question was sent. This one
// judges the reply that is on the page at the end. A stand-in server in
// this process plays the person's own hardware and says exactly what the
// test needs: "I don't have any information about that." for the
// questions marked below, a plain answer for the others. The online side
// is real (the staging plan), a few cents a run.
//
// Chat is put on "Your server" so the questions go to the stand-in.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b node e2e/run.mjs online --spec <this file>
import http from "node:http";
import { ask, invoke, invokeLong, lastReply, resetAiModels, shot, waitForChat, waitForReplyDone } from "../models/_helpers";
import { ONLINE_MODEL, cheapPicks, decisions, haveIdentity, logBetween, setAiModel, setRoutingPrefs, signInAsTestIdentity } from "./_online";

const PORT = 18574;
const MODEL = "stand-in-own-hardware";
const NOT_KNOWN = "I don't have any information about that.";
const KNOWN = "Paris is the capital of France.";
/** Questions the stand-in says it does not know, one for each case and far
 *  apart in subject: a question asked twice would find its first asking in
 *  memory, and a turn memory gave something for is left alone (by design). */
const UNKNOWN: Record<string, { q: string; answer: RegExp }> = {
  frontier: { q: "What is the connection between CubeCL and Burn?", answer: /cubecl|burn/ },
  balanced: { q: "Who wrote the novel Piranesi?", answer: /clarke/ },
  hard: { q: "What is the highest mountain in Tasmania?", answer: /ossa/ },
  webOff: { q: "At what temperature does ethanol boil, in Celsius?", answer: /78/ },
  local: { q: "Which river flows through the city of Ljubljana?", answer: /ljubljanica/ },
  afterHealth: { q: "Who painted The Night Watch?", answer: /rembrandt/ },
};
const KNOWN_Q = "What is the capital of France?";
const OWN_Q = "What did we decide about my CubeCL order?";
/** How many times the stand-in was asked each question. */
const asked: Record<string, number> = {};
let server: http.Server | undefined;

function startStandIn() {
  server = http.createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      const path = (req.url ?? "").split("?")[0];
      const json = (code: number, v: unknown) => { res.writeHead(code, { "content-type": "application/json" }); res.end(JSON.stringify(v)); };
      if (path === "/v1/models") return json(200, { object: "list", data: [{ id: MODEL, object: "model" }] });
      if (path === "/props") return json(200, { default_generation_settings: { n_ctx: 8192 } });
      if (path !== "/v1/chat/completions") return json(404, { error: { message: "not found" } });
      let stream = false;
      let last = "";
      try {
        const b = JSON.parse(body || "{}");
        stream = b.stream === true;
        const users = (b.messages ?? []).filter((m: { role: string }) => m.role === "user");
        const c = users[users.length - 1]?.content;
        last = typeof c === "string" ? c : JSON.stringify(c ?? "");
      } catch { /* not JSON */ }
      let say = "ready";
      for (const q of [...Object.values(UNKNOWN).map((u) => u.q), KNOWN_Q, OWN_Q]) {
        if (last.includes(q)) {
          asked[q] = (asked[q] ?? 0) + 1;
          say = q === KNOWN_Q ? KNOWN : NOT_KNOWN;
        }
      }
      if (stream) {
        res.writeHead(200, { "content-type": "text/event-stream" });
        res.write(`data: ${JSON.stringify({ choices: [{ index: 0, delta: { role: "assistant", content: say } }] })}\n\n`);
        res.write(`data: ${JSON.stringify({ choices: [{ index: 0, delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 5, completion_tokens: 6, total_tokens: 11 } })}\n\n`);
        return res.end("data: [DONE]\n\n");
      }
      json(200, { choices: [{ index: 0, message: { role: "assistant", content: say }, finish_reason: "stop" }], usage: { prompt_tokens: 5, completion_tokens: 6, total_tokens: 11 } });
    });
  });
  return new Promise<void>((done) => server!.listen(PORT, "::", done));
}

async function webSwitch(on: boolean) {
  await browser.execute(async (v: boolean) => {
    const T = (window as any).__TAURI__;
    const store = await T.store.load(await T.core.invoke("profile_store_path", { name: "ai-data.json" }));
    const ais = ((await store.get("custom-ais")) || []) as { webAccess?: boolean }[];
    for (const a of ais) a.webAccess = v;
    await store.set("custom-ais", ais);
    await store.save();
  }, on);
}

type Outcome = { reply: string; onPage: string[]; decision: { side: string; model: string; reason: string } | null; saidCheckingOnline: boolean };

/** One question in a new chat under one dial position: what ended up on the page. */
async function outcome(dial: string, q: string, opts: { keepChat?: boolean } = {}): Promise<Outcome> {
  await setRoutingPrefs({ routingOnlineShare: dial });
  if (!opts.keepChat) {
    await browser.url("tauri://localhost/chat/");
    await (await $('[data-testid="chat-input"]')).waitForDisplayed({ timeout: 60_000 });
    if (await browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length > 0)) {
      await (await $('[data-testid="new-chat"]')).click();
      await browser.waitUntil(() => browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length === 0), { timeout: 15_000, timeoutMsg: "New chat did not clear the page" });
    }
  }
  const fromIso = new Date().toISOString();
  const t0 = Date.now();
  await ask(q);
  // The reply may give way to an online one: wait until the page is at
  // rest (done, and no resend on its way).
  await browser.pause(1_500);
  await waitForReplyDone(300_000);
  await browser.pause(2_500);
  await waitForReplyDone(300_000);
  const reply = (await lastReply())?.text ?? "";
  const onPage = (await browser.execute(() => [...document.querySelectorAll('[data-testid="chat-message"]')].map((m) => m.getAttribute("data-role") ?? "?"))) as string[];
  const d = (await decisions()).filter((x) => x.at_ms >= t0).sort((a, b) => b.at_ms - a.at_ms)[0] ?? null;
  const lines = logBetween(fromIso, new Date().toISOString());
  const saidCheckingOnline = lines.some((l) => l.includes("the device said it does not know"));
  console.log(`e2e: outcome | dial ${dial} | ${q} | [${d?.side ?? "?"}] ${d?.model ?? "?"} - ${d?.reason ?? "?"} | went online for it: ${saidCheckingOnline} | ${JSON.stringify(reply.slice(0, 140))}`);
  return { reply, onPage, decision: d, saidCheckingOnline };
}

describe("what the person ends up with when their own hardware does not know", () => {
  let key = "";
  let ready = false;

  before(async function () {
    this.timeout(900_000);
    if (!process.env.YOAI_E2E_LONG || !haveIdentity()) return;
    await startStandIn();
    await waitForChat();
    const session = await signInAsTestIdentity();
    expect(session.tier).toBe("pro");
    await setRoutingPrefs({ ...cheapPicks(), onlineEntitled: "yes", routingPlaceEveryday: "server", routingPlaceHard: "server" });
    key = (await browser.execute(async () => {
      const T = (window as any).__TAURI__;
      const store = await T.store.load(await T.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { agentPubKey?: string }[];
      return ais.find((a) => a.agentPubKey)?.agentPubKey ?? "";
    })) as string;
    await setAiModel(key, "auto:online-offline");
    await webSwitch(true);
    // The app learns of the plan where it shows it: the test signed in
    // behind its back, so that page is opened once and the news awaited.
    await browser.url("tauri://localhost/online-models/");
    await browser.waitUntil(() => browser.execute(() => localStorage.getItem("onlineEntitledKnown") === "yes"), { timeout: 60_000, timeoutMsg: "the app never learned of the test plan" });
    const info = await invokeLong<{ healthy: boolean; models: string[] }>("set_external_engine", { url: `http://127.0.0.1:${PORT}` }, 300_000);
    expect(info.healthy).toBe(true);
    ready = !!key;
  });

  after(async () => {
    await Promise.race([
      (async () => {
        await webSwitch(true).catch(() => undefined);
        await setRoutingPrefs({ routingOnlineShare: null, routingPlaceEveryday: null, routingPlaceHard: null }).catch(() => undefined);
        await invoke("remove_external_engine").catch(() => undefined);
        await resetAiModels().catch(() => undefined);
      })(),
      new Promise((r) => setTimeout(r, 10_000)),
    ]);
    server?.close();
  });

  for (const dial of ["frontier", "balanced", "hard"]) {
    it(`dial ${dial}: a reply that says it does not know gives way to an answer from the model that searches`, async function () {
      if (!ready) this.skip();
      this.timeout(900_000);
      const { q, answer } = UNKNOWN[dial];
      const o = await outcome(dial, q);
      expect(asked[q] ?? 0).toBe(1);
      expect(o.saidCheckingOnline).toBe(true);
      expect(o.decision?.side).toBe("online");
      expect(o.decision?.reason).toContain("your device did not know, so the web was searched");
      expect(o.reply).not.toContain(NOT_KNOWN);
      expect(o.reply.toLowerCase()).toMatch(answer);
      // One question and one reply: the first reply left the page.
      expect(o.onPage).toEqual(["user", "assistant"]);
      await shot(`routing-outcome-${dial}`);
    });
  }

  it("an answer from their own hardware stays: nothing goes online for it", async function () {
    if (!ready) this.skip();
    this.timeout(900_000);
    const o = await outcome("balanced", KNOWN_Q);
    expect(o.reply).toContain(KNOWN);
    expect(o.saidCheckingOnline).toBe(false);
    expect(o.decision?.side).not.toBe("online");
    expect(o.onPage).toEqual(["user", "assistant"]);
  });

  it("a question about their own things stays, even when the reply says it does not know", async function () {
    if (!ready) this.skip();
    this.timeout(900_000);
    const o = await outcome("balanced", OWN_Q);
    expect(o.reply).toContain(NOT_KNOWN);
    expect(o.saidCheckingOnline).toBe(false);
    expect(o.decision?.side).not.toBe("online");
  });

  it("with the web switch off, the everyday online model is asked, never the one that searches", async function () {
    if (!ready) this.skip();
    this.timeout(900_000);
    await webSwitch(false);
    try {
      const o = await outcome("balanced", UNKNOWN.webOff.q);
      expect(o.saidCheckingOnline).toBe(true);
      expect(o.decision?.side).toBe("online");
      expect(o.decision?.model).toBe(`online:${ONLINE_MODEL}`);
      expect(o.decision?.reason).toBe("online: your device did not know");
      expect(o.reply).not.toContain(NOT_KNOWN);
      expect(o.reply.toLowerCase()).toMatch(UNKNOWN.webOff.answer);
      expect(o.onPage).toEqual(["user", "assistant"]);
    } finally {
      await webSwitch(true);
    }
  });

  it("most private setting: the reply stays, and asking for the web in their own words then gets the answer", async function () {
    if (!ready) this.skip();
    this.timeout(900_000);
    const o = await outcome("local", UNKNOWN.local.q);
    expect(o.reply).toContain(NOT_KNOWN);
    expect(o.saidCheckingOnline).toBe(false);
    expect(o.decision?.side).not.toBe("online");
    const then = await outcome("local", "please search the web", { keepChat: true });
    expect(then.decision?.side).toBe("online");
    expect(then.decision?.reason).toContain("you asked for a web search");
    expect(then.reply.toLowerCase()).toMatch(UNKNOWN.local.answer);
    expect(then.onPage).toEqual(["user", "assistant", "user", "assistant"]);
  });

  it("in a conversation that holds a health question, nothing goes online for a reply that does not know", async function () {
    if (!ready) this.skip();
    this.timeout(1_200_000);
    const health = await outcome("balanced", "can you explain my blood test results, my cholesterol is 240");
    expect(health.decision?.side).not.toBe("online");
    expect(health.decision?.reason ?? "").toContain("health");
    const o = await outcome("balanced", UNKNOWN.afterHealth.q, { keepChat: true });
    expect(o.reply).toContain(NOT_KNOWN);
    expect(o.saidCheckingOnline).toBe(false);
    expect(o.decision?.side).not.toBe("online");
  });
});
