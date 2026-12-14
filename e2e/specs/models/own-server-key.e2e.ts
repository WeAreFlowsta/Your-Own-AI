// Your own server with an access key (Settings › Engines). A stand-in
// server in this process answers like any OpenAI-compatible server that
// was started with a key: 401 unless the request carries the right bearer.
// The real settings screen is driven against it:
//   - the key is asked for only when the server wants one;
//   - a wrong key and the right key each say what happened;
//   - every call carries the key, and the window never gets it back;
//   - a key that changed at the server is replaced without disconnecting;
//   - a chat the server turns away over the key says so.
// The need for a key was raised, with a working change and this test's
// design, by AlchemicalSpiralizer (pull request 5).
import http from "node:http";
import dns from "node:dns/promises";
import { shot, waitForChat, invoke, invokeLong, scrollTo } from "./_helpers";

const PORT = 18571;
const URL_BASE = `http://127.0.0.1:${PORT}`;
const MODEL = "stand-in-model";
const FIRST_KEY = "yoai-first-key-7f3a";
const SECOND_KEY = "yoai-second-key-91bc";

let wanted = FIRST_KEY;
/** Every request the stand-in got: its path and the bearer it carried ("" for none). */
const seen: { path: string; bearer: string; stream?: boolean }[] = [];
let server: http.Server | undefined;

function startStandIn() {
  server = http.createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      const bearer = (req.headers.authorization ?? "").replace(/^Bearer /, "");
      const path = (req.url ?? "").split("?")[0];
      let stream = false;
      try { stream = JSON.parse(body || "{}").stream === true; } catch { /* not JSON */ }
      seen.push({ path, bearer, stream });
      const json = (code: number, v: unknown) => { res.writeHead(code, { "content-type": "application/json" }); res.end(JSON.stringify(v)); };
      if (bearer !== wanted) return json(401, { error: { message: "Invalid API Key", type: "authentication_error", code: 401 } });
      if (path === "/v1/models") return json(200, { object: "list", data: [{ id: MODEL, object: "model" }] });
      if (path === "/props") return json(200, { default_generation_settings: { n_ctx: 8192 } });
      if (path === "/v1/chat/completions" && stream) {
        res.writeHead(200, { "content-type": "text/event-stream" });
        res.write(`data: ${JSON.stringify({ choices: [{ index: 0, delta: { role: "assistant", content: "ready" } }] })}\n\n`);
        res.write(`data: ${JSON.stringify({ choices: [{ index: 0, delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 5, completion_tokens: 1, total_tokens: 6 } })}\n\n`);
        return res.end("data: [DONE]\n\n");
      }
      if (path === "/v1/chat/completions") return json(200, { choices: [{ index: 0, message: { role: "assistant", content: "ready" }, finish_reason: "stop" }], usage: { prompt_tokens: 5, completion_tokens: 6, total_tokens: 11 } });
      json(404, { error: { message: "not found" } });
    });
  });
  return new Promise<void>((done) => server!.listen(PORT, "::", done));
}

type Info = { url: string | null; healthy: boolean; models: string[]; error: string | null; has_key?: boolean; key_problem?: string | null };
const info = () => invokeLong<Info>("external_engine_info");
const text = (testId: string) => browser.execute((id: string) => (document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null)?.innerText ?? null, testId);
const shown = (testId: string) => browser.execute((id: string) => !!document.querySelector(`[data-testid="${id}"]`), testId);
/** Type into a plain input of the settings screen the way a person does. */
async function fill(testId: string, value: string) {
  await browser.execute((id: string, v: string) => {
    const el = document.querySelector(`[data-testid="${id}"]`) as HTMLInputElement;
    el.focus();
    el.value = v;
    el.dispatchEvent(new InputEvent("input", { bubbles: true }));
  }, testId, value);
}
async function settings() {
  await browser.url("tauri://localhost/settings/");
  await browser.pause(2_500);
}
/** Bring the server's card on screen, whichever state it is in. The card
 *  reads the server's state when it first comes into view, so the status
 *  line cannot be scrolled to before it exists. */
