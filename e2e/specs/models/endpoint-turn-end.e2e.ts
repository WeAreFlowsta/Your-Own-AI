// A reply through the app's own OpenAI endpoint ends where the model's turn
// ends: the marker a model's chat format closes a turn with never reaches
// the calling program as text. Asked of every chat model in the models
// folder four ways: plain and with a tool on offer, streamed and whole.
// Each reply's last characters are printed. Long (each model is loaded):
// YOAI_E2E_LONG.
import { waitForChat, invoke, invokeLong } from "./_helpers";

const MARKERS = ["<eos>", "<turn|>", "<end_of_turn>", "<|im_end|>", "<|eot_id|>", "<|endoftext|>", "<|end|>", "</s>"];
const TOOL = {
  type: "function",
  function: {
    name: "emit",
    description: "Record a status line. Only for build results.",
    parameters: { type: "object", properties: { status: { type: "string" } }, required: ["status"] },
  },
};
const ASKS = ["Name three colors of the rainbow, one per line.", "In one sentence, what is a tide?", "Say hello in French and in Spanish."];

/** A reply, whole or streamed: its text, and whether it carried anything
 *  besides text (the model's thinking, or a tool call). A model that thinks
 *  first can spend the caller's whole token limit thinking, which leaves
 *  the text empty with nothing cut away. */
async function reply(r: Response, streamed: boolean): Promise<{ text: string; other: boolean }> {
  if (!streamed) {
    const m = ((await r.json().catch(() => null)) as any)?.choices?.[0]?.message;
    return { text: String(m?.content ?? ""), other: !!String(m?.reasoning_content ?? "").trim() || (m?.tool_calls?.length ?? 0) > 0 };
  }
  let text = "";
  let other = false;
  for (const line of (await r.text()).split("\n")) {
    if (!line.startsWith("data:")) continue;
    const data = line.slice(5).trim();
    if (!data || data === "[DONE]") continue;
    try {
      const d = JSON.parse(data)?.choices?.[0]?.delta;
      text += d?.content ?? "";
      if (String(d?.reasoning_content ?? "").trim() || (d?.tool_calls?.length ?? 0) > 0) other = true;
    } catch { /* not a chunk */ }
  }
  return { text, other };
}

describe("a reply through the endpoint", () => {
  it("never ends with the model's own end-of-turn marker", async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(3_600_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });
    const port = await invoke<number>("inference_port");
    const models = (await invoke<{ name: string }[]>("list_local_models"))
      .map((m) => m.name)
      .filter((n) => !/embed|bge-|mmproj/i.test(n));
    expect(models.length).toBeGreaterThan(0);
    const setAiModel = (model: string) =>
      browser.execute(async (m: string) => {
        const t = (window as any).__TAURI__;
        const path = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
        const store = await t.store.load(path);
        const ais = ((await store.get("custom-ais")) || []) as { name: string; model?: string }[];
        ais[0].model = m;
        await store.set("custom-ais", ais);
        await store.save();
        return ais[0].name;
      }, model);
    const leaked: string[] = [];
    const empty: string[] = [];
    // A plain request with a small limit is answered in words inside it:
    // a model that thinks first is asked without thinking.
    const noWords: string[] = [];
    for (const model of models) {
      const ai = await setAiModel(model);
      await invokeLong("load_model", { filename: model, withVision: false, reason: "e2e endpoint turn end" }, 600_000);
      for (const withTool of [false, true]) {
        for (const streamed of [false, true]) {
          for (const ask of ASKS) {
            const r = await fetch(`http://127.0.0.1:${port}/v1/chat/completions`, {
              method: "POST",
              headers: { "Content-Type": "application/json", Authorization: "Bearer local" },
              body: JSON.stringify({
                model: ai,
                messages: [{ role: "user", content: ask }],
                ...(withTool ? { tools: [TOOL] } : {}),
                max_tokens: 400,
                stream: streamed,
              }),
            });
            const { text, other } = await reply(r, streamed);
            const how = `${model} | ${withTool ? "tool on offer" : "plain"} | ${streamed ? "streamed" : "whole"}`;
            console.log(`e2e: turn end | ${how} | ${r.status} | ...${JSON.stringify(text.slice(-60))}${!text.trim() && other ? " (thinking or a tool call, no text)" : ""}`);
            expect(r.status).toBe(200);
            const found = MARKERS.filter((m) => text.includes(m));
            if (found.length) leaked.push(`${how}: ${found.join(" ")}`);
            if (!text.trim() && !other) empty.push(how);
            if (!withTool && !text.trim()) noWords.push(how);
          }
        }
      }
    }
    await setAiModel("auto:offline");
    expect(leaked).toEqual([]);
    expect(empty).toEqual([]);
    expect(noWords).toEqual([]);
  });
});
