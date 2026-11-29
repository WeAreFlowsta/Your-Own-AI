// How the Map draws as it grows: made-up subjects and lines are handed to
// the Map's own drawing code in the real window, at sizes from a handful
// to thousands, and for each size the time the layout takes, the frames
// drawn in the three seconds after and the longest gap between two frames
// are printed, with a picture. A measure: it fails only when a size cannot
// be drawn at all. Long: YOAI_E2E_LONG.
import { waitForChat, shot } from "./_helpers";

const SIZES = (process.env.YOAI_E2E_MAP_SIZES || "25,100,300,1000,3000").split(",").map(Number);

describe("the Map at scale", () => {
  it("is measured from a handful of circles to thousands", async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(1_800_000);
    await waitForChat();
    await browser.setTimeout({ script: 300_000 });
    await browser.url("tauri://localhost/your-memory/");
    await browser.waitUntil(async () => browser.execute(() => !!(window as any).__yoaiMap?.draw), { timeout: 60_000, timeoutMsg: "the Map did not come up" });
    await browser.pause(3_000);

    for (const n of SIZES) {
      const r = await browser.execute(async (count: number) => {
        let s = 12345;
        const next = () => (s = (s * 1664525 + 1013904223) % 4294967296);
        const subjects = Array.from({ length: count }, (_, i) => ({
          id: i === 0 ? "about-you" : `s${i}`,
          ids: [i === 0 ? "about-you" : `s${i}`],
          name: i === 0 ? "About you" : `Subject ${i}`,
          nameAccepted: true,
          kind: i === 0 ? "about_you" : "conversation",
          project: i % 5 === 1 ? `p${i % 6}` : null,
          items: 1 + (next() % 40),
          open: 0,
          audience: "all",
          lastKept: 0,
          lastCameUp: null,
          title: null,
          first: null,
          last: null,
        }));
        const links = Array.from({ length: Math.floor(count * 1.2) }, () => {
          const a = next() % count;
          const b = next() % count;
          return { a: subjects[a].id, b: subjects[b].id, times: 1 + (next() % 5) };
        }).filter((l) => l.a !== l.b);
        const projects = Array.from({ length: 6 }, (_, i) => ({ id: `p${i}`, name: `Project ${i}`, items: 10, color: i }));
        const map = (window as any).__yoaiMap;
        const t0 = performance.now();
        map.draw({ subjects, links, projects, unplaced: 0, centerProject: null });
        const layoutMs = performance.now() - t0;
        // Frames over the next three seconds.
        const frames: number[] = [];
        await new Promise<void>((done) => {
          const start = performance.now();
          const tick = (now: number) => {
            frames.push(now);
            if (now - start < 3000) requestAnimationFrame(tick);
            else done();
          };
          requestAnimationFrame(tick);
        });
        let longest = 0;
        for (let i = 1; i < frames.length; i++) longest = Math.max(longest, frames[i] - frames[i - 1]);
        return { layoutMs: Math.round(layoutMs), frames: frames.length, longestGapMs: Math.round(longest), placed: (map.placed() as unknown[]).length, zoom: Number(map.zoom().toFixed(3)), links: links.length };
      }, n);
      console.log(`e2e: map scale | ${n} circles, ${r.links} lines | layout ${r.layoutMs} ms | ${r.frames} frames in 3 s (${(r.frames / 3).toFixed(0)} a second) | longest gap ${r.longestGapMs} ms | zoom ${r.zoom} | placed ${r.placed}`);
      expect(r.placed).toBe(n);
      await browser.pause(4_000);
      await shot(`map-scale-${n}`);
    }
  });
});
