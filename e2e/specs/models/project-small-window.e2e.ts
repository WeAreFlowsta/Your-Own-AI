// A project session in a 16k window, filled by reading files until the helper
// sums up the work to go on. What it is given to sum up must hold what the
// person asked and what was read: with neither, a model writes about work
// nobody asked for (a customer's report, 2026-12-30: a made-up weekly report in
// place of a backup). Read from the request the helper keeps on disk, so the
// check does not hang on what the model answers. Needs the Build helper on this
// machine (skipped otherwise) and a model graded for project work.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b YOAI_E2E_HELPER=<a helper> \
//     node e2e/run.mjs models --spec <this file>
import { homedir } from "node:os";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { invoke, waitForChat, ask, lastReply, resetAiModels, shot } from "./_helpers";

const RUN = Date.now().toString(36);
const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/project-small-window-${RUN}`);
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const WINDOW = Number(process.env.YOAI_E2E_WINDOW ?? 16_384);
// The app under test runs with the scratch profile as its home folder.
const SESSIONS = resolve(import.meta.dirname ?? ".", "../../profile/.your-own-ai-build/sessions", encodeURIComponent(FOLDER));
// Enough to fill the window: five files take a 16k one over its line.
const FILES = ["orders", "stock", "people", "prices", "routes", "bills", "carts", "sites", "teams", "tasks"].slice(0, WINDOW > 20_000 ? 10 : 5);
const REQUEST = `Read these files one at a time, in this order: ${FILES.map((f) => `${f}.py`).join(", ")}. Change nothing. Then tell me the value of LIMIT in each.`;

const GO_ON = "Please go on until all of them are read, then give me every value.";

type Item = Record<string, unknown>;
// `tools` is left out of the file when none were sent.
type Request = { created_at: string; chat_history: Item[]; tools?: unknown[]; summary: string | null; error: string | null };

/** Every summary request the helper kept for this folder, oldest first. */
function requests(): Request[] {
  if (!existsSync(SESSIONS)) return [];
  const found: Request[] = [];
  for (const session of readdirSync(SESSIONS)) {
    const dir = join(SESSIONS, session, "compaction_requests");
    if (!existsSync(dir)) continue;
    for (const f of readdirSync(dir)) {
      try { found.push(JSON.parse(readFileSync(join(dir, f), "utf8"))); } catch { /* still being written */ }
    }
  }
  return found.sort((a, b) => a.created_at.localeCompare(b.created_at));
}
const words = (i: Item) => JSON.stringify(i.content ?? "");

/** What a summary request was given, without the instruction that ends it. */
function given(r: Request) {
  const items = r.chat_history.slice(0, -1);
  return {
    // In the person's own message, however often the session was summed up or told to go on: a summary's
    // account of it drifts, and each further summary is made from the last one's.
    asked: items.some((i) => words(i).includes("Change nothing. Then tell me the value of LIMIT") && !words(i).includes("being continued from a previous conversation")),
    read: items.filter((i) => (i.role ?? i.type) === "tool_result").reduce((n, i) => n + words(i).length, 0),
  };
}

/** The lines that are about one file, each with that file's number. */
const linesOnOneFile = (text: string) => text.split("\n").flatMap((line) => {
  const named = FILES.map((f, n) => ({ f, n })).filter(({ f }) => new RegExp(`\\b${f}\\.py\\b`, "i").test(line));
  return named.length === 1 ? [{ line, ...named[0] }] : [];
});

/** LIMIT values given for a file that are not the file's: made up, or another file's. */
const madeUp = (text: string) => linesOnOneFile(text).flatMap(({ line, f, n }) => {
  const value = line.match(/LIMIT\W{0,12}(\d{3,4})\b/)?.[1] ?? line.match(/\.py\W*[\t|]\W*(\d{3,4})\b/)?.[1];
  return value && Number(value) !== (n + 2) * 137 ? [`${f}.py ${value}`] : [];
});

/** Files a summary says hold no LIMIT. All of them do. */
const saidMissing = (text: string) => linesOnOneFile(text).filter(({ line }) => /\bno `?LIMIT\b|\|\s*none\b|:\s*none\b|not found/i.test(line)).map(({ f }) => f);

