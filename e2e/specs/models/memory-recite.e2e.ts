// A reply that only says back what memory already holds is not kept again.
// Something is settled and kept; later, in another conversation, the
// person asks about it and the AI answers from memory. The keeping job
// then looks at that exchange too: whatever the model makes of it, no
// second item saying the same thing is kept. Needs a model.
import { waitForChat, ask, waitForReplyDone, invoke, lastReply } from "./_helpers";

const BASE = "http://127.0.0.1:11435/internal";
async function pass(): Promise<any> {
  const res = await fetch(`${BASE}/memory-keeping?force=1`, { method: "POST" });
  const answer = await res.json();
  if (!res.ok || answer?.error) throw new Error(`memory-keeping: ${JSON.stringify(answer?.error ?? res.status)}`);
  return answer.report;
}
async function passWhenQueued(): Promise<any> {
  let report = await pass();
  for (let i = 0; i < 10 && !report.ran && report.whyNot === "no new exchange waits"; i++) {
    await browser.pause(3000);
    report = await pass();
  }
  return report;
}
type Item = { id: string; text: string; savedBy: string; item: { state: string } };
const current = async () => (await invoke<Item[]>("memory_items")).filter((i) => i.item.state === "current" || i.item.state === "open");
const QUESTIONS = ["What is the free delivery threshold?", "Remind me, from what order size is delivery free?", "And what do orders under that pay for delivery?"];

describe("a reply that recites memory is not kept again", () => {
  it("keeps what was settled", async function () {
    this.timeout(900_000);
    await waitForChat();
    await ask("We have decided: from Monday March 9, delivery is free for orders over $60, and orders under $60 keep the $6 delivery fee. Please confirm in one short sentence.");
    await waitForReplyDone(300_000);
    const report = await passWhenQueued();
    console.log(`e2e: recite | first pass: ${JSON.stringify(report.exchanges ?? report)}`);
    const kept = await current();
    console.log(`e2e: recite | kept: ${JSON.stringify(kept.map((i) => i.text))}`);
    // Whether the model keeps it is its own call; with nothing kept there
    // is nothing to recite, and the rest has nothing to hold.
    if (kept.length === 0) this.skip();
  });

  for (const [n, question] of QUESTIONS.entries()) {
    it(`asked about it later (${n + 1}), nothing more is kept`, async function () {
      this.timeout(900_000);
      const before = await current();
      if (before.length === 0) this.skip();
      await browser.execute(() => location.reload());
      await browser.pause(2000);
      await waitForChat();
      await ask(question);
      await waitForReplyDone(300_000);
      console.log(`e2e: recite | the reply: ${JSON.stringify(((await lastReply())?.text ?? "").slice(-260))}`);
      const report = await passWhenQueued();
      console.log(`e2e: recite | pass ${n + 1}: ${JSON.stringify(report.exchanges ?? report)}`);
      const after = await current();
      console.log(`e2e: recite | items now: ${JSON.stringify(after.map((i) => i.text))}`);
      expect(after.length).toBe(before.length);
    });
  }
});