const OWN_SERVER = '[data-testid="own-server-status"], [data-testid="own-server-url"]';
/** Wait for something about the card, and say what the card showed if it never came. */
async function until(what: string, ok: () => Promise<boolean>, timeout = 30_000) {
  try {
    await browser.waitUntil(async () => { await scrollTo(OWN_SERVER); return ok(); }, { timeout, interval: 500 });
  } catch {
    throw new Error(`${what}: status "${await text("own-server-status")}", error "${await text("own-server-error")}"`);
  }
}
async function click(testId: string) {
  await scrollTo(`[data-testid="${testId}"]`);
  await (await $(`[data-testid="${testId}"]`)).click();
}

describe("your own server with an access key", () => {
  before(async () => {
    await startStandIn();
    await waitForChat();
    await invoke("remove_external_engine").catch(() => undefined);
  });
  after(async () => {
    await Promise.race([invoke("remove_external_engine").catch(() => undefined), new Promise((r) => setTimeout(r, 5_000))]);
    server?.close();
  });

  it("asks for the key only when the server wants one", async () => {
    await settings();
    await scrollTo('[data-testid="own-server-url"]');
    // At rest: an address and Connect, no key field.
    expect(await shown("own-server-key")).toBe(false);
    await shot("own-server-key-1-at-rest");

    await fill("own-server-url", URL_BASE);
    await click("own-server-connect");
    await until("the key was never asked for", async () => shown("own-server-key"), 20_000);
    expect(await text("own-server-error")).toBe("This server asks for an access key.");
    expect(await shown("own-server-key-hint")).toBe(true);
    // The address is still there, and nothing was saved.
    expect(await browser.execute(() => (document.querySelector('[data-testid="own-server-url"]') as HTMLInputElement).value)).toBe(URL_BASE);
    expect((await info()).url).toBe(null);
    await shot("own-server-key-2-asked");
  });

  it("says when the key is not the server's", async () => {
    await fill("own-server-key", "not-the-key");
    await click("own-server-connect");
    await until("a wrong key was not named", async () => (await text("own-server-error")) === "This server did not accept the access key.", 20_000);
    expect((await info()).url).toBe(null);
    await shot("own-server-key-3-wrong");
  });

  it("connects with the right key, and every call carries it", async () => {
    seen.length = 0;
    await fill("own-server-key", FIRST_KEY);
    await click("own-server-connect");
    await until("never connected", async () => (await text("own-server-status"))?.includes("access key saved") ?? false, 90_000);
    const status = (await text("own-server-status"))!;
    expect(status).toContain("1 model");
    expect(status).toContain("8k window");
    await shot("own-server-key-4-connected");
    // The models probe, the speed measurement and the window probe each carried the key.
    for (const path of ["/v1/models", "/v1/chat/completions", "/props"]) {
      const calls = seen.filter((c) => c.path === path);
      expect(calls.length).toBeGreaterThan(0);
      expect(calls.every((c) => c.bearer === FIRST_KEY)).toBe(true);
    }
    // The key field is gone again, and the window is never handed the key.
    expect(await shown("own-server-key")).toBe(false);
    const got = await info();
    expect(got.healthy).toBe(true);
    expect(got.has_key).toBe(true);
    expect(JSON.stringify(got)).not.toContain(FIRST_KEY);
    expect(await browser.execute((k: string) => document.documentElement.innerHTML.includes(k), FIRST_KEY)).toBe(false);
  });

  it("is still connected with the key after the page is opened again", async () => {
    seen.length = 0;
    await settings();
    await scrollTo('[data-testid="own-server-status"]');
    await until("not connected after a reload", async () => (await text("own-server-status"))?.includes("access key saved") ?? false, 30_000);
    expect(seen.length).toBeGreaterThan(0);
    expect(seen.every((c) => c.bearer === FIRST_KEY)).toBe(true);
  });

  it("a chat to the server's model carries the key", async () => {
    seen.length = 0;
    await invokeLong("stream_chat_completion", { requestId: `key-chat-${Date.now()}`, messages: [{ role: "user", content: "Reply with the single word ready." }], model: `external:${MODEL}` });
    const chats = seen.filter((c) => c.path === "/v1/chat/completions");
    expect(chats.length).toBe(1);
    expect(chats[0].bearer).toBe(FIRST_KEY);
  });

  it("a key that changed at the server is named in a chat, and replaced without disconnecting", async () => {
    wanted = SECOND_KEY;
    const refused = await invokeLong<string>("stream_chat_completion", { requestId: `key-chat-refused-${Date.now()}`, messages: [{ role: "user", content: "Reply with the single word ready." }], model: `external:${MODEL}` })
      .then(() => "", (e) => String(e?.message ?? e));
    expect(refused).toContain("Your server did not accept the access key.");
    expect(refused).toContain("Settings › Engines › Your own server");

    await settings();
    await scrollTo('[data-testid="own-server-status"]');
    await until("the new key was never asked for", async () => shown("own-server-key-change"), 30_000);
    expect(await text("own-server-status")).toContain("This server did not accept the access key.");
    await shot("own-server-key-5-changed");
    // A wrong one is not kept: the old key stays saved and the field stays.
    await fill("own-server-key", "still-not-it");
    await click("own-server-key-save");
    await browser.pause(3_000);
    expect(await shown("own-server-key-change")).toBe(true);
    // The server's new key: connected again, same address, no disconnect.
    await fill("own-server-key", SECOND_KEY);
    await click("own-server-key-save");
    await until("the new key did not connect", async () => (await text("own-server-status"))?.includes("access key saved") ?? false, 30_000);
    expect(await shown("own-server-key-change")).toBe(false);
    const got = await info();
    expect(got.url).toBe(URL_BASE);
    expect(JSON.stringify(got)).not.toContain(SECOND_KEY);
    await shot("own-server-key-6-new-key");
  });

  it("the key is not in the app's log", async () => {
    const fs = await import("node:fs");
    const path = await import("node:path");
    const { fileURLToPath } = await import("node:url");
    const logs = path.join(process.env.YOAI_E2E_HOME ?? path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../profile"), ".local/share/com.solar.yourowai/logs");
    const all = (fs.existsSync(logs) ? fs.readdirSync(logs) : []).map((f) => fs.readFileSync(path.join(logs, f), "utf8")).join("\n");
    expect(all.length).toBeGreaterThan(0);
    for (const key of [FIRST_KEY, SECOND_KEY, "not-the-key", "still-not-it"]) expect(all.includes(key)).toBe(false);
  });

  it("a server that asks for no key connects as before", async () => {
    await click("own-server-disconnect");
    await until("did not disconnect", async () => shown("own-server-url"), 10_000);
    wanted = "";
    seen.length = 0;
    expect(await shown("own-server-key")).toBe(false);
    await fill("own-server-url", URL_BASE);
    await click("own-server-connect");
    await until("a keyless server did not connect", async () => (await text("own-server-status"))?.includes("1 model") ?? false, 90_000);
    expect(await text("own-server-status")).not.toContain("access key saved");
    expect(seen.every((c) => c.bearer === "")).toBe(true);
  });

  it("turns away a plain http address across the internet, with or without a key", async () => {
    await click("own-server-disconnect");
    await until("did not disconnect", async () => shown("own-server-url"), 10_000);
    seen.length = 0;
    const words = "This address is not private: what you send to it can be read on the way. Use its https address.";
    // An address set aside for documentation: the answer comes before anything is sent.
    await fill("own-server-url", "http://203.0.113.5:8000");
    await click("own-server-connect");
    await until("a public http address was not turned away", async () => (await text("own-server-error")) === words, 20_000);
    expect((await info()).url).toBe(null);
    expect(await shown("own-server-key")).toBe(false);
    await shot("own-server-key-7-not-private");
    // The same with a key, through the command the window calls.
    const withKey = await invokeLong("set_external_engine", { url: "http://203.0.113.5:8000", key: FIRST_KEY }).then(() => "", (e) => String(e?.message ?? e));
    expect(withKey).toContain(words);
    expect((await info()).url).toBe(null);
    expect(seen.length).toBe(0);
  });

  it("takes a name with a public ending that leads to this computer as the home address it is", async function () {
    // Needs a name the system resolves to this computer that the app cannot
    // judge as written; most Linux hosts files carry this one.
    const name = "localhost.localdomain";
    const found = await dns.lookup(name, { all: true }).catch(() => []);
    if (!found.length || !found.every((a) => a.address === "::1" || a.address.startsWith("127."))) return this.skip();
    seen.length = 0;
    await fill("own-server-url", `http://${name}:${PORT}`);
    await click("own-server-connect");
    await until("a name that leads home did not connect", async () => (await text("own-server-status"))?.includes("1 model") ?? false, 90_000);
    expect(await text("own-server-status")).not.toContain("not private");
    expect(seen.length).toBeGreaterThan(0);
  });
});
