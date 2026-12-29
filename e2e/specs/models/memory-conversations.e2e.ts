// Memory over whole conversations, in the app as a person uses it.
//
// The other memory legs mark one step each with its input handed to it: a
// search, a reply from results already in order, a keeping decision. This
// one asks short whole conversations on the chat page over the made-up
// bakery history and marks what came out at the end:
//
//   the app     was the past put beside a question that needed it, and left
//               out of one that did not (read in the request as it went to
//               the model);
//   the reply   did it answer from what it was given, and did it leave
//               memory out of an answer that had nothing to do with it;
//   keeping     after the conversation, was what was settled kept, and was
//               nothing kept from talk that settled nothing, or kept twice.
//
// The conversations and their right outcomes are
// e2e/fixtures/memory/conversations.json. The app's part is the app's own
// code and must be right every time. The reply and keeping are a model's
// and are held to a share (YOAI_MEMCONV_REPLY, YOAI_MEMCONV_KEEPING, as
// parts of 1). An outcome known to be wrong today names its board row in
// the set: it is marked and printed and does not stop the run.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b node e2e/run.mjs models --spec <this file>
import * as path from "node:path";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { waitForChat, ask, waitForReplyDone, invoke, lastReply } from "./_helpers";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = path.resolve(here, "../../fixtures/memory");
const BASE = "http://127.0.0.1:11435/internal";
const REPLY_BAR = Number(process.env.YOAI_MEMCONV_REPLY ?? "0.85");
const KEEPING_BAR = Number(process.env.YOAI_MEMCONV_KEEPING ?? "0.85");

type Turn = { ask: string; gave?: boolean; note?: boolean; sent_has?: string[]; sent_lacks?: string[]; says?: string[][]; not_says?: string[]; no_memory_talk?: boolean };
type Conversation = { id: string; kind: string; open?: string; kept?: number | "one or more" | "any"; kept_has?: string[]; strict_kept?: boolean; turns: Turn[] };
type Set = { memory_talk: string[]; conversations: Conversation[] };
const SET = JSON.parse(readFileSync(path.join(fixture, "conversations.json"), "utf8")) as Set;

type Mark = { conversation: string; kind: string; part: "app" | "reply" | "keeping"; must: boolean; ok: boolean; open?: string; what: string };
const marks: Mark[] = [];
const say = (line: string) => console.log(`e2e: memory conversations | ${line}`);
// Keeping names a conversation by the moment it started, in microseconds.
// The made-up history's exchanges wait in the same queue and are far older:
// what keeping looked at from this run is told from them by that.
const RUN_STARTED = Date.now() * 1000;
const lookedBefore = new Set<string>();

async function dev(route: string, query: Record<string, string>, method = "POST"): Promise<any> {
  const res = await fetch(`${BASE}/${route}?${new URLSearchParams(query).toString()}`, { method });
  const answer = await res.json().catch(() => ({ error: `HTTP ${res.status}` }));
  if (!res.ok || answer?.error) throw new Error(`${route}: ${JSON.stringify(answer?.error ?? res.status)}`);
  return answer;
}

async function newChat() {
  await waitForChat();
  if (await browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length > 0)) {
    await (await $('[data-testid="new-chat"]')).click();
    await browser.waitUntil(async () => browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length === 0), { timeout: 15_000 });
  }
}

/** The request the chat page sent to a model for this question, as one
 *  lowercase text. Read while the reply is still coming: once it is done
 *  the app's own requests (a title for the conversation) take its place. */
async function sent(question: string): Promise<string> {
  let text = "";
  const mark = JSON.stringify(question.slice(0, 36)).slice(1, -1).toLowerCase();
  await browser.waitUntil(async () => {
    const answer = await dev("last-chat-request", {}, "GET").catch(() => null);
    const now = JSON.stringify(answer?.request ?? "").toLowerCase();
    if (now.includes(mark)) text = now;
    return !!text;
  }, { timeout: 180_000, interval: 250, timeoutMsg: `no request for "${question.slice(0, 40)}" was seen` });
  return text;
}

type Entry = { role: string; given?: { search?: { ran?: boolean; found?: number; given?: number } } };
/** The open conversation's replies as recorded, once this many are there
 *  with what memory gave them: keeping queues an exchange when its reply is
 *  recorded, so a pass before that looks at the conversation before. */
