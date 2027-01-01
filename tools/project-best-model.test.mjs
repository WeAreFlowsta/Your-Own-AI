// "Best model for this project": what the row says and offers.
import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";

registerHooks({
  resolve: (name, context, next) => {
    if (name.startsWith("@tauri-apps/")) return { url: "data:text/javascript,export const invoke=()=>{}", shortCircuit: true };
    return next(name.startsWith("./") && !/\.\w+$/.test(name) ? `${name}.ts` : name, context);
  },
});
const { bestModelRow } = await import("../src/utils/projectModel.ts");

const none = { kind: "none" };
const get = { kind: "get", filename: "Big.gguf", label: "Big 30B", sizeGb: 18.04 };
const row = (model, best, door = none) => bestModelRow({ id: "1", name: "Reeves", model }, best, door, (f) => f.replace(".gguf", ""));

test("an AI set to a weaker model here is offered the better one, by its name", () => {
  const r = row("Small.gguf", "Good.gguf", get);
  assert.deepEqual([r.tech, r.act.kind, r.act.label, r.act.file], ["Good · on this computer", "use", "Use with Reeves", "Good.gguf"]);
});

test("one that uses it already: said, and no button", () => {
  assert.deepEqual(row("good.gguf", "Good.gguf"), { says: "Reeves uses it here.", tech: "Good · on this computer" });
  assert.equal(row("auto:offline", "Good.gguf").says, "Reeves uses it here.");
  assert.equal(row("auto:my-hardware", "Good.gguf").says, "Reeves uses it here.");
  assert.equal(row("auto:online-offline", "Good.gguf").says, "Reeves uses it here when working offline.");
});

test("a better one to download, one on its way, and one there is no room for", () => {
  assert.deepEqual([row("auto:offline", null, get).tech, row("Good.gguf", "Good.gguf", get).act.label], ["Big 30B · 18.0 GB to download", "Download"]);
  assert.equal(row("auto:offline", null, { kind: "getting", label: "Big 30B" }).act, undefined);
  assert.match(row("auto:offline", null, { kind: "no-space", label: "Big 30B", needGb: 24 }).says, /24 GB/);
});

test("nothing to say: no AI, one on an online model or a server, or nothing that fits", () => {
  assert.equal(bestModelRow(null, "Good.gguf", get, String), null);
  for (const m of ["online:x", "external:x"]) assert.equal(row(m, "Good.gguf", get), null);
  assert.equal(row("auto:offline", null), null);
});
