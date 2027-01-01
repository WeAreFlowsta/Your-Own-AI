// The graphics card goes away in the middle of a reply. Before 0.9.9 the
// engine stayed up and failed every reply from then on. Now it is stopped,
// a chat's reply is asked again of a fresh engine without the person seeing
// any of it, another program's call is told to try again, and a second loss
// soon after is said in plain words and not tried again.
import { ask, invoke, lastReply, resetAiModels, shot, waitForChat } from "./_helpers";

// Long enough that the engine is still reading it when the card goes.
const LONG = Array.from({ length: 420 }, (_, i) => `Line ${i + 1}: the heron stood by pond ${(i * 7) % 90} until the rain came.`).join("\n");
const reading = () => browser.pause(2_500);
const lose = () => invoke("e2e_lose_the_card");

describe("the graphics card goes away during a reply", () => {
  let model = "";
  let port = 0;

  const call = () =>
    fetch(`http://127.0.0.1:${port}/v1/chat/completions`, {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: "Bearer local" },
      body: JSON.stringify({ model: "Reeves", messages: [{ role: "user", content: `${LONG}\n\n${Math.random()}\nReply with the one word: ready` }], max_tokens: 400, stream: false }),
    }).then(async (r) => ({ status: r.status, retry: r.headers.get("x-should-retry"), body: await r.text() }));

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    model = (await invoke<string | null>("get_current_model")) ?? "";
    port = await invoke<number>("inference_port");
    await browser.execute(async (file: string) => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { model?: string | null }[];
      for (const x of ais) x.model = file;
      await store.set("custom-ais", ais);
      await store.save();
    }, model);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
  });

  after(async () => {
    await resetAiModels();
  });

  it("writes the reply all the same, in the chat", async function () {
    this.timeout(900_000);
    await ask(`${LONG}\n\nHow does line 3 begin? Answer in one short sentence.`);
    await reading();
    await lose();
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 600_000, interval: 1_000, timeoutMsg: "the reply never ended" });
    const reply = (await lastReply())?.text ?? "";
    console.log(`e2e: the reply after the card went away: ${JSON.stringify(reply.slice(0, 300))}`);
    await shot("card-lost-chat");
    expect(reply).not.toMatch(/graphics card|Compute error|engine/i);
    expect(reply.length).toBeGreaterThan(5);
    expect(await invoke<string | null>("get_current_model")).toBe(model);
  });

  it("says so in plain words when it happens again soon after, and then works again", async function () {
    this.timeout(900_000);
    const answer = call();
    await reading();
    await lose();
    const got = await answer;
    console.log(`e2e: the second loss | ${got.status} | retry ${got.retry} | ${got.body.slice(0, 260)}`);
    expect(got.status).toBe(503);
    expect(got.retry).toBe("false");
    expect(got.body).toContain("Restarting the computer");
    await browser.pause(3_000);
    const next = await call();
    expect(next.status).toBe(200);
  });
});
