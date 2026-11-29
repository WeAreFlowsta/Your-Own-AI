// A load ends the running engine, so it waits for the reply in progress,
// whoever asked for it. Here another program is being answered through the
// endpoint when a different model is asked for: the reply is written to its
// end, and the other model is loaded after it. Then a stopped engine is no
// longer named as loaded. Needs two chat models in the models folder.
// Long (two loads): YOAI_E2E_LONG.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForChat, invoke, invokeLong } from "./_helpers";

const LOG_DIR = path.join(process.env.YOAI_E2E_HOME ?? path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../profile"), ".local/share/com.solar.yourowai/logs");
const logged = (what: string): number => {
  let n = 0;
  for (const f of fs.existsSync(LOG_DIR) ? fs.readdirSync(LOG_DIR) : []) {
    if (f.endsWith(".log")) n += fs.readFileSync(path.join(LOG_DIR, f), "utf8").split(what).length - 1;
  }
  return n;
};

describe("a model asked for while a reply is being written", () => {
  it("waits for the reply to end, and the reply is whole", async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(1_800_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });
    const port = await invoke<number>("inference_port");
    const models = (await invoke<{ name: string }[]>("list_local_models")).map((m) => m.name).filter((n) => !/embed|bge-|mmproj/i.test(n));
    expect(models.length).toBeGreaterThanOrEqual(2);
    const [first, second] = models;
    const ai = await browser.execute(async (m: string) => {
      const t = (window as any).__TAURI__;
      const p = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
      const store = await t.store.load(p);
      const ais = ((await store.get("custom-ais")) || []) as { name: string; model?: string }[];
      ais[0].model = m;
      await store.set("custom-ais", ais);
      await store.save();
      return ais[0].name;
    }, first);
    await invokeLong("load_model", { filename: first, withVision: false, reason: "e2e load waits" }, 600_000);
    expect(await invoke<string | null>("get_current_model")).toBe(first);

    const waitsBefore = logged("waits for the reply in progress");
    const wentBefore = logged("the reply has ended");
    // A long reply, streamed to another program.
    const asked = Date.now();
    const answering = fetch(`http://127.0.0.1:${port}/v1/chat/completions`, {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: "Bearer local" },
      body: JSON.stringify({
        model: ai,
        messages: [{ role: "user", content: "Write a story of about four hundred words about a lighthouse keeper and a lost ferry. Do not stop early." }],
        max_tokens: 700,
        stream: true,
      }),
    }).then(async (r) => {
      const body = await r.text();
      let text = "";
      let finish = "";
      for (const line of body.split("\n")) {
        if (!line.startsWith("data:")) continue;
        const data = line.slice(5).trim();
        if (!data || data === "[DONE]") continue;
        try {
          const c = JSON.parse(data)?.choices?.[0];
          // What the model wrote, its thinking included: either is the reply being written.
          text += (c?.delta?.content ?? "") + (c?.delta?.reasoning_content ?? "");
          if (c?.finish_reason) finish = c.finish_reason;
        } catch { /* not a chunk */ }
      }
      return { status: r.status, text, finish, done: body.includes("[DONE]"), endedAt: Date.now() };
    });
    // Once it is under way, the other model is asked for.
    await browser.pause(4_000);
    const loadAsked = Date.now();
    await invokeLong("load_model", { filename: second, withVision: false, reason: "e2e load waits" }, 900_000);
    const loadDone = Date.now();
    const got = await answering;
    console.log(`e2e: load waits | reply ${got.status}, ${got.text.length} characters, finish ${JSON.stringify(got.finish)}, done ${got.done}, ended ${got.endedAt - asked} ms after it was asked | load asked at ${loadAsked - asked} ms, done at ${loadDone - asked} ms`);
    // The reply was written to its end: it has an ending the model gave it,
    // and the stream closed properly.
    expect(got.status).toBe(200);
    expect(got.text.trim().length).toBeGreaterThan(200);
    expect(["stop", "length"]).toContain(got.finish);
    expect(got.done).toBe(true);
    // The load was asked for while the reply was being written, and ended after it.
    expect(loadAsked).toBeLessThan(got.endedAt);
    expect(loadDone).toBeGreaterThan(got.endedAt);
    expect(logged("waits for the reply in progress")).toBe(waitsBefore + 1);
    expect(logged("the reply has ended")).toBe(wentBefore + 1);
    expect(await invoke<string | null>("get_current_model")).toBe(second);
  });

  it("an engine that was stopped is not named as loaded", async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(300_000);
    expect(await invoke<string | null>("get_current_model")).toBeTruthy();
    await invoke("stop_llama_server");
    expect(await invoke<string | null>("get_current_model")).toBe(null);
    expect(await invoke<boolean>("is_llama_server_ready")).toBe(false);
  });
});
