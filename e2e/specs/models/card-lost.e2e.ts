// The graphics card goes away in the middle of a reply. Before 0.9.9 the
// engine stayed up and failed every reply from then on. Now it is stopped,
// a chat's reply is asked again of a fresh engine without the person seeing
// any of it, another program's call is told to try again, and a second loss
// soon after is said in plain words and not tried again.
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { resolve } from "node:path";
import { ask, invoke, lastReply, resetAiModels, shot, waitForChat } from "./_helpers";

// Long enough that the engine is still reading it when the card goes.
const LONG = Array.from({ length: 420 }, (_, i) => `Line ${i + 1}: the heron stood by pond ${(i * 7) % 90} until the rain came.`).join("\n");
const LOG = resolve(import.meta.dirname ?? ".", "../../profile/.local/share/com.solar.yourowai/logs/Your Own AI.log");
// Only lines about a long question: the warm-up reads a few hundred words too.
const progress = () => (readFileSync(LOG, "utf8").match(/prompt processing, n_tokens\s*=\s*\d{4,}/g) ?? []).length;
/** The engine has begun to read the question, and is not done. */
const reading = async (before: number) => {
  await browser.waitUntil(async () => progress() > before, { timeout: 120_000, interval: 50, timeoutMsg: "the engine never began to read" });
};
const lose = (first: boolean) => invoke("e2e_lose_the_card", { first });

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
    const before = progress();
    await ask(`${LONG}\n\nHow does line 3 begin? Answer in one short sentence.`);
    await reading(before);
    await lose(true);
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 600_000, interval: 1_000, timeoutMsg: "the reply never ended" });
    const reply = (await lastReply())?.text ?? "";
    console.log(`e2e: the reply after the card went away: ${JSON.stringify(reply.slice(0, 300))}`);
    await shot("card-lost-chat");
    expect(reply).not.toMatch(/graphics card|Compute error|engine/i);
    expect(reply.replace(/Reeves/g, "").trim().length).toBeGreaterThan(5);
    expect(await invoke<string | null>("get_current_model")).toBe(model);
  });

  it("says so in plain words when it happens again soon after, and then works again", async function () {
    this.timeout(900_000);
    const before = progress();
    const answer = call();
    await reading(before);
    await lose(false);
    const got = await answer;
    console.log(`e2e: the second loss | ${got.status} | retry ${got.retry} | ${got.body.slice(0, 260)}`);
    expect(got.status).toBe(503);
    expect(got.retry).toBe("false");
    expect(got.body).toContain("Restarting the computer");
    const next = await call();
    expect(next.status).toBe(200);
  });

  it("starts the engine for a question asked when it is gone", async function () {
    this.timeout(900_000);
    await invoke("stop_llama_server");
    await ask("Name one color. Answer in one word.");
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 600_000, interval: 1_000, timeoutMsg: "the reply never ended" });
    const reply = (await lastReply())?.text ?? "";
    console.log(`e2e: the reply with no engine at first: ${JSON.stringify(reply.slice(0, 200))}`);
    expect(reply.replace(/Reeves/g, "").trim().length).toBeGreaterThan(1);
  });

  it("goes on with the work in a project", async function () {
    const helper = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
    if (!process.env.YOAI_E2E_LONG || !(await invoke<boolean>("path_is_file", { path: helper }).catch(() => false))) this.skip();
    this.timeout(1_200_000);
    const folder = resolve(import.meta.dirname ?? ".", `../../profile/card-${Date.now().toString(36)}`);
    mkdirSync(folder, { recursive: true });
    execFileSync("git", ["init", "-q", folder]);
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), helper);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), folder);
    await browser.waitUntil(async () => {
      const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
      return s.running && !!s.sessionId;
    }, { timeout: 240_000, interval: 1_000, timeoutMsg: "the project session never came up" });
    const before = progress();
    await ask("In one short sentence, and without using any tool: what is a heron?");
    await reading(before);
    await lose(true);
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 900_000, interval: 1_500, timeoutMsg: "the project turn never finished" });
    const reply = (await lastReply())?.text ?? "";
    console.log(`e2e: the project's reply after the card went away: ${JSON.stringify(reply.slice(0, 400))}`);
    await shot("card-lost-project");
    await browser.execute(() => localStorage.removeItem("build-binary-path"));
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    expect(reply).not.toMatch(/graphics card|Compute error/i);
    expect(reply).toMatch(/bird|heron/i);
  });
});
