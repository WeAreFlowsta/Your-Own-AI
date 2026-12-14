// Up and Down in the message field step through what the person sent in
// the open conversation, and Down past the newest puts back what the field
// held. Runs with the installed models (npm run e2e:models): two short
// messages are sent, then the keys are pressed in the real field.
import { shot, waitForChat, ask, waitForReplyDone, typeInto } from "./_helpers";

const FIRST = "Reply with the single word one.";
const SECOND = "Reply with the single word two.";

/** The field's words, as a person reads them. */
const field = () =>
  browser.execute(() => ((document.querySelector('[data-testid="chat-input"]') as HTMLElement).innerText ?? "").replace(/​/g, "").replace(/\n+$/, ""));

/** One key in the field, then the field once it has settled on `want`. */
async function press(key: "ArrowUp" | "ArrowDown", want: string) {
  await browser.execute((k: string) => {
    const el = document.querySelector('[data-testid="chat-input"]') as HTMLElement;
    el.focus();
    el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
  }, key);
  await browser.waitUntil(async () => (await field()) === want, { timeout: 5_000, timeoutMsg: `after ${key} the field never read "${want}" (it reads "${await field()}")` });
}

describe("the message field remembers what was sent", () => {
  it("steps back and forward through this conversation's messages", async () => {
    await waitForChat();
    await ask(FIRST);
    await waitForReplyDone();
    await ask(SECOND);
    await waitForReplyDone();
    await browser.waitUntil(async () => (await field()) === "", { timeout: 10_000, timeoutMsg: "the field was not empty after sending" });

    await press("ArrowUp", SECOND);
    await shot("input-history-1-up");
    await press("ArrowUp", FIRST);
    // The oldest: Up again stays on it.
    await press("ArrowUp", FIRST);
    await press("ArrowDown", SECOND);
    // Past the newest: the field is empty again, and the placeholder is back.
    await press("ArrowDown", "");
    await shot("input-history-2-empty-again");
    // Down in an empty field does nothing.
    await press("ArrowDown", "");
  });

  it("keeps a one-line draft and gives it back", async () => {
    await typeInto("chat-input", "half a thought");
    await press("ArrowUp", SECOND);
    await press("ArrowDown", "half a thought");
    await shot("input-history-3-draft-back");
  });

  it("leaves the arrows to the caret in a draft of several lines", async () => {
    await typeInto("chat-input", "line one\nline two");
    await press("ArrowUp", "line one\nline two");
    // A recalled message that is then edited is a draft: Down does not step.
    await typeInto("chat-input", "");
    await press("ArrowUp", SECOND);
    await typeInto("chat-input", `${SECOND} And say why.`);
    await press("ArrowDown", `${SECOND} And say why.`);
    await typeInto("chat-input", "");
  });
});
