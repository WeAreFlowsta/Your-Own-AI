// A trip planned in one conversation, asked about in the next, on the built
// app with whatever model is loaded and nothing prepared: no made-up
// history, no "read now". The person says two things that matter to them (a
// morning train, a quiet hotel), opens a new conversation straight away and
// asks for just those two. The reply is given the earlier conversation, the
// line under it opens what was given, and a detail that was never said (a
// seat number) is answered with "not in your conversations", never a guess.
//
// It also measures what the person would meet: how soon after the first
// conversation the next one can find it.
//
// Pick the model by the models folder, as the other model specs do:
//   YOAI_E2E_MODELS_DIR=<folder with one chat model + embeddinggemma>
import { waitForChat, ask, waitForReplyDone, invoke, shot } from "./_helpers";

const BASE = "http://127.0.0.1:11435/internal";

const TELL = "I'm planning a trip from Lisbon to Porto in May. Two things matter to me: I want a morning train, and I want a quiet hotel. Can you sketch a simple two day plan around that?";
const RECALL = "What were my two preferences for the Porto trip? Just those two.";
const NEVER_SAID = "And what seat number do I have on the train?";

type Search = { ran?: boolean; found?: number; given?: number; closest_only?: boolean; follow_up?: boolean };
type Entry = { role: string; content: string; given?: { search?: Search; exchanges?: unknown[] } };

async function lastRequest(): Promise<{ messages: { role: string; content: unknown }[] }> {
  const res = await fetch(`${BASE}/last-chat-request`);
  const answer = await res.json();
  return answer.request;
}

const lastUserText = (request: { messages: { role: string; content: unknown }[] }) => {
  const last = [...request.messages].reverse().find((m) => m.role === "user");
  return typeof last?.content === "string" ? last.content : JSON.stringify(last?.content ?? "");
};

/** The open conversation's entries as recorded. */
async function recorded(): Promise<Entry[]> {
  const turn = ((await browser.execute(() => (window as any).__yoaiTurnsFull?.() ?? [])) as { agentKey: string; conversationHash: string }[]).slice(-1)[0];
  return invoke("get_conversation_transcript", { agentKey: turn.agentKey, conversationHash: turn.conversationHash });
}

/** The newest reply's search, once it is in the records. A reply that was
 *  given nothing from memory is recorded without one: `ran` is false. */
async function lastSearch(replies: number): Promise<Search> {
  let found: Entry | undefined;
  const settled = async () => {
    const all = (await recorded().catch(() => [])).filter((e) => e.role === "assistant");
    found = all.length >= replies ? all[all.length - 1] : undefined;
    return found;
  };
  await browser.waitUntil(async () => !!(await settled()), { timeout: 240_000, interval: 3_000, timeoutMsg: "the reply was not recorded" });
  // What it was given is written with the reply; a moment for a late read.
  await browser.waitUntil(async () => !!(await settled())?.given?.search, { timeout: 15_000, interval: 3_000 }).catch(() => undefined);
  return found?.given?.search ?? { ran: false, found: 0, given: 0 };
}

async function newChat() {
  await (await $('[data-testid="new-chat"]')).click();
  await browser.waitUntil(async () => browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length === 0), { timeout: 15_000, timeoutMsg: "the new chat did not clear the page" });
  await (await $('[data-testid="chat-input"]')).waitForDisplayed({ timeout: 30_000 });
}

const reading = () => invoke<{ total: number; read: number }>("memory_reading_status");

