// A question memory has something for goes to a model measured clearly
// better at answering from memory, when the model in hand is measured poor
// at it (the everyday order makes the same choice where it ranks the
// models); a general question is not switched as a memory question. On the built app
// with two models installed whose measured results ship with it: one
// measured poor at answering from memory, one measured good.
//
//   YOAI_E2E_MODELS_DIR=<a folder holding gemma-4-E2B-it-Q4_K_M.gguf and
//   Ministral-3-3B-Instruct-2512-Q4_K_M.gguf> node e2e/run.mjs models --spec <this file>
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForChat, ask, waitForReplyDone, invoke, invokeLong, resetAiModels, shot } from "./_helpers";

const POOR = "gemma-4-E2B-it-Q4_K_M.gguf";
const GOOD = "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf";
const URL_BASE = process.env.YOAI_URL ?? "http://127.0.0.1:11435";
const LOG_DIR = path.join(process.env.YOAI_E2E_HOME ?? path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../profile"), ".local/share/com.solar.yourowai/logs");
const MARK = Date.now().toString(36);

function switchesLogged(): number {
  let n = 0;
  for (const f of fs.existsSync(LOG_DIR) ? fs.readdirSync(LOG_DIR) : []) {
    if (f.endsWith(".log")) n += (fs.readFileSync(path.join(LOG_DIR, f), "utf8").match(/\[router\] a question memory has something for: /g) ?? []).length;
  }
  return n;
}

async function newChat() {
  await waitForChat();
  if (await browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length > 0)) {
    await (await $('[data-testid="new-chat"]')).click();
    await browser.waitUntil(async () => browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length === 0), { timeout: 15_000 });
  }
}

/** The model that served the newest reply, and the reply's words. */
const served = () =>
  browser.execute(() => {
    const m = [...document.querySelectorAll('[data-testid="chat-message"][data-role="assistant"]')].pop() as HTMLElement | undefined;
    return { by: m?.dataset.served ?? "", text: m?.innerText ?? "" };
  });

describe("a question memory has something for", () => {
  it("is answered by the model measured better at it; a general question stays with the model in hand", async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(1_800_000);
    // The AIs answer with Auto (a spec before this one may have pinned a
    // model); on a first start they are created first.
    await waitForChat();
    await resetAiModels();
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    const installed = (await invoke<{ name: string }[]>("list_local_models")).map((m) => m.name);
    expect(installed).toContain(POOR);
    expect(installed).toContain(GOOD);

    // Something to remember, said in a conversation of its own.
    await newChat();
    await ask(`We order our yeast from Lesaffre${MARK} every second Monday. Reply with one short sentence.`);
    await waitForReplyDone();
    // Memory reads it within seconds: wait until the search finds it.
    await browser.waitUntil(
      async () => {
        const res = await fetch(`${URL_BASE}/internal/memory-search?${new URLSearchParams({ q: "who do we order our yeast from?" })}`).then((r) => r.json()).catch(() => null);
        return ((res?.found ?? []) as { score: number }[]).some((f) => f.score >= 0.38);
      },
      { timeout: 300_000, interval: 3_000, timeoutMsg: "memory did not come to hold the exchange" },
    );

    // The model measured poor at answering from memory is the one in hand.
    await invokeLong("load_model", { filename: POOR, withVision: false, reason: "e2e memory answer routing" }, 600_000);
    const before = switchesLogged();

    await newChat();
    await ask("What is the capital of France? Answer in one word.");
    await waitForReplyDone();
    const general = await served();
    console.log(`e2e: the general question was served by ${general.by}: ${JSON.stringify(general.text.slice(0, 80))}`);
    expect(switchesLogged()).toBe(before);

    // In hand again, whatever the general question's pick was.
    if ((await invoke<string | null>("get_current_model")) !== POOR) await invokeLong("load_model", { filename: POOR, withVision: false, reason: "e2e memory answer routing" }, 600_000);
    await newChat();
    await ask("Who do we order our yeast from?");
    await waitForReplyDone(600_000);
    const fromMemory = await served();
    console.log(`e2e: the memory question was served by ${fromMemory.by}: ${JSON.stringify(fromMemory.text.slice(0, 160))}`);
    await shot("memory-answer-routing");
    // The model measured better answers it: by the switch for a question
    // memory has something for, or already by the everyday order, which
    // counts answers from memory and puts that model first on its own.
    expect(switchesLogged()).toBeGreaterThanOrEqual(before);
    expect(fromMemory.by).toContain("Ministral");
    expect(fromMemory.text.toLowerCase()).toContain("lesaffre");
  });
});
