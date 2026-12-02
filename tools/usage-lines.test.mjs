// The usage lines say what the service says: when the allowance starts
// again is the service's own date, not "the 1st", and amounts keep their
// cents when they have them.
import test from "node:test";
import assert from "node:assert/strict";
import { dollars, formatUsage, includedLine, resetsLine, overageCap } from "../src/utils/usagePrefs.ts";

const base = { month: "2026-12-09", tier: "power", cost_usd: 12.5, allowance_usd: 63, plan_usd: 60, overage_usd: 0, overage_opt_in: false, requests: 40 };

test("amounts are whole when they are whole, and keep their cents when they are not", () => {
  assert.equal(dollars(63), "$63");
  assert.equal(dollars(18.33), "$18.33");
  assert.equal(dollars(183.330001), "$183.33");
});

test("the included line says where the amount comes from, in dollars", () => {
  assert.equal(includedLine(base), "$63 included each month (your $60 plan plus $3)");
  assert.equal(includedLine({ ...base, tier: "pro", allowance_usd: 20, plan_usd: 20 }), "$20 included each month (your $20 plan)");
  assert.equal(includedLine({ ...base, tier: "ultra", allowance_usd: 220, plan_usd: 200 }), "$220 included each month (your $200 plan plus $20)");
  assert.equal(includedLine({ ...base, allowance_usd: 18.33, plan_usd: 0 }), "$18.33 included each month");
});

test("when the allowance starts again is the service's date, and no date is claimed without one", () => {
  assert.equal(resetsLine({ ...base, resets: "on 9 December" }), "resets on 9 December");
  assert.equal(resetsLine({ ...base, resets: "on the 1st" }), "resets on the 1st");
  assert.equal(resetsLine(base), "resets each period");
});

test("the overage cap is the service's, 100 dollars when it gives none", () => {
  assert.equal(overageCap({ ...base, overage_cap_usd: 250 }), "$250");
  assert.equal(overageCap(base), "$100");
});

test("the usage line states used, included and over", () => {
  assert.equal(formatUsage(base), "$12.50 used · $63 included");
  assert.equal(formatUsage({ ...base, cost_usd: 102.13 }), "$102.13 used · $63 included · $39.13 over");
});