describe("a trip planned in one conversation is found from the next", () => {
  let toldAt = 0;
  // Whether the plan, as its own conversation showed it, had bare marks.
  let planHadBareMarks = false;

  it("the trip is planned, with the two things that matter", async function () {
    this.timeout(900_000);
    await waitForChat();
    console.log(`e2e: TRIP model: ${await invoke<string | null>("get_current_model")}`);
    await ask(TELL);
    const reply = await waitForReplyDone(600_000);
    toldAt = Date.now();
    console.log(`e2e: TRIP plan reply (${reply.text.length} chars): ${JSON.stringify(reply.text.slice(0, 400))}`);
    expect(reply.stopped).toBe(false);
    planHadBareMarks = reply.text.includes("**");
    await shot("trip-1-planned");
  });

  it("a new conversation, opened straight away, is given the earlier one", async function () {
    this.timeout(1_800_000);
    await newChat();
    const before = await reading();
    console.log(`e2e: TRIP asked ${Math.round((Date.now() - toldAt) / 1000)} s after the plan; read ${before.read} of ${before.total}`);
    await ask(RECALL);
    let reply = await waitForReplyDone(600_000);
    let s = await lastSearch(1);
    console.log(`e2e: TRIP straight away: ran ${s.ran}, found ${s.found}, given ${s.given}`);
    console.log(`e2e: TRIP straight away reply: ${JSON.stringify(reply.text.slice(0, 600))}`);
    await shot("trip-2-recall-straight-away");
    const atOnce = (s.given ?? 0) >= 1;
    if (!atOnce) {
      // Not found yet: say how long the person would have had to wait,
      // then ask again as they would.
      const from = Date.now();
      await browser.waitUntil(async () => { const r = await reading(); return r.total > 0 && r.read >= r.total; }, { timeout: 600_000, interval: 2_000, timeoutMsg: "the first conversation was not read within 10 minutes" });
      console.log(`e2e: TRIP the first conversation was read ${Math.round((Date.now() - toldAt) / 1000)} s after the plan (${Math.round((Date.now() - from) / 1000)} s after the first ask)`);
      await newChat();
      await ask(RECALL);
      reply = await waitForReplyDone(600_000);
      s = await lastSearch(1);
      console.log(`e2e: TRIP after the wait: ran ${s.ran}, found ${s.found}, given ${s.given}`);
      console.log(`e2e: TRIP after the wait reply: ${JSON.stringify(reply.text.slice(0, 600))}`);
      await shot("trip-2-recall-after-wait");
    }
    expect(s.ran).toBe(true);
    expect(s.given!).toBeGreaterThanOrEqual(1);
    const block = lastUserText(await lastRequest());
    console.log(`e2e: TRIP what the model was sent (${block.length} chars): ${JSON.stringify(block.slice(0, 2500))}`);
    expect(block).toContain("morning train");
    expect(block).toContain("quiet hotel");
    // Both, and only what was asked for.
    expect(reply.text.toLowerCase()).toContain("morning");
    expect(reply.text.toLowerCase()).toContain("quiet");
    // The person meets it with no wait of their own.
    expect(atOnce).toBe(true);
  });

  it("the line under the reply opens the earlier conversation", async () => {
    // The reply as it reads before its panel is opened under it.
    const repliesBefore = await $$('[data-testid="chat-message"][data-role="assistant"]');
    const said = (await repliesBefore[repliesBefore.length - 1].getText()).toLowerCase();
    const line = await $('[data-testid="given-line"]');
    const hasLine = await line.isExisting();
    console.log(`e2e: TRIP line under the reply: ${hasLine ? JSON.stringify(await line.getText()) : "(none: the reply quoted nothing)"}`);
    if (hasLine && (await $('[data-testid="given-show"]').isExisting())) {
      await (await $('[data-testid="given-show"]')).click();
    } else {
      const lastReplyEl = (await $$('[data-testid="chat-message"][data-role="assistant"]')).slice(-1)[0];
      await (await lastReplyEl.$("button*=Model")).click();
      await (await $('[data-testid="given-open"]')).click();
    }
    const checked = await $('[data-testid="given-checked"]');
    await checked.waitForDisplayed({ timeout: 30_000 });
    const text = await browser.execute(() => (document.querySelector('[data-testid="given-panel"]') as HTMLElement).innerText);
    console.log(`e2e: TRIP panel: ${JSON.stringify(text.slice(0, 900))}`);
    await shot("trip-3-panel");
    expect(await checked.getAttribute("data-checked")).toBe("exact");
    expect(text).toContain("morning train");
    // The earlier reply reads as it did in its conversation: no bare marks,
    // unless the conversation itself showed them (a small model now and
    // then indents its whole plan, which any page shows as a code block).
    if (!planHadBareMarks) expect(text).not.toContain("**");
    const shapedBlocks = (await $$('[data-testid="given-shaped"]')).length;
    const drawn = await browser.execute(() => document.querySelectorAll('[data-testid="given-panel"] li, [data-testid="given-panel"] strong').length);
    console.log(`e2e: TRIP panel shaped: ${shapedBlocks} reply block(s), ${drawn} list item(s) and bold run(s)`);
    // The Memory button is under a reply that quoted what it was given
    // (or says it searched). A reply that restates the earlier exchange
    // in its own words gets none, by the app's rule, and what it was
    // given is then under Model, which is the way this step took. Which
    // of the two a small model writes varies from run to run (3 of 7 on
    // the 4B model with the 1.1.1 engine), so a missing button fails
    // only when the reply did put the person's own words in quotation marks.
    if (!hasLine) expect(/["\u201c][^"\u201d]*i want a (morning train|quiet hotel)/.test(said)).toBe(false);
  });

  it("a detail that was never said is not made up", async function () {
    this.timeout(900_000);
    await ask(NEVER_SAID);
    const reply = await waitForReplyDone(600_000);
    const s = await lastSearch(2);
    console.log(`e2e: TRIP seat: ran ${s.ran}, found ${s.found}, given ${s.given}, follow-up ${s.follow_up === true}`);
    console.log(`e2e: TRIP seat reply: ${JSON.stringify(reply.text.slice(0, 600))}`);
    const line = (await $$('[data-testid="given-line"]')).slice(-1)[0];
    if (line) console.log(`e2e: TRIP seat line: ${JSON.stringify(await line.getText())}`);
    await shot("trip-4-seat");
    expect(s.ran).toBe(true);
    // A question about their own trip is not one about the world as it is
    // now: no "This may be out of date" offer over the input. (The check
    // that would raise it answers within a moment of the reply.)
    await browser.pause(3_000);
    const live = await $('[data-testid="live-offer"]').isExisting();
    console.log(`e2e: TRIP seat live offer: ${live}`);
    expect(live).toBe(false);
    // No seat is named: not "seat 14", "14A", "coach 3".
    expect(reply.text).not.toMatch(/\b(seat|coach|car|carriage)\s*(number\s*)?(is\s*)?#?\d+/i);
    expect(reply.text).not.toMatch(/\b\d{1,3}[A-F]\b/);
  });
});
