// Keeping when the loaded model may not keep, on the built app: with the
// person away, the best installed model that passed the check takes the
// loaded model's place for the pass, and the first model is loaded again
// after. Needs a models folder with one model that may keep and one that
// may not (Qwen3.5 4B Opus Distilled and Ministral 3 3B).
import { waitForChat, ask, waitForReplyDone, invoke, invokeLong } from "./_helpers";

const BASE = "http://127.0.0.1:11435/internal";
const MAY_NOT = "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf";
const MAY = "Qwen3.5-4B-Opus-Distilled-Q4_K_M.gguf";

async function pass(query: string): Promise<any> {
  const res = await fetch(`${BASE}/memory-keeping?${query}`, { method: "POST" });
  const answer = await res.json();
  if (!res.ok || answer?.error) throw new Error(`memory-keeping: ${JSON.stringify(answer?.error ?? res.status)}`);
  return answer.report;
}

const loaded = () => invoke<string | null>("get_current_model");

describe("a model that may keep stands in while the person is away", () => {
  it("the pass runs on the model that may keep, and the first model is loaded again", async () => {
    await waitForChat();
    const names = (await invoke<{ name: string }[]>("list_local_models")).map((m) => m.name);
    expect(names).toContain(MAY_NOT);
    expect(names).toContain(MAY);
    await ask("We have decided: from April 6 the shop opens at 8 on Saturdays, because the market crowd comes early. Please confirm in one short sentence.");
    await waitForReplyDone();
    // The everyday model here is one that may not keep.
    await invokeLong("load_model", { filename: MAY_NOT, withVision: false, reason: "chat" });
    await browser.waitUntil(async () => (await loaded()) === MAY_NOT && (await invoke<boolean>("is_llama_server_ready")), { timeout: 180_000, timeoutMsg: "the model that may not keep did not load" });

    // Its exchange can lag the reply by a few seconds.
    let report = await pass("away=1");
    for (let i = 0; i < 10 && !report.ran && report.whyNot === "no new exchange waits"; i++) {
      await browser.pause(3000);
      report = await pass("away=1");
    }
    console.log(`e2e: stand-in pass: ${JSON.stringify({ ...report, exchanges: undefined })}`);
    expect(report.ran).toBe(true);
    expect(report.model).toBe(MAY);
    expect(report.stoodInFor).toBe(MAY_NOT);
    expect(report.lookedAt).toBe(1);
    expect(report.leftInQueue).toBe(0);

    // The first model is back, and answers.
    await browser.waitUntil(async () => (await loaded()) === MAY_NOT && (await invoke<boolean>("is_llama_server_ready")), { timeout: 180_000, timeoutMsg: "the first model was not loaded again" });
  });

  it("with nothing waiting, the loaded model is left alone", async () => {
    const report = await pass("away=1");
    expect(report.ran).toBe(false);
    expect(report.whyNot).toBe("no new exchange waits");
    expect(await loaded()).toBe(MAY_NOT);
  });
});
