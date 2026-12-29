// A reply that is all thinking and no answer is asked once more with
// thinking off, and the person sees the answer (board Y103: a small model
// once left a bubble with only "Show Thoughts").
//
// A stand-in server in this process plays the model: its first reply to
// the question is a thought and nothing else; asked again with the app's
// "give the answer itself" line, it answers. Chat is put on "Your server"
// so the question goes there.
import http from "node:http";
import { ask, invoke, invokeLong, lastReply, waitForChat, waitForReplyDone } from "./_helpers";

const PORT = 18573;
const MODEL = "stand-in-thinker";
const QUESTION = "What is the capital of France?";
const SECOND_ASK = "Give the answer itself now";
/** Each chat call that carried the question: was it the second ask? */
const asked: { second: boolean }[] = [];
let server: http.Server | undefined;

function startStandIn() {
  server = http.createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      const path = (req.url ?? "").split("?")[0];
      const json = (code: number, v: unknown) => { res.writeHead(code, { "content-type": "application/json" }); res.end(JSON.stringify(v)); };
      if (path === "/v1/models") return json(200, { object: "list", data: [{ id: MODEL, object: "model" }] });
      if (path === "/props") return json(200, { default_generation_settings: { n_ctx: 8192 } });
      if (path !== "/v1/chat/completions") return json(404, { error: { message: "not found" } });
      let stream = false;
      try { stream = JSON.parse(body || "{}").stream === true; } catch { /* not JSON */ }
      let say = "ready";
      if (body.includes("capital of France")) {
        const second = body.includes(SECOND_ASK);
        asked.push({ second });
        say = second ? "Paris is the capital of France." : "<think>They ask about France. I should work out which city it is.</think>";
      }
      if (stream) {
        res.writeHead(200, { "content-type": "text/event-stream" });
        res.write(`data: ${JSON.stringify({ choices: [{ index: 0, delta: { role: "assistant", content: say } }] })}\n\n`);
        res.write(`data: ${JSON.stringify({ choices: [{ index: 0, delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 5, completion_tokens: 6, total_tokens: 11 } })}\n\n`);
        return res.end("data: [DONE]\n\n");
      }
      json(200, { choices: [{ index: 0, message: { role: "assistant", content: say }, finish_reason: "stop" }], usage: { prompt_tokens: 5, completion_tokens: 6, total_tokens: 11 } });
    });
  });
  return new Promise<void>((done) => server!.listen(PORT, "::", done));
}

async function place(value: string | null) {
  await browser.execute(async (v: string | null) => {
    const store = await (window as any).__TAURI__.store.load("settings.json");
    for (const k of ["routingPlaceEveryday", "routingPlaceHard"]) {
      if (v === null) { localStorage.removeItem(k); await store.delete(k); } else { localStorage.setItem(k, v); await store.set(k, v); }
    }
    await store.save();
  }, value);
}

describe("a reply that is all thinking", () => {
  before(async () => {
    await startStandIn();
  });
  after(async () => {
    await place(null).catch(() => undefined);
    await Promise.race([invoke("remove_external_engine").catch(() => undefined), new Promise((r) => setTimeout(r, 5_000))]);
    server?.close();
  });

  it("is asked once more with thinking off, and the answer is what shows", async function () {
    this.timeout(600_000);
    await waitForChat();
    const info = await invokeLong<{ healthy: boolean; models: string[] }>("set_external_engine", { url: `http://127.0.0.1:${PORT}` }, 300_000);
    expect(info.healthy).toBe(true);
    await place("server");
    await browser.pause(1_000);
    await ask(QUESTION);
    await waitForReplyDone(300_000);
    const reply = (await lastReply())?.text ?? "";
    console.log(`e2e: thoughts only | calls ${JSON.stringify(asked)} | reply ${JSON.stringify(reply.slice(-200))}`);
    expect(asked.length).toBe(2);
    expect(asked[0].second).toBe(false);
    expect(asked[1].second).toBe(true);
    expect(reply).toContain("Paris is the capital of France.");
    expect(reply).not.toContain("internal reasoning");
  });
});