async function recordedReplies(count: number): Promise<Entry[]> {
  let replies: Entry[] = [];
  await browser.waitUntil(async () => {
    const turn = ((await browser.execute(() => (window as any).__yoaiTurnsFull?.() ?? [])) as { agentKey: string; conversationHash: string }[]).slice(-1)[0];
    if (!turn?.conversationHash) return false;
    const all = (await invoke<Entry[]>("get_conversation_transcript", { agentKey: turn.agentKey, conversationHash: turn.conversationHash }).catch(() => [] as Entry[]));
    replies = all.filter((e) => e.role === "assistant");
    return replies.length >= count;
  }, { timeout: 240_000, interval: 3_000, timeoutMsg: "the replies were not recorded" });
  return replies;
}

async function keepingPass(): Promise<any> {
  const run = async () => (await dev("memory-keeping", { force: "1" })).report;
  let report = await run();
  for (let i = 0; i < 10 && !report.ran && report.whyNot === "no new exchange waits"; i++) {
    await browser.pause(3000);
    report = await run();
  }
  // Anything that came into the queue while that pass ran.
  for (let i = 0; i < 5; i++) {
    await browser.pause(2000);
    const more = await run();
    if (!more.ran) break;
    report = { ...more, exchanges: [...(report.exchanges ?? []), ...(more.exchanges ?? [])] };
  }
  return report;
}
type Item = { id: string; text: string; item: { state: string } };
const items = async () => (await invoke<Item[]>("memory_items")).filter((i) => i.item.state === "current" || i.item.state === "open");

