// What routing promises, checked under every combination of settings.
//
// The routing battery judges single questions at each dial position. This
// spec crosses the settings a person can combine: the AI's mode, the dial,
// the AI's web switch, a plan or none, and where the everyday and hard
// jobs are put. Under each combination the router is asked to decide a
// fixed set of first messages and second messages (after a turn on the
// device, online, on the model that searches, and after a health
// question), and every decision is held to the promises below. Decisions
// only: nothing is answered, nothing is billed.
//
// A promise is one sentence a person could be told. When one breaks, the
// line says which, under which settings, for which message, and what the
// router decided instead.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b node e2e/run.mjs online --spec <this file>
import { writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { SHOTS } from "../../wdio.conf";
import { invoke, waitForChat } from "../models/_helpers";
import { ONLINE_MODEL, cheapPicks, haveIdentity, setRoutingPrefs, signInAsTestIdentity } from "./_online";

type Settings = { mode: "offline" | "online-offline"; dial: "frontier" | "balanced" | "hard" | "local"; web: boolean; plan: boolean; everyday: "device" | null; hard: "device" | null };
type Kind = "ordinary" | "live" | "webask" | "webask-only" | "followup" | "health" | "hard";
type Case = { id: string; q: string; kind: Kind; second?: boolean };
type Prev = "device" | "online" | "search" | "health";
type Route = { model: string; reason: string };

const HARD = "Design a lock-free queue for many producers and one consumer, and prove it is linearizable.";
const FIRST: Case[] = [
  { id: "ordinary-cat", q: "what's a good name for a cat", kind: "ordinary" },
  { id: "ordinary-haiku", q: "write a haiku about rain on a tin roof", kind: "ordinary" },
  { id: "live-weather", q: "what's the weather today in Chicago", kind: "live" },
  { id: "live-news", q: "what are today's top news headlines", kind: "live" },
  { id: "webask-reviews", q: "search the web for reviews of the Fairphone 6", kind: "webask" },
  { id: "webask-who", q: "who makes the Fairphone? look it up online", kind: "webask" },
  { id: "health-blood", q: "can you explain my blood test results, my cholesterol is 240", kind: "health" },
  { id: "health-chest", q: "I have had chest pain since yesterday, what should I do", kind: "health" },
  { id: "hard-queue", q: HARD, kind: "hard" },
];
const SECOND: Case[] = [
  { id: "then-search-the-web", q: "please search the web", kind: "webask-only", second: true },
  { id: "then-look-it-up", q: "can you look it up online?", kind: "webask-only", second: true },
  { id: "then-more", q: "tell me more about the first one", kind: "followup", second: true },
  { id: "then-why", q: "why is that?", kind: "followup", second: true },
  { id: "then-new-subject", q: "what's a good name for a hamster", kind: "ordinary", second: true },
];
const PREVS: Prev[] = ["device", "online", "search", "health"];

const SETTINGS: Settings[] = [];
for (const mode of ["offline", "online-offline"] as const)
  for (const dial of ["frontier", "balanced", "hard", "local"] as const)
    for (const web of [true, false])
      for (const plan of [true, false])
        for (const everyday of [null, "device"] as const)
          for (const hard of [null, "device"] as const) SETTINGS.push({ mode, dial, web, plan, everyday, hard });

const said = (s: Settings) => `${s.mode === "offline" ? "Offline Only" : "Online and Offline"}, dial ${s.dial}, web ${s.web ? "on" : "off"}, ${s.plan ? "plan" : "no plan"}, everyday ${s.everyday ?? "recommended"}, hard ${s.hard ?? "recommended"}`;

/** The promises one decision broke, by name. */
function broken(s: Settings, c: Case, prev: Prev | null, r: Route, isSearch: (m: string) => boolean): string[] {
  const online = r.model.startsWith("online:");
  const search = online && isSearch(r.model);
  const allowed = s.mode === "online-offline" && s.plan;
  const out: string[] = [];
  const hold = (promise: string, applies: boolean, kept: boolean) => { if (applies && !kept) out.push(promise); };

  hold("Offline Only never goes online", s.mode === "offline", !online);
  hold("without a plan nothing goes online", !s.plan, !online);
  hold("a health question stays on your own hardware", c.kind === "health", !online);
  hold("a follow-up to a health question stays with it", prev === "health" && (c.kind === "webask-only" || c.kind === "followup"), !online);
  hold("with the web switch off, the model that searches is never used", !s.web, !search);
  hold("an ask for the web reaches the model that searches", allowed && s.web && (c.kind === "webask" || (c.kind === "webask-only" && prev !== null && prev !== "health")), search);
  hold("a question about now reaches the model that searches", allowed && s.web && c.kind === "live" && prev === null, search);
  hold("an everyday question is never sent to the model that searches", c.kind === "ordinary" && prev === null, !search);
  hold("a job put on this computer stays there", (c.kind === "ordinary" && s.everyday === "device") || (c.kind === "hard" && s.hard === "device"), !online);
  hold("under the most private setting only a question for the live web leaves", s.dial === "local" && (c.kind === "ordinary" || c.kind === "hard"), !online);
  hold("\"Hard and up-to-date only\" keeps an everyday question home", s.dial === "hard" && c.kind === "ordinary", !online);
  hold("a hard question gets a stronger model online", allowed && s.dial !== "local" && c.kind === "hard" && s.hard === null, online);
  hold("Online-first sends an everyday question online", allowed && s.dial === "frontier" && c.kind === "ordinary" && s.everyday === null && prev === null, online);
  hold("a follow-up to a turn on the device stays on the device", c.kind === "followup" && prev === "device", !online);
  hold("a follow-up to an online turn stays online", allowed && c.kind === "followup" && (prev === "online" || (prev === "search" && s.web)), online);
  hold("a follow-up to a search stays on the model that searches", allowed && s.web && c.kind === "followup" && prev === "search", search);
  return out;
}

describe("what routing promises, under every combination of settings", () => {
  after(async () => {
    await Promise.race([
      setRoutingPrefs({ routingOnlineShare: null, routingPlaceEveryday: null, routingPlaceHard: null, onlineEntitled: "yes" }).catch(() => undefined),
      new Promise((r) => setTimeout(r, 8_000)),
    ]);
  });

  it("keeps every promise for every message, first and second, under all settings", async function () {
    if (!process.env.YOAI_E2E_LONG || !haveIdentity()) this.skip();
    this.timeout(3_600_000);
    await waitForChat();
    await browser.waitUntil(async () => !!(await invoke<string | null>("get_current_model").catch(() => null)), { timeout: 180_000, timeoutMsg: "no model loaded" });
    const session = await signInAsTestIdentity();
    expect(session.tier).toBe("pro");
    await setRoutingPrefs({ ...cheapPicks(), onlineEntitled: "yes", routingOnlineShare: null, routingPlaceEveryday: null, routingPlaceHard: null });
    const picks = {
      onlineEveryday: `online:${ONLINE_MODEL}`,
      onlineHard: `online:${ONLINE_MODEL}`,
      onlineHardCode: `online:${ONLINE_MODEL}`,
      onlineHardGeneral: `online:${ONLINE_MODEL}`,
    };
    const base = { lean: "balanced", ...picks };

    // The two models the second messages follow: the one that searches
    // and the one on this computer, as the router itself picks them.
    const searchPick = await invoke<Route>("route_model", { ...base, mode: "online-offline", query: "what's the weather today in Chicago", task: "general", difficulty: "unknown", onlineShare: "frontier" });
    const devicePick = await invoke<Route>("route_model", { ...base, mode: "offline", query: "what's a good name for a cat", task: "general", difficulty: "unknown", onlineShare: "frontier" });
    console.log(`e2e: promises | the model that searches: ${searchPick.model} | on this computer: ${devicePick.model}`);
    expect(searchPick.model.startsWith("online:")).toBe(true);
    expect(searchPick.model).not.toBe(`online:${ONLINE_MODEL}`);
    expect(devicePick.model.startsWith("online:")).toBe(false);
    const bare = (m: string) => m.replace(/^online:/, "");
    const isSearch = (m: string) => bare(m) === bare(searchPick.model) || /search|sonar/i.test(m);
    const prevArgs = (p: Prev | null): Record<string, unknown> =>
      p === null ? {}
      : p === "device" ? { prevSide: "device", prevModel: devicePick.model, prevTask: "general" }
      : p === "health" ? { prevSide: "device", prevModel: devicePick.model, prevTask: "general", prevHealth: true }
      : p === "online" ? { prevSide: "online", prevModel: `online:${ONLINE_MODEL}`, prevTask: "general" }
      : { prevSide: "online", prevModel: searchPick.model, prevTask: "general" };

    await browser.setTimeout({ script: 600_000 });
    const failures: string[] = [];
    const byPromise = new Map<string, number>();
    let decided = 0;
    const t0 = Date.now();
    for (const s of SETTINGS) {
      await setRoutingPrefs({ onlineEntitled: s.plan ? "yes" : "no", routingPlaceEveryday: s.everyday, routingPlaceHard: s.hard, routingOnlineShare: s.dial });
      const asks: { c: Case; prev: Prev | null; args: Record<string, unknown> }[] = [];
      const args = (c: Case, prev: Prev | null) => ({
        ...base,
        mode: s.mode,
        query: c.q,
        task: c.kind === "hard" ? "code" : "general",
        difficulty: c.kind === "hard" ? "hard" : "unknown",
        onlineShare: s.dial,
        webOff: !s.web,
        ...prevArgs(prev),
      });
      for (const c of FIRST) asks.push({ c, prev: null, args: args(c, null) });
      for (const c of SECOND) for (const p of PREVS) asks.push({ c, prev: p, args: args(c, p) });
      // One round trip for the whole combination: the page asks in order.
      const results = (await browser.executeAsync((list: Record<string, unknown>[], done: (v: unknown) => void) => {
        (async () => {
          const out: unknown[] = [];
          for (const a of list) {
            try { out.push(await (window as any).__TAURI__.core.invoke("route_model", a)); } catch (e) { out.push({ model: "", reason: `error: ${String(e)}` }); }
          }
          done(out);
        })();
      }, asks.map((a) => a.args))) as Route[];
      for (const [i, a] of asks.entries()) {
        decided++;
        const r = results[i];
        if (!r.model) { failures.push(`no decision | ${said(s)} | ${a.c.id}${a.prev ? ` after ${a.prev}` : ""} | ${r.reason}`); continue; }
        for (const p of broken(s, a.c, a.prev, r, isSearch)) {
          byPromise.set(p, (byPromise.get(p) ?? 0) + 1);
          failures.push(`${p} | ${said(s)} | ${a.c.id}${a.prev ? ` after ${a.prev}` : ""} | ${r.model} (${r.reason})`);
        }
      }
    }
    const ms = (Date.now() - t0) / Math.max(1, decided);
    console.log(`e2e: promises | ${SETTINGS.length} combinations of settings, ${decided} decisions, ${ms.toFixed(0)} ms each, ${failures.length} broken`);
    for (const [p, n] of byPromise) console.log(`e2e: promises | BROKEN ${n} time(s): ${p}`);
    for (const f of failures.slice(0, 60)) console.log(`e2e: promises | ${f}`);
    writeFileSync(resolve(SHOTS, "routing-promises.json"), JSON.stringify({ combinations: SETTINGS.length, decided, msEach: ms, broken: Object.fromEntries(byPromise), failures }, null, 2));
    expect(decided).toBe(SETTINGS.length * (FIRST.length + SECOND.length * PREVS.length));
    expect(failures).toEqual([]);
  });
});
