// An AI's picture in a message goes on showing after the app takes in AIs
// and pictures from the person's other devices. That round rebuilds every
// picture; a message on screen holds the address its picture had when it
// was shown, so no address may stop working (seen 12-15: a conversation
// opened just after a start showed a broken image a minute later).
import { ask, shot, waitForChat, waitForReplyDone } from "./_helpers";

const PICTURE = '[data-testid="chat-message"][data-role="assistant"] img.rounded-full';

/** Whether a picture can be shown from this address now. */
const shows = (src: string) =>
  browser.executeAsync((s: string, done: (ok: boolean) => void) => {
    const img = new Image();
    img.onload = () => done(img.naturalWidth > 0);
    img.onerror = () => done(false);
    img.src = s;
  }, src);

describe("an AI's picture stays on screen", () => {
  let src = "";

  it("a reply shows its AI's picture", async () => {
    await waitForChat();
    await ask("Say hello in three words.");
    await waitForReplyDone();
    const img = await $(PICTURE);
    await img.waitForExist({ timeout: 10_000 });
    src = (await img.getAttribute("src")) ?? "";
    console.log(`e2e: the reply's picture is shown from ${src.slice(0, 40)}`);
    // A picture kept by the app (not one built into the page) is the kind
    // the round rebuilds.
    expect(src.startsWith("blob:")).toBe(true);
    expect(await shows(src)).toBe(true);
  });

  it("the picture still shows after pictures arrive from the other devices", async () => {
    await browser.execute(() =>
      (window as any).__TAURI__.event.emit("ai-configs-changed", { updated: 0, added: 0, pictures: 1 }),
    );
    await browser.pause(3000);
    const ok = await shows(src);
    console.log(`e2e: after the round, the message's picture ${ok ? "still shows" : "is broken"}`);
    await shot("ai-picture-after-round");
    expect(ok).toBe(true);
    // The same picture keeps its address: the message was not left behind.
    const now = (await (await $(PICTURE)).getAttribute("src")) ?? "";
    expect(now).toBe(src);
  });
});
