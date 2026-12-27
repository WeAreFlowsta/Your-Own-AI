// "More detail" under a reply: the same question is asked again for a
// fuller answer, for that one turn. The short reply and its question are
// replaced (as any answer-again does), the new reply is longer, the button
// is not offered on it again, and the AI's own length is unchanged: the
// next question is answered short as before.
import { ask, lastReply, shot, waitForChat, waitForReplyDone } from "./_helpers";

const words = (s: string) => s.trim().split(/\s+/).filter(Boolean).length;
const button = () => $('[data-testid="reply-more-detail"]');
const count = (role: string) => browser.execute((r: string) => document.querySelectorAll(`[data-testid="chat-message"][data-role="${r}"]`).length, role);
const turns = () => count("user");
/** Ask, and wait for the reply to THIS question (one more reply than before, finished). */
async function askAndRead(text: string): Promise<string> {
  const before = await count("assistant");
  await ask(text);
  await browser.waitUntil(async () => (await count("assistant")) > before, { timeout: 60_000, timeoutMsg: "no reply began" });
  return (await waitForReplyDone()).text;
}

describe("more detail on a reply", () => {
  it("answers the same question again in full, once", async function () {
    this.timeout(600_000);
    await waitForChat();
    const short = await askAndRead("What is the tallest mountain on Earth?");
    console.log(`e2e: first reply ${words(short)} words`);
    expect(words(short)).toBeGreaterThan(0);
    await (await button()).waitForDisplayed({ timeout: 20_000 });
    const asked = await turns();
    await shot("more-detail-1-short");

    await (await button()).click();
    await browser.waitUntil(async () => { const r = await lastReply(); return !!r && r.text !== short && r.state !== "done"; }, { timeout: 120_000, timeoutMsg: "the short reply was never replaced" });
    const full = (await waitForReplyDone()).text;
    console.log(`e2e: more detail ${words(full)} words`);
    await shot("more-detail-2-full");
    expect(words(full)).toBeGreaterThan(Math.max(words(short) * 1.5, words(short) + 30));
    // Replaced, not added: the same number of questions on the page.
    expect(await turns()).toBe(asked);
    // Not offered again on the fuller reply.
    expect(await (await button()).isExisting()).toBe(false);

    // The AI's own length did not change: the next quick question is short.
    const next = await askAndRead("What is the longest river on Earth?");
    console.log(`e2e: next reply ${words(next)} words`);
    expect(words(next)).toBeLessThan(words(full));
    await (await button()).waitForDisplayed({ timeout: 20_000 });
  });
});
