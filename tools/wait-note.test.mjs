// The tray's "Background work is still waiting" note can be closed, and
// stays away while the reason is the same (src/utils/machine.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { waitNote } from "../src/utils/machine.ts";

test("never closed: the note shows", () => {
  assert.deepEqual(waitNote("on battery", null), { show: true, closedFor: null });
});

test("closed while on battery: it stays away while still on battery", () => {
  assert.deepEqual(waitNote("on battery", "on battery"), { show: false, closedFor: "on battery" });
});

test("the reason changes: the note is said again, and the close no longer stands", () => {
  assert.deepEqual(waitNote("memory is short", "on battery"), { show: true, closedFor: null });
});

test("waiting for the person to step away has no named reason, and can be closed too", () => {
  assert.deepEqual(waitNote("", ""), { show: false, closedFor: "" });
});
