// A project session in a small window asked for a file longer than the room a
// reply has left. The engine cuts the reply at the end of the window, often in
// the middle of the file. The helper has to make room and get the file written in
// parts: before 0.5.2 it ended the turn with "Response truncated by max_tokens",
// or told the model its JSON was broken, which wrote the same long file again
// (a customer's report, 2026-12-30). Read from what the helper keeps on disk and
// from the file itself. Needs the Build helper on this machine (skipped otherwise)
// and a model graded for project work.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b YOAI_E2E_HELPER=<a helper> \
//     node e2e/run.mjs models --spec <this file>
import { homedir } from "node:os";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { invoke, waitForChat, ask, lastReply, resetAiModels, shot } from "./_helpers";

const RUN = Date.now().toString(36);
const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/project-long-file-${RUN}`);
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const WINDOW = Number(process.env.YOAI_E2E_WINDOW ?? 16_384);
const SESSIONS = resolve(import.meta.dirname ?? ".", "../../profile/.your-own-ai-build/sessions", encodeURIComponent(FOLDER));
// Written out, about 45 tokens each: more than a 16k window has left once the tools and this list are in it.
const COUNT = WINDOW > 20_000 ? 400 : 130;
const price = (n: number) => 100 + ((n * 37) % 900);
const REQUEST = `Read items.txt. Then write catalog.py with one line for every item in it, in the same order, each exactly in this form:
ITEMS["item_001"] = {"price": 137, "label": "Item number 001", "in_stock": True, "note": "Listed in the autumn catalog"}
Start the file with ITEMS = {}. Write every line out in full: no loops, and do not read items.txt from the code. All ${COUNT} items have to be in catalog.py.`;
const GO_ON = "Please go on until all the items are in catalog.py.";

/** Everything the helper kept of this folder's sessions, as one text. */
function kept(): string {
  if (!existsSync(SESSIONS)) return "";
  const read = (dir: string): string => readdirSync(dir, { withFileTypes: true }).map((f) => {
    const p = join(dir, f.name);
    if (f.isDirectory()) return read(p);
    return /\.jsonl?$/.test(f.name) && f.name !== "tool_definitions.json" ? readFileSync(p, "utf8") : "";
  }).join("\n");
  return read(SESSIONS);
}
const times = (text: string, what: RegExp) => (text.match(what) ?? []).length;

/** The items in the file with their right price. */
function written(): number {
  const file = join(FOLDER, "catalog.py");
  if (!existsSync(file)) return 0;
  const text = readFileSync(file, "utf8");
  return Array.from({ length: COUNT }, (_, i) => i + 1).filter((n) => {
    const id = String(n).padStart(3, "0");
    return new RegExp(`item_${id}"\\]\\s*=\\s*\\{\\s*"price":\\s*${price(n)}\\b`).test(text);
  }).length;
}

describe("a file longer than a small window has room for", () => {
  let ready = false;
  let model = "";

  before(async function () {
    this.timeout(900_000);
    await waitForChat();
    ready = !!process.env.YOAI_E2E_LONG && (await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false));
    if (!ready) return;
    mkdirSync(FOLDER, { recursive: true });
    writeFileSync(join(FOLDER, "items.txt"), Array.from({ length: COUNT }, (_, i) => `item_${String(i + 1).padStart(3, "0")} price ${price(i + 1)}`).join("\n") + "\n");
    await browser.execute((p: string) => {
      localStorage.setItem("build-binary-path", p);
      localStorage.setItem("agent-view-project", "detailed");
    }, HELPER);
    model = (await invoke<string | null>("get_current_model")) ?? "";
    await invoke("tuning_set", { model, tuning: { context: WINDOW } });
    await invoke("tuning_apply_now", { model });
    await browser.execute(async (file: string) => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { model?: string }[];
      for (const x of ais) x.model = file;
      await store.set("custom-ais", ais);
      await store.save();
    }, model);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    // While the project is still opening, on purpose: a switch made then has to hold.
    await invoke("set_agent_permission_mode", { mode: "all" }).catch(() => {});
    await browser.waitUntil(async () => {
      const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
      return s.running && !!s.sessionId;
    }, { timeout: 240_000, interval: 1_000, timeoutMsg: "the project session never came up" });
  });

  after(async () => {
    if (!ready) return;
    await browser.execute(() => {
      localStorage.removeItem("build-binary-path");
      localStorage.removeItem("agent-view-project");
    }).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await invoke("tuning_set", { model, tuning: {} }).catch(() => {});
    await resetAiModels();
  });

  it("is written in parts, and no reply ends the turn for its length", async function () {
    if (!ready) this.skip();
    this.timeout(10_800_000);
    // The most items the file ever held: a part that is there must not be lost to a later one.
    let most = 0;
    const done = () => browser.waitUntil(async () => { most = Math.max(most, written()); return (await lastReply())?.state === "done"; }, { timeout: 7_200_000, interval: 2_000, timeoutMsg: "the turn never ended" });
    const failed = async () => /max_tokens/i.test(`${(await lastReply())?.text ?? ""}`);
    await ask(REQUEST);
    await done();
    let ended = await failed();
    // A small model can stop with part of the list written: ask it to go on, as a person would.
    for (let n = 0; n < 5 && !ended && written() < COUNT; n++) {
      console.log(`e2e: long file | ${written()} of ${COUNT} items; asking it to go on; the reply ends: ${JSON.stringify(((await lastReply())?.text ?? "").slice(-300))}`);
      await ask(GO_ON);
      await browser.waitUntil(async () => (await lastReply())?.state !== "done", { timeout: 60_000, interval: 250, timeoutMsg: "the next turn never started" });
      await done();
      ended = await failed();
    }
    await shot("project-long-file");
    const text = kept();
    // Dropped and asked for again, or (since 0.5.2) its whole lines kept.
    const dropped = times(text, /too long for the room left, and none of it was kept/g);
    const partKept = times(text, /too long for the room left\. Only its whole lines were sent on/g);
    const broken = times(text, /arguments above contain invalid JSON/g);
    console.log(`e2e: long file | ${model} at ${WINDOW}: ${written()} of ${COUNT} items right, at most ${most}; cut and dropped ${dropped} times, cut and its whole lines kept ${partKept} times (counted in every copy), called broken JSON ${broken} times, ended for its length: ${ended}`);
    console.log(`e2e: long file | the reply: ${JSON.stringify(((await lastReply())?.text ?? "").slice(-700))}`);
    expect(ended).toBe(false);
    expect(broken).toBe(0);
    // The point of the run: a list that fitted in one reply proves nothing.
    expect(dropped + partKept).toBeGreaterThan(0);
    expect(written()).toBeGreaterThanOrEqual(most * 0.9);
    // The model's own slips are not what is tested here: nearly all of it has to be there.
    expect(written()).toBeGreaterThan(COUNT * 0.9);
  });
});