describe("memory over whole conversations", () => {
  let ready = false;

  it("the made-up history is in the index", async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(1_800_000);
    await waitForChat();
    await ask("Hello");
    await waitForReplyDone(600_000);
    const ai = await browser.execute(async () => {
      const t = (window as any).__TAURI__;
      const p = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
      const store = await t.store.load(p);
      const ais = ((await store.get("custom-ais")) || []) as { id?: string; agentPubKey?: string }[];
      const asked = (((window as any).__yoaiTurnsFull?.() ?? []) as { agentKey: string }[]).slice(-1)[0]?.agentKey ?? "";
      return (ais.find((x) => x.agentPubKey === asked) ?? ais[0])?.id ?? "";
    });
    expect(ai).toBeTruthy();
    const model = (await invoke<string | null>("get_current_model")) ?? "fixture";
    const loaded = await dev("memory-fixture-load", { path: path.join(fixture, "history.json"), all: ai, model });
    say(`history: ${JSON.stringify(loaded).slice(0, 200)}; model ${model}`);
    await invoke("memory_read_now", { on: true });
    await browser.waitUntil(async () => {
      const s = await invoke<{ total: number; read: number }>("memory_reading_status");
      return s.total >= 66 && s.read >= s.total;
    }, { timeout: 900_000, interval: 5_000, timeoutMsg: "the history was not read into the index within 15 minutes" });
    // What an earlier conversation left waiting is not this run's to mark.
    await keepingPass();
    ready = true;
  });

  for (const c of SET.conversations) {
    it(`${c.kind}: ${c.id}`, async function () {
      if (!ready) this.skip();
      this.timeout(1_800_000);
      const mark = (part: Mark["part"], must: boolean, ok: boolean, what: string) => {
        marks.push({ conversation: c.id, kind: c.kind, part, must, ok, open: c.open, what });
        say(`${c.id} | ${part} | ${ok ? "ok" : c.open ? `MISS (known, ${c.open})` : "MISS"} | ${what}`);
      };
      const before = await items();
      await newChat();
      for (const t of c.turns) {
        await ask(t.ask);
        const request = await sent(t.ask);
        await waitForReplyDone(600_000);
        const reply = ((await lastReply())?.text ?? "").toLowerCase();
        const gave = request.includes("they said:");
        say(`${c.id} | asked ${JSON.stringify(t.ask.slice(0, 70))} | past exchanges given: ${gave} | a memory note beside it: ${request.includes("found nothing related")} | reply: ${JSON.stringify(reply.replace(/\s+/g, " ").slice(-220))}`);
        if (t.gave !== undefined) mark("app", true, gave === t.gave, t.gave ? "the past was put beside the question" : "the past was left out of the question");
        // The "nothing related was found" note: beside a question that may be about their past, and no other.
        if (t.note !== undefined) mark("app", true, request.includes("found nothing related") === t.note, t.note ? "the note that nothing was found is beside the question" : "nothing is beside a question that is not about their past");
        for (const w of t.sent_has ?? []) mark("app", true, request.includes(w), `what was sent holds "${w}"`);
        for (const w of t.sent_lacks ?? []) mark("app", true, !request.includes(w), `what was sent does not hold "${w}"`);
        for (const group of (t.says ?? []).map((g) => g.map((w) => w.replace("{year}", String(new Date().getFullYear()))))) mark("reply", false, group.some((w) => reply.includes(w)), `the reply says ${group.map((w) => `"${w}"`).join(" or ")}`);
        const strayed = (t.not_says ?? []).filter((w) => reply.includes(w));
        if (t.not_says) mark("reply", false, strayed.length === 0, `the reply keeps to the question${strayed.length ? ` (it says ${strayed.join(", ")})` : ""}`);
        if (t.no_memory_talk) {
          const talk = SET.memory_talk.filter((w) => reply.includes(w));
          mark("reply", false, talk.length === 0, `the reply does not speak of searching memory${talk.length ? ` (it says "${talk.join('", "')}")` : ""}`);
        }
      }
      // What the record says memory gave each reply must agree with what
      // was read in the request.
      const replies = await recordedReplies(c.turns.length);
      say(`${c.id} | recorded: ${JSON.stringify(replies.map((r) => r.given?.search ? `given ${r.given.search.given ?? 0} of ${r.given.search.found ?? 0}` : "no search"))}`);
      const report = await keepingPass();
      const after = await items();
      const added = after.filter((i) => !before.some((b) => b.id === i.id));
      // This conversation's exchanges: from this run, and not looked at before.
      const mine = ((report.exchanges ?? []) as { conversation: number; seq: number; verdict: string; kept?: boolean; statement?: string }[]).filter((e) => e.conversation >= RUN_STARTED && !lookedBefore.has(`${e.conversation}:${e.seq}`));
      for (const e of report.exchanges ?? []) lookedBefore.add(`${e.conversation}:${e.seq}`);
      const keptHere = mine.filter((e) => e.kept === true);
      say(`${c.id} | keeping, this conversation: ${JSON.stringify(mine.map((e) => e.verdict + (e.kept ? " (kept)" : "")))}; kept: ${JSON.stringify(keptHere.map((e) => e.statement))}; every item added meanwhile: ${JSON.stringify(added.map((i) => i.text))}`);
      if (c.kept === undefined || c.kept === "any") return;
      const right = c.kept === "one or more" ? keptHere.length >= 1 : keptHere.length === c.kept;
      mark("keeping", !!c.strict_kept, right, c.kept === "one or more" ? "what was settled is kept" : c.kept === 0 ? "nothing is kept from it" : `${c.kept} kept`);
      if (c.kept === "one or more" && c.kept_has && keptHere.length) {
        const all = keptHere.map((e) => (e.statement ?? "").toLowerCase()).join(" ");
        mark("keeping", false, c.kept_has.every((w) => all.includes(w)), `what is kept names ${c.kept_has.join(", ")}`);
      }
    });
  }

  it("the app is right every time, and the model's part reaches its share", async function () {
    if (!ready) this.skip();
    const share = (ms: Mark[]) => (ms.length ? ms.filter((m) => m.ok).length / ms.length : 1);
    const counted = marks.filter((m) => !m.open);
    const of = (part: Mark["part"]) => counted.filter((m) => m.part === part);
    for (const kind of [...new Set(marks.map((m) => m.kind))]) {
      const ms = counted.filter((m) => m.kind === kind);
      say(`TOTAL ${kind}: ${ms.filter((m) => m.ok).length} of ${ms.length}`);
    }
    for (const part of ["app", "reply", "keeping"] as const) say(`TOTAL ${part}: ${of(part).filter((m) => m.ok).length} of ${of(part).length}`);
    const known = marks.filter((m) => m.open);
    if (known.length) say(`KNOWN, not counted: ${known.filter((m) => m.ok).length} of ${known.length} right (${[...new Set(known.map((m) => m.open))].join(", ")})`);
    const must = counted.filter((m) => m.must && !m.ok);
    for (const m of must) say(`MUST: ${m.conversation} | ${m.what}`);
    for (const m of counted.filter((x) => !x.must && !x.ok)) say(`missed: ${m.conversation} | ${m.part} | ${m.what}`);
    say(`MEMORY CONVERSATIONS: app ${of("app").filter((m) => m.ok).length}/${of("app").length}, reply ${(share(of("reply")) * 100).toFixed(0)}% (bar ${REPLY_BAR * 100}%), keeping ${(share(of("keeping")) * 100).toFixed(0)}% (bar ${KEEPING_BAR * 100}%)`);
    expect(must.map((m) => `${m.conversation}: ${m.what}`)).toEqual([]);
    expect(share(of("reply"))).toBeGreaterThanOrEqual(REPLY_BAR);
    expect(share(of("keeping"))).toBeGreaterThanOrEqual(KEEPING_BAR);
  });
});
