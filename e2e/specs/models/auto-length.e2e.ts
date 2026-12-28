// Auto response length. An AI stored with the old default ("conversational",
// shown as Short until 0.9.8) is on Auto: the size for the question goes
// beside the question as it is sent, never into the bubble or the record;
// its form shows Auto, with Short and Detailed the other choices. An AI
// set to Short sends the question as typed. Needs a model.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { autoSizeAsk } from "../../../src/utils/responseLengthPrompts";
import { ask, invoke, shot, waitForChat, waitForReplyDone } from "./_helpers";

const LOG = resolve(process.env.YOAI_E2E_HOME ?? resolve(import.meta.dirname ?? ".", "../../profile"), ".local/share/com.solar.yourowai/logs/Your Own AI.log");
const QUESTION = "who wrote Hamlet?";

const setLength = (value: string) =>
  browser.execute(async (v: string) => {
    const t = (window as any).__TAURI__;
    const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
    const ais = ((await store.get("custom-ais")) || []) as { lengthDisposition?: string }[];
    for (const ai of ais) ai.lengthDisposition = v;
    await store.set("custom-ais", ais);
    await store.save();
    return ais.length;
  }, value);
/** The length of the person's last message as the model was sent it. */
const lastSent = () => {
  const line = readFileSync(LOG, "utf8").split("\n").filter((l) => l.includes("[LLM] request →")).pop() ?? "";
  const users = [...line.matchAll(/user:text\((\d+)c\)/g)].map((m) => Number(m[1]));
  return users[users.length - 1] ?? -1;
};
const lastQuestion = () =>
  browser.execute(() => ([...document.querySelectorAll('[data-testid="chat-message"][data-role="user"]')].pop() as HTMLElement | undefined)?.innerText.trim() ?? "");
const reopen = async () => {
  await browser.execute(() => location.reload());
  await browser.pause(2000);
  await waitForChat();
};

describe("Auto response length", () => {
  it("sizes a question beside it on an AI stored with the old default, and shows the question as typed", async function () {
    this.timeout(600_000);
    await waitForChat();
    // Replies do not use memory in this spec, so what is sent with a
    // question is the question and its size, nothing found beside it.
    await invoke("memory_in_replies_set", { on: false });
    expect(await setLength("conversational")).toBeGreaterThan(0);
    await reopen();
    await ask(QUESTION);
    await waitForReplyDone(300_000);
    const beside = autoSizeAsk(QUESTION);
    expect(beside.length).toBeGreaterThan(20);
    console.log(`e2e: auto length | sent ${lastSent()} characters for a question of ${QUESTION.length}, the size line is ${beside.length}`);
    expect(lastSent()).toBe(QUESTION.length + beside.length);
    expect(await lastQuestion()).toBe(QUESTION);
    expect(await browser.execute(() => document.body.innerText.includes("Length for this one"))).toBe(false);
  });

  it("shows Auto in the AI's form, with Short and Detailed", async function () {
    this.timeout(180_000);
    await browser.execute(() => { location.href = "/your-ais/"; });
    const edit = await $('button[title^="Edit AI"]');
    await edit.waitForDisplayed({ timeout: 60_000, timeoutMsg: "no Edit button on Your AIs" });
    await edit.click();
    // Response Length is in the form's Behaviour section.
    await browser.waitUntil(async () => browser.execute(() => {
      const b = [...document.querySelectorAll("button")].find((x) => (x.textContent ?? "").trim() === "Behaviour") as HTMLElement | undefined;
      b?.click();
      return !!b;
    }), { timeout: 60_000, timeoutMsg: "the form has no Behaviour section" });
    const length = await $('[data-testid="ai-length"]');
    await length.waitForDisplayed({ timeout: 60_000, timeoutMsg: "the form never showed Response Length" });
    expect((await length.getText()).trim()).toBe("Auto");
    await length.click();
    const list = await $("#ai-dd-length");
    await list.waitForDisplayed({ timeout: 10_000 });
    const names = (await list.$$("li").map((li) => li.getText())).map((t) => t.split("\n")[0].trim());
    console.log(`e2e: auto length | the form offers ${JSON.stringify(names)}`);
    expect(names).toEqual(["Auto", "Short", "Detailed"]);
    await shot("auto-length-form");
  });

  it("sends no size on an AI set to Short", async function () {
    this.timeout(900_000);
    await browser.execute(() => { location.href = "/"; });
    await browser.pause(1500);
    await waitForChat();
    // With a conversation behind it, a turn also carries the app's note
    // that replies do not use memory here: the same note on both turns
    // below, so the difference between them is the size alone.
    const other = "how many moons does Mars have?";
    const beside = autoSizeAsk(other);
    expect(beside.length).toBeGreaterThan(20);
    await setLength("short");
    await reopen();
    await ask(other);
    await waitForReplyDone(300_000);
    const onShort = lastSent();
    await setLength("balanced");
    await reopen();
    await ask(other);
    await waitForReplyDone(300_000);
    const onAuto = lastSent();
    console.log(`e2e: auto length | the same question sent as ${onShort} characters on Short and ${onAuto} on Auto (its size line is ${beside.length})`);
    expect(onAuto - onShort).toBe(beside.length);
    expect(await lastQuestion()).toBe(other);
  });
});
