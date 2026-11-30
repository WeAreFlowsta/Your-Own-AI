// Two AIs in the app, each on its own model, with room for both: asking
// the second loads its model beside the first, and from then on a
// question to either is answered with no model loading. The header's chip
// names the model that is answering, and its tooltip names the other one
// kept ready.
//
// Needs two small chat models and room for both. On a computer whose
// graphics card cannot hold two, run it on the processor's memory:
//
//   FLOWSTA_CPU_ONLY=1 YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=<two small models> \
//     node e2e/run.mjs models --spec <this file>
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForChat, waitForReplyDone, invoke, invokeLong, ask, resetAiModels } from "./_helpers";

const LOG_DIR = path.join(process.env.YOAI_E2E_HOME ?? path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../profile"), ".local/share/com.solar.yourowai/logs");
const logged = (what: string): number => {
  let n = 0;
  for (const f of fs.existsSync(LOG_DIR) ? fs.readdirSync(LOG_DIR) : []) {
    if (f.endsWith(".log")) n += fs.readFileSync(path.join(LOG_DIR, f), "utf8").split(what).length - 1;
  }
  return n;
};
const SPAWN = "[LLM] spawning chat server";

type Loaded = { model: string; seat: number; context: number };
const loaded = () => invoke<Loaded[]>("get_loaded_models");
const chip = () =>
  browser.execute(() => {
    const c = document.querySelector('[data-testid="header-model-chip"]') as HTMLElement | null;
    return c ? { text: c.innerText.trim(), state: c.dataset.state ?? "", also: c.dataset.alsoReady ?? "", title: c.title } : null;
  });
const shown = (file: string) => file.replace(".gguf", "").replace(/-/g, " ");
const selectAi = async (label: string) => {
  await (await $('[data-testid="ai-selector"]')).click();
  const opt = await $(`[data-testid="ai-option"][data-ai-label="${label}"]`);
  await opt.waitForDisplayed({ timeout: 10_000 });
  await opt.click();
  await browser.waitUntil(async () => (await (await $('[data-testid="ai-selector"]')).getText()).includes(label), { timeout: 10_000, timeoutMsg: `${label} was not selected` });
};
const newChatWith = async (label: string) => {
  if (await browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length > 0)) {
    await (await $('[data-testid="new-chat"]')).click();
    await browser.waitUntil(async () => browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length === 0), { timeout: 15_000 });
  }
  await selectAi(label);
};

describe("two AIs on two models, both ready", () => {
  after(async () => { await resetAiModels(); });

  it("answers from either with no model loading, and the chip names the one answering", async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(1_800_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });
    const models = (await invoke<{ name: string }[]>("list_local_models")).map((m) => m.name).filter((n) => !/embed|bge-|mmproj/i.test(n));
    expect(models.length).toBeGreaterThanOrEqual(2);
    const [first, second] = models;
    // The header's model chip is an option: on for this test.
    await browser.execute(() => localStorage.setItem("showModelWidget", "true"));
    const names = await browser.execute(async (a: string, b: string) => {
      const t = (window as any).__TAURI__;
      const p = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
      const store = await t.store.load(p);
      const ais = ((await store.get("custom-ais")) || []) as { name: string; model?: string }[];
      ais.forEach((ai, i) => (ai.model = i === 1 ? b : a));
      await store.set("custom-ais", ais);
      await store.save();
      return [ais[0].name, ais[1].name];
    }, first, second);
    await invokeLong("load_model", { filename: first, withVision: false, reason: "e2e two models chat" }, 900_000);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();

    // The first AI answers on the model in hand.
    await newChatWith(names[0]);
    await ask("Reply with the one word: ready");
    expect((await waitForReplyDone(600_000)).text.trim().length).toBeGreaterThan(0);

    // The second AI: its model is loaded beside the first.
    await newChatWith(names[1]);
    await ask("Reply with the one word: ready");
    expect((await waitForReplyDone(900_000)).text.trim().length).toBeGreaterThan(0);
    const both = await loaded();
    console.log(`e2e: two models chat | loaded: ${JSON.stringify(both)}`);
    expect(both.map((m) => [m.model, m.seat])).toEqual([[first, 0], [second, 1]]);
    let c = await chip();
    console.log(`e2e: two models chat | chip after the second AI answered: ${JSON.stringify(c)}`);
    expect(c?.text).toBe(shown(second));
    expect(c?.state).toBe("loaded");
    await browser.waitUntil(async () => (await chip())?.also === first, { timeout: 20_000, timeoutMsg: "the chip's tooltip never named the other model" });
    expect((await chip())?.title).toBe(`Answering now: ${shown(second)}. Also ready: ${shown(first)}.`);

    // Back and forth: no engine is started, and the chip follows the answerer.
    const spawns = logged(SPAWN);
    for (const [who, model, other] of [[names[0], first, second], [names[1], second, first], [names[0], first, second]] as const) {
      await newChatWith(who);
      await ask("Reply with the one word: ready");
      expect((await waitForReplyDone(600_000)).text.trim().length).toBeGreaterThan(0);
      c = await chip();
      expect(c?.text).toBe(shown(model));
      expect(c?.state).toBe("loaded");
      await browser.waitUntil(async () => (await chip())?.also === other, { timeout: 20_000, timeoutMsg: `the tooltip never named ${other}` });
    }
    console.log(`e2e: two models chat | three more turns, alternating: engines started meanwhile ${logged(SPAWN) - spawns}`);
    expect(logged(SPAWN)).toBe(spawns);
    expect((await loaded()).length).toBe(2);

    // The second model gives its memory back: the chip names the one left.
    await newChatWith(names[1]);
    await ask("Reply with the one word: ready");
    await waitForReplyDone(600_000);
    expect((await chip())?.text).toBe(shown(second));
    expect(await invoke<boolean>("second_seat_gives_way_dev")).toBe(true);
    await browser.waitUntil(async () => (await chip())?.text === shown(first), { timeout: 30_000, timeoutMsg: "the chip kept naming a model that is no longer loaded" });
    expect((await chip())?.also).toBe("");
  });
});
