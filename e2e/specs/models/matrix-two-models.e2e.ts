// The truth matrix's leg for two models ready at once, on this computer:
// it says whether a second model is kept beside the one in hand here and
// on what figures; when it is, what the second model really took against
// what was predicted, a reply from each with no load between, and the
// second model giving its memory back when asked. A computer with no room
// for two says so, and that is not a failure. Run it where two small
// models fit (FLOWSTA_CPU_ONLY=1 on a computer whose card cannot hold two)
// to see the whole leg. Long: YOAI_E2E_LONG.
import { invoke, runMatrixLeg } from "./_helpers";

describe("the truth matrix's two-models leg", () => {
  it("reports the decision and its figures, and no failure", async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(1_900_000);
    await browser.waitUntil(async () => !!(await invoke<string | null>("get_current_model").catch(() => null)), { timeout: 300_000, timeoutMsg: "no model loaded" });
    const { lines, error } = await runMatrixLeg("two-models");
    for (const l of lines) if (l.trim()) console.log(`e2e: two models | ${l.slice(0, 260)}`);
    expect(error ?? null).toBeNull();
    const text = lines.join("\n");
    expect(text).toContain("Two models ready at once");
    // One of the two outcomes, said plainly.
    const beside = /loaded beside in [\d.]+ s at \d+ tokens of room; predicted [\d.]+ GB, measured [\d.]+ GB/.test(text);
    const swapped = /does NOT fit beside .* the models are swapped, as before/.test(text);
    expect(beside || swapped).toBe(true);
    if (beside) {
      expect(text).toMatch(/a reply from each, twice over, no load between: \d+, \d+, \d+, \d+ ms/);
      expect(text).toMatch(/asked for the room back: .* unloaded, .* still in hand/);
    }
    expect(text).toMatch(/"kind":"two_models"/);
    expect(lines.filter((l) => l.trim().startsWith("two models:"))).toEqual([]);
    expect(text).toContain("MATRIX COMPLETE - all checks passed");
    // The matrix leaves no model in the second seat.
    expect((await invoke<{ seat: number }[]>("get_loaded_models")).filter((m) => m.seat === 1)).toEqual([]);
  });
});
