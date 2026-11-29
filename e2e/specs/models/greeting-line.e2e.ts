// A personality's line on answering a greeting is given only when the
// person's message is a greeting. Asked a plain question, the model is not
// sent that line and does not answer a greeting nobody gave; greeted, it is
// sent the line. Read from the request the app actually sent.
import { waitForChat, ask, waitForReplyDone, lastReply } from "./_helpers";

const BASE = "http://127.0.0.1:11435/internal";
type Sent = { messages?: { role: string; content: unknown }[] };
const systemOf = (request: Sent) =>
  (request.messages ?? [])
    .filter((m) => m.role === "system")
    .map((m) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content)))
    .join("\n");
const lastSent = async () => ((await (await fetch(`${BASE}/last-chat-request`)).json()) as { request: Sent }).request;

describe("a personality's greeting line", () => {
  it("is not sent with a plain question, and the reply does not answer a greeting", async function () {
    this.timeout(600_000);
    await waitForChat();
    for (const question of ["In one sentence, what is a tide?", "Name three colors of the rainbow, one per line."]) {
      await ask(question);
      await waitForReplyDone();
      const system = systemOf(await lastSent());
      expect(system.length).toBeGreaterThan(200);
      expect(system.toLowerCase()).not.toContain("how are you");
      const reply = ((await lastReply())?.text ?? "").trim();
      console.log(`e2e: greeting line | question | ${JSON.stringify(reply.slice(0, 90))}`);
      // (The text read from the page begins with the reply's own buttons.)
      expect(reply).not.toMatch(/how are you\?|i am (functioning|well|fine|doing)|i'm (well|fine|doing well)/i);
    }
  });

  it("is sent when the person greets", async function () {
    this.timeout(600_000);
    await ask("Hi, how are you?");
    await waitForReplyDone();
    const system = systemOf(await lastSent());
    expect(system).toContain('To "how are you"');
    console.log(`e2e: greeting line | greeted | ${JSON.stringify(((await lastReply())?.text ?? "").trim().slice(0, 90))}`);
  });
});
