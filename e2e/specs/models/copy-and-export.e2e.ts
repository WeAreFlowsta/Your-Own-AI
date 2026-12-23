// An answer can be copied, and a conversation exported as plain text with
// a saved line that says where it went (a field report, 2026-12-23: "I
// want to copy, export or save the answer"; "can you also add .txt").
import { existsSync, readFileSync, rmSync } from "node:fs";
import { waitForChat, ask, waitForReplyDone, shot } from "./_helpers";

describe("copy an answer, export as plain text", () => {
  it("the Copy button answers, and a .txt export is saved and said so", async function () {
    this.timeout(600_000);
    await waitForChat();
    await ask("Reply with one short sentence about lighthouses, with one word in **bold**.");
    await waitForReplyDone();

    const copy = await $('[data-testid="chat-message"][data-role="assistant"] [data-testid="copy-answer"]');
    await copy.waitForDisplayed({ timeout: 20_000 });
    await copy.click();
    await browser.waitUntil(async () => (await copy.getAttribute("aria-label")) !== null && /Copied/.test(await copy.getText()), { timeout: 5_000, timeoutMsg: "the Copy button never said Copied" });
    await shot("copy-answer");

    // The way a person gets there: Conversations, All conversations, the
    // conversation, its record.
    const press = async (sel: string) => {
      const el = await $(sel);
      await el.waitForExist({ timeout: 60_000 });
      await browser.execute((e) => (e as HTMLElement).click(), el);
    };
    const where = async (label: string) => console.log(`e2e: ${label}: ${await browser.execute(() => location.pathname)}`);
    await press('button[title^="Conversations"]');
    await press('[data-testid="conversations-all"]');
    await browser.waitUntil(async () => (await browser.execute(() => location.pathname)) === "/conversations/", { timeout: 30_000, timeoutMsg: "never reached the Conversations page" });
    await (await $('[data-testid="conversations-row"]')).waitForExist({ timeout: 120_000 });
    await where("at the list");
    await press('[data-testid="conversations-row"] [data-testid="conversations-open"]');
    await browser.pause(3000);
    await where("after opening the row");
    await shot("after-open-row");
    await (await $('[data-testid="record-conversation"][data-open="1"]')).waitForExist({ timeout: 120_000 });
    await shot("record-page");
    await press('button[title^="Export this conversation"]');
    const txt = await $('[data-testid="export-format-txt"]');
    await txt.waitForDisplayed({ timeout: 10_000 });
    await txt.click();
    await shot("export-dialog");
    const go = await $('//button[normalize-space()="Export"]');
    await go.click();
    const status = await $('[data-testid="export-status"][data-saved="yes"]');
    await status.waitForDisplayed({ timeout: 60_000 });
    const line = await status.getText();
    console.log(`e2e: export line: ${line.replace(/\n/g, " | ")}`);
    await expect($('[data-testid="export-show-in-folder"]')).toBeDisplayed();
    await shot("export-saved");
    const path = (line.match(/Saved to (.+?\.txt)/) ?? [])[1] ?? "";
    expect(path.endsWith(".txt")).toBe(true);
    expect(existsSync(path)).toBe(true);
    const body = readFileSync(path, "utf8");
    console.log(`e2e: export file ${body.length} chars; marks left: ${/\*\*|^#{1,6} /m.test(body)}`);
    expect(/\*\*|^#{1,6} /m.test(body)).toBe(false);
    expect(body.length).toBeGreaterThan(40);
    rmSync(path); // the run's own file
  });
});
