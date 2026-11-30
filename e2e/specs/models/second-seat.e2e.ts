// Two chat models ready at once. When the computer has room, a model a
// turn goes to is loaded beside the model in hand instead of in its
// place, with the conversation room its turn needs; a turn to either is
// then answered with no load between. A turn too long for that room moves
// its model to the first seat. The second model gives way when asked, and
// with the setting off the models are swapped as they always were.
//
// Needs two small chat models and room for both. On a computer whose
// graphics card cannot hold two, run it on the processor's memory:
//
//   FLOWSTA_CPU_ONLY=1 YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=<two small models> \
//     node e2e/run.mjs models --spec <this file>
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
const lastLine = (what: string): string => {
  let found = "";
  for (const f of fs.existsSync(LOG_DIR) ? fs.readdirSync(LOG_DIR) : []) {
    if (!f.endsWith(".log")) continue;
    for (const line of fs.readFileSync(path.join(LOG_DIR, f), "utf8").split("\n")) if (line.includes(what)) found = line;
  }
  return found.replace(/^.*\[LLM\] /, "");
};

type Loaded = { model: string; seat: number; context: number };
const loaded = () => invoke<Loaded[]>("get_loaded_models");
const SPAWN = "[LLM] spawning chat server";

describe("two chat models ready at once", () => {
  let port = 0;
  let first = "";
  let second = "";
  let names: string[] = [];

  /** A short question to one AI through the endpoint; how long the answer took. */
  const ask = async (ai: string, content: string, maxTokens = 60) => {
    const t0 = Date.now();
    const r = await fetch(`http://127.0.0.1:${port}/v1/chat/completions`, {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: "Bearer local" },
      body: JSON.stringify({ model: ai, messages: [{ role: "user", content }], max_tokens: maxTokens, stream: false }),
    });
    const body = (await r.json().catch(() => null)) as any;
    const m = body?.choices?.[0]?.message;
    return { status: r.status, text: String(m?.content ?? "") + String(m?.reasoning_content ?? ""), ms: Date.now() - t0 };
  };
  const setSetting = (value: string | null) =>
    browser.execute(async (v: string | null) => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load("settings.json");
      if (v === null) await store.delete("secondModel");
      else await store.set("secondModel", v);
      await store.save();
    }, value);

  before(async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(1_200_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });
    port = await invoke<number>("inference_port");
    const models = (await invoke<{ name: string }[]>("list_local_models")).map((m) => m.name).filter((n) => !/embed|bge-|mmproj/i.test(n));
    expect(models.length).toBeGreaterThanOrEqual(2);
    [first, second] = models;
    // Two AIs, one on each model.
    names = await browser.execute(async (a: string, b: string) => {
      const t = (window as any).__TAURI__;
      const p = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
      const store = await t.store.load(p);
      const ais = ((await store.get("custom-ais")) || []) as { name: string; model?: string }[];
      ais[0].model = a;
      ais[1].model = b;
      await store.set("custom-ais", ais);
      await store.save();
      return [ais[0].name, ais[1].name];
    }, first, second);
    await setSetting(null);
    // The first model in hand (a load asked for by name takes the first seat).
    await invokeLong("load_model", { filename: first, withVision: false, reason: "e2e second seat" }, 900_000);
    expect(await loaded()).toEqual([expect.objectContaining({ model: first, seat: 0 })]);
  });

  it("loads the other model beside the model in hand, and answers from both with no load between", async function () {
    this.timeout(1_800_000);
    const fitsBefore = logged("is ready beside the model in hand");
    const a = await ask(names[1], "Reply with the one word: ready");
    console.log(`e2e: second seat | first call to the other model: ${a.status} in ${a.ms} ms | ${lastLine("fits beside") || lastLine("does not fit beside")}`);
    expect(a.status).toBe(200);
    expect(a.text.trim().length).toBeGreaterThan(0);
    // The decision is in the log with its figures. Where this computer has
    // no room for two, that is said here plainly instead of a pass.
    expect(lastLine("does not fit beside")).toBe("");
    expect(logged("is ready beside the model in hand")).toBe(fitsBefore + 1);
    const now = await loaded();
    console.log(`e2e: second seat | loaded: ${JSON.stringify(now)}`);
    expect(now.map((m) => [m.model, m.seat])).toEqual([[first, 0], [second, 1]]);
    // The model in hand is still the model in hand, at the room it had.
    expect(await invoke<string | null>("get_current_model")).toBe(first);
    // Beside it, the other model has the smaller room.
    expect(now[1].context).toBeLessThanOrEqual(now[0].context);
    expect(now[1].context).toBeGreaterThanOrEqual(4096);

    // A turn to each, twice over: no engine is started for any of them.
    const spawns = logged(SPAWN);
    const times: number[] = [];
    for (const who of [names[0], names[1], names[0], names[1]]) {
      const r = await ask(who, "Reply with the one word: ready");
      expect(r.status).toBe(200);
      expect(r.text.trim().length).toBeGreaterThan(0);
      times.push(r.ms);
    }
    console.log(`e2e: second seat | four turns, alternating models: ${times.join(", ")} ms; engines started meanwhile: ${logged(SPAWN) - spawns}`);
    expect(logged(SPAWN)).toBe(spawns);
    expect((await loaded()).length).toBe(2);
  });

  it("gives way when asked, and is loaded beside again by the next turn that needs it", async function () {
    this.timeout(1_200_000);
    expect(await invoke<boolean>("second_seat_gives_way_dev")).toBe(true);
    expect((await loaded()).map((m) => [m.model, m.seat])).toEqual([[first, 0]]);
    // Nothing more to give back.
    expect(await invoke<boolean>("second_seat_gives_way_dev")).toBe(false);
    // The model in hand answers as before.
    expect((await ask(names[0], "Reply with the one word: ready")).status).toBe(200);
    const r = await ask(names[1], "Reply with the one word: ready");
    expect(r.status).toBe(200);
    expect((await loaded()).map((m) => [m.model, m.seat])).toEqual([[first, 0], [second, 1]]);
  });

  it("moves a model to the first seat when a turn outgrows the room it has beside the other", async function () {
    this.timeout(1_800_000);
    const room = (await loaded()).find((m) => m.seat === 1)!.context;
    const before = logged("it takes the first seat");
    // More than the room holds: about four characters over three for every token of it.
    const long = "The ferry leaves the harbor at dawn and the lantern is lit. ".repeat(Math.ceil((room * 3.4) / 60));
    const r = await ask(names[1], `${long}\n\nReply with the one word: ready`, 40);
    console.log(`e2e: second seat | a turn of ${long.length} characters against a room of ${room}: ${r.status} in ${r.ms} ms | ${lastLine("outgrows the room")}`);
    expect(logged("it takes the first seat")).toBe(before + 1);
    expect(r.status).toBe(200);
    const now = await loaded();
    console.log(`e2e: second seat | loaded after: ${JSON.stringify(now)}`);
    expect(now.map((m) => [m.model, m.seat])).toEqual([[second, 0]]);
    expect(now[0].context).toBeGreaterThan(room);
  });

  it("with the setting off, swaps the models as it always did", async function () {
    this.timeout(1_800_000);
    await setSetting("off");
    const r = await ask(names[0], "Reply with the one word: ready");
    expect(r.status).toBe(200);
    expect((await loaded()).map((m) => [m.model, m.seat])).toEqual([[first, 0]]);
    const back = await ask(names[1], "Reply with the one word: ready");
    expect(back.status).toBe(200);
    expect((await loaded()).map((m) => [m.model, m.seat])).toEqual([[second, 0]]);
    await setSetting(null);
  });
});
