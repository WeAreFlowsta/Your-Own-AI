// A chat reply that reaches its length limit goes on by itself and is one
// reply in the end; one that still is not finished says so under it, also
// after the conversation is opened again. Until 0.9.9 it ended in the middle
// of a line of code and looked finished.
//
// The server of the person's own is played by this file: it says "length"
// exactly where the test wants it, which no real model does on command.
import http from "node:http";
import { invoke, invokeLong, waitForChat, ask, waitForReplyDone, lastReply, resetAiModels, shot } from "./_helpers";

const PORT = 18557;
const MODEL = "Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf";
const FIRST = "Here it is.\n\n```python\ndef one():\n    return 1\n\ndef two():\n    retu";
const REST = "```python\n    return 2\n\ndef three():\n    return 3\n```\n\nThat is all three.";

let server: http.Server | undefined;
/** Every request to go on, with the reply as far as it was kept. */
const goOns: { kept: string; asked: string }[] = [];

const textOf = (c: unknown) => (typeof c === "string" ? c : Array.isArray(c) ? c.map((p) => p?.text ?? "").join("\n") : "");

function startServer() {
  let part = 0;
  server = http.createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const json = (v: unknown) => { res.writeHead(200, { "Content-Type": "application/json" }); res.end(JSON.stringify(v)); };
      if (/\/models/.test(req.url ?? "")) return json({ object: "list", data: [{ id: MODEL, object: "model" }] });
      if (!/chat\/completions/.test(req.url ?? "")) return json({ status: "ok" });
      const body = JSON.parse(Buffer.concat(chunks).toString() || "{}");
      const messages = (body.messages ?? []) as { role: string; content: unknown }[];
      const last = textOf(messages.at(-1)?.content);
      const said = messages.map((m) => textOf(m.content)).join("\n");
      let content = "Fine.";
      let finish = "stop";
      if (/reached its length limit/.test(last)) {
        goOns.push({ kept: textOf(messages.at(-2)?.content), asked: last });
        if (/never ends/.test(said) && !/three small functions/.test(last)) {
          part += 1;
          content = `Part ${part} says something of its own about number ${part * 7}. And then it sto`;
          finish = "length";
        } else content = REST;
      } else if (/never ends/.test(last)) {
        content = "The first part is here. And then it sto";
        finish = "length";
      } else if (/three small functions/.test(last)) {
        content = FIRST;
        finish = "length";
      }
      const usage = { prompt_tokens: 20, completion_tokens: 10, total_tokens: 30 };
      if (!body.stream) return json({ id: "x", object: "chat.completion", model: MODEL, choices: [{ index: 0, message: { role: "assistant", content }, finish_reason: finish }], usage });
      res.writeHead(200, { "Content-Type": "text/event-stream" });
      const send = (v: unknown) => res.write(`data: ${JSON.stringify(v)}\n\n`);
      for (const piece of content.match(/[\s\S]{1,12}/g) ?? []) send({ choices: [{ index: 0, delta: { content: piece }, finish_reason: null }] });
      send({ choices: [{ index: 0, delta: {}, finish_reason: finish }], usage });
      res.end("data: [DONE]\n\n");
    });
  }).listen(PORT, "127.0.0.1");
}

const note = async () => (await $('[data-testid="reply-ran-out"]')).isExisting();

describe("a reply that reaches its length limit", () => {
  before(async function () {
    this.timeout(300_000);
    startServer();
    await waitForChat();
    const info = await invokeLong<{ healthy: boolean }>("set_external_engine", { url: `http://127.0.0.1:${PORT}` }, 120_000);
    expect(info.healthy).toBe(true);
    await browser.execute(async (m: string) => {
      const T = (window as any).__TAURI__;
      const store = await T.store.load(await T.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { model?: string }[];
      for (const a of ais) a.model = m;
      await store.set("custom-ais", ais);
      await store.save();
    }, `external:${MODEL}`);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
  });

  after(async () => {
    server?.close();
    await invoke("remove_external_engine").catch(() => undefined);
    await resetAiModels();
  });

  it("goes on by itself, and is one reply", async function () {
    this.timeout(180_000);
    await ask("Write three small functions in Python, please.");
    await waitForReplyDone();
    const text = (await lastReply())!.text;
    await shot("reply-went-on");
    expect(goOns.length).toBe(1);
    // What was whole was kept; the line cut in half was not.
    expect(goOns[0].kept.endsWith("def two():")).toBe(true);
    expect(goOns[0].asked).toContain("code block");
    for (const s of ["def one():", "def two():", "return 2", "def three():", "That is all three."]) {
      expect(text.split(s).length - 1).toBe(1);
    }
    expect(text).not.toMatch(/retu\s*$/m);
    expect(text).not.toContain("```");
    expect(text).not.toContain("length limit");
    expect(await note()).toBe(false);
  });

  it("says so when it still is not finished", async function () {
    this.timeout(180_000);
    goOns.length = 0;
    await ask("Tell me the story that never ends.");
    await waitForReplyDone();
    const text = (await lastReply())!.text;
    await shot("reply-ran-out");
    // Asked a few times, then left as it is.
    expect(goOns.length).toBe(3);
    expect(text).toContain("The first part is here. Part 1 says something");
    expect(text).toContain("Part 3 says something");
    expect(await note()).toBe(true);
    expect(await (await $('[data-testid="reply-ran-out"]')).getText()).toBe("This reply ran out of room before it was finished. Ask for the rest in smaller parts.");
  });

  it("still says so when the conversation is opened again", async function () {
    this.timeout(180_000);
    const press = async (sel: string) => {
      const el = await $(sel);
      await el.waitForExist({ timeout: 60_000 });
      await browser.execute((e) => (e as HTMLElement).click(), el);
    };
    await press('[data-testid="new-chat"]');
    await browser.waitUntil(async () => !(await note()), { timeout: 30_000, timeoutMsg: "the old conversation stayed on screen" });
    await press('button[title^="Conversations"]');
    await press('[data-testid="conversation-item"] [data-testid="conversation-open"]');
    await (await $('[data-testid="reply-ran-out"]')).waitForExist({ timeout: 120_000 });
    // Both questions are there too, in their places, and stay.
    const drawn = () => browser.execute(() => [...document.querySelectorAll('[data-testid="chat-message"]')].map((m) => `${(m as HTMLElement).dataset.role}: ${(m as HTMLElement).dataset.rememberSeq ?? "-"} ${(m as HTMLElement).innerText.replace(/\s+/g, " ").slice(0, 40)}`));
    console.log(`e2e: at once: ${JSON.stringify(await drawn())}`);
    const roles = async () => (await drawn()).map((m) => m.split(":")[0]).join(" ");
    await browser.waitUntil(async () => (await roles()) === "user assistant user assistant", { timeout: 15_000, timeoutMsg: "a question is missing from the conversation opened again" }).catch(async (e) => {
      console.log(`e2e: in the end: ${JSON.stringify(await drawn())}`);
      await shot("reply-ran-out-again");
      throw e;
    });
    await browser.pause(1_500);
    console.log(`e2e: after a moment: ${JSON.stringify(await drawn())}`);
    await shot("reply-ran-out-again");
    expect(await roles()).toBe("user assistant user assistant");
    // Under the one reply that ran out, and not under the one that went on.
    expect((await $$('[data-testid="reply-ran-out"]')).length).toBe(1);
  });
});
