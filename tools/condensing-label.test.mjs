// The step while a project session condenses (src/utils/condensingLabel.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { condensingLabel } from "../src/utils/condensingLabel.ts";

test("how much is read, then that it is writing", () => {
  const base = "Condensing its working notes to keep going";
  assert.equal(condensingLabel(), base);
  assert.equal(condensingLabel(NaN), base);
  assert.equal(condensingLabel(0.07), `${base} · 7% read`);
  assert.equal(condensingLabel(0.98), `${base} · 98% read`);
  assert.equal(condensingLabel(1), `${base} · writing them up`);
});