describe("a project session that fills a small window", () => {
  let ready = false;
  let model = "";

  before(async function () {
    this.timeout(900_000);
    await waitForChat();
    ready = !!process.env.YOAI_E2E_LONG && (await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false));
    if (!ready) return;
    mkdirSync(FOLDER, { recursive: true });
    FILES.forEach((f, n) => {
      const body = Array.from({ length: 110 }, (_, i) => `def ${f}_step_${i}(value):\n    """Step ${i} of ${f}."""\n    return value + ${i * (n + 3)}\n`);
      body.splice(55, 0, `LIMIT = ${(n + 2) * 137}\n`);
      writeFileSync(resolve(FOLDER, `${f}.py`), body.join("\n"));
    });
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

  it("sums up from what was asked and what was read", async function () {
    if (!ready) this.skip();
    this.timeout(7_200_000);
    await ask(REQUEST);
    // A summary made from nothing ends the wait: the rest of the turn adds nothing.
    // An hour a turn: at 32k, on a computer that holds the model partly in memory, one summary took six minutes, and
    // a small model reads files again after it (12-31: the turn was still working when 25 minutes ran out).
    const ended = () => browser.waitUntil(async () => requests().some((r) => !given(r).asked) || (await lastReply())?.state === "done", { timeout: 3_600_000, interval: 2_000, timeoutMsg: "the turn never ended" });
    await ended();
    // A small model can say "on to the next file" and end its turn there: ask it to go on, as a person would,
    // until the window has filled once and every value is in an answer.
    const values = FILES.map((_, n) => String((n + 2) * 137));
    const answered = async () => { const t = ((await lastReply())?.text ?? "").slice(-1500); return values.filter((v) => t.includes(v)).length; };
    for (let n = 0; n < 4 && (requests().length === 0 || (await answered()) < values.length) && !requests().some((r) => !given(r).asked || r.error); n++) {
      console.log(`e2e: small window | asking it to go on; ${requests().length} summaries so far, the reply ends: ${JSON.stringify(((await lastReply())?.text ?? "").slice(-300))}`);
      await ask(GO_ON);
      await browser.waitUntil(async () => (await lastReply())?.state !== "done", { timeout: 60_000, interval: 250, timeoutMsg: "the next turn never started" });
      await ended();
    }
    await shot("project-small-window");
    const all = requests();
    const reply = await lastReply();
    console.log(`e2e: small window | ${model} at ${WINDOW}: ${all.length} summaries; the reply: ${JSON.stringify((reply?.text ?? "").slice(-700))}`);
    console.log(`e2e: small window | ${await answered()} of ${values.length} values in the answer`);
    all.forEach((r, n) => {
      console.log(`e2e: small window | summary ${n + 1}: given ${r.chat_history.map((i) => `${i.role ?? i.type}:${words(i).length}`).join(" ")}, ${r.tools?.length ?? 0} tools; error ${JSON.stringify(r.error)}`);
      console.log(`e2e: small window | summary ${n + 1} says: ${JSON.stringify((r.summary ?? "").slice(0, 900))}`);
    });
    const wrong = madeUp((reply?.text ?? "").slice(-1500));
    all.forEach((r, n) => {
      const invented = madeUp(r.summary ?? "");
      const missing = saidMissing(r.summary ?? "");
      if (invented.length || missing.length) console.log(`e2e: small window | WRONG in summary ${n + 1}: made up ${JSON.stringify(invented)}, called missing ${JSON.stringify(missing)}`);
    });
    if (wrong.length) console.log(`e2e: small window | WRONG in the answer: ${JSON.stringify(wrong)}`);
    // The point of the run: a window that never filled proves nothing.
    expect(all.length).toBeGreaterThan(0);
    // A slow computer reading a full window is working, not stuck.
    expect(reply?.text ?? "").not.toContain("Stopped: nothing came from the model");
    for (const r of all) {
      expect(given(r).asked).toBe(true);
      expect(given(r).read).toBeGreaterThan(2_000);
      expect(r.summary ?? "").toMatch(/LIMIT/);
      // Read in part is not the same as not there, and a file not opened has no value to give.
      expect(madeUp(r.summary ?? "")).toEqual([]);
      expect(saidMissing(r.summary ?? "")).toEqual([]);
    }
    expect(wrong).toEqual([]);
  });
});
