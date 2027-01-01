import assert from "node:assert/strict";
import test from "node:test";
import { editedIn } from "../src/utils/projectChanges.ts";

const step = (action) => ({ id: "s", type: "action", action: { toolCallId: "t", label: "", status: "completed", ...action } });

test("the files a turn's steps edited, with their lines when those are known", () => {
  const log = [
    step({ kind: "read", locations: ["/p/a.txt"] }),
    step({ kind: "edit", diff: { path: "/p/b.txt", added: 3, removed: 1 }, locations: ["/p/b.txt"] }),
    step({ kind: "edit", locations: ["/p/c.txt"] }),
    step({ kind: "edit", status: "failed", diff: { path: "/p/d.txt", added: 1, removed: 0 } }),
    step({ kind: "execute", locations: ["/p/e.txt"] }),
    { id: "n", type: "narration", text: "Done." },
  ];
  assert.deepEqual(editedIn(log), [
    { path: "/p/b.txt", added: 3, removed: 1 },
    { path: "/p/c.txt", added: null, removed: null },
  ]);
});
