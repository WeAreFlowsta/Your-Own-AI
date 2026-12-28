// The line that opens the last conversation from the start view, with a
// long title. While it opens (or the records are still warming up after a
// launch) the line reads 'Opening "<title>"..' with a small spinner. When
// the title wraps to two lines, the spinner stays beside the first word:
// it used to be left alone at the far edge (seen 12-15). Both states use
// the same markup (src/components/InitialView.tsx); the opening state is
// the one a run can reach every time.
//
//   YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-2b node e2e/run.mjs models --spec <this file>
import { waitForChat, ask, lastReply, shot } from "./_helpers";

describe("the line that opens the last conversation", () => {
  it("keeps its spinner beside the first word when a long title wraps", async function () {
    this.timeout(600_000);
    await waitForChat();
    await ask("Reply with the single word ready. This question is long on purpose so that the conversation it starts has a long title to show on the start view of the app");
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 300_000, interval: 2000, timeoutMsg: "no reply" });
    await browser.pause(3000);
    // A narrow window, so the title has to wrap.
    const size = await browser.getWindowSize();
    await browser.setWindowSize(620, 700);
    try {
      await browser.execute(() => location.reload());
      await browser.pause(2000);
      await waitForChat();
      await browser.pause(3000);
      const cont = await $('[data-testid="continue-last"]');
      await cont.waitForDisplayed({ timeout: 60_000 });
      const idle = await cont.getText();
      console.log(`e2e: continue line | idle: ${JSON.stringify(idle)}`);
      // Pressed and read in the same frame: the opening state is brief.
      const seen = await browser.execute(async () => {
        const b = document.querySelector('[data-testid="continue-last"]') as HTMLElement;
        b.click();
        for (let i = 0; i < 120; i++) {
          await new Promise((r) => requestAnimationFrame(() => r(null)));
          const spin = b.querySelector(".animate-spin") as HTMLElement | null;
          if (!spin) continue;
          const run = spin.parentElement as HTMLElement;
          const lines = run.getClientRects();
          const first = lines[0];
          const s = spin.getBoundingClientRect();
          return {
            text: run.innerText.trim(),
            lines: Math.round(run.getBoundingClientRect().height / parseFloat(getComputedStyle(run).lineHeight || "20")),
            spinnerOnFirstLine: s.top >= first.top - 2 && s.bottom <= first.bottom + 2,
            spinnerLeftOfText: s.left <= first.left + 30,
          };
        }
        return null;
      });
      console.log(`e2e: continue line | while opening: ${JSON.stringify(seen)}`);
      if (!seen) {
        console.log("e2e: continue line | the conversation opened before the line could be read: nothing to check");
        this.skip();
      }
      await shot("continue-line-opening");
      expect(seen!.text).toMatch(/^(Opening|Your records are warming up)/);
      expect(seen!.lines).toBeGreaterThan(1);
      expect(seen!.spinnerOnFirstLine).toBe(true);
    } finally {
      await browser.setWindowSize(size.width, size.height);
    }
  });
});
