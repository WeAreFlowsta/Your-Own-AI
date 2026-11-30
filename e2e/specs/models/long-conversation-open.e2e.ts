// A conversation of many thousand messages (an imported coding session)
// opens. Read whole it takes minutes, so a whole read is refused with its
// length; its words are read onto this computer a part at a time, with the
// place kept; and it opens from them: the newest messages first, earlier
// ones above as the person goes up, with what they are looking at kept
// where it is. Nothing here is anyone's real history: every sentence is
// made from a small list of words. Long: YOAI_E2E_LONG.
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { waitForChat, invoke, invokeLong } from "./_helpers";

const MESSAGES = Number(process.env.YOAI_E2E_LONG_MESSAGES || 3200);
const WORDS = "harbor lantern ticket ledger orchard copper window ferry marble signal garden timber anchor velvet candle meadow bridge pepper canvas summit river basket thimble quarry saddle".split(" ");

/** A made-up sentence stream of about `chars` characters, steady for a seed. */
function prose(seed: number, chars: number): string {
  let s = (seed * 2654435761) % 4294967296;
  const next = () => (s = (s * 1664525 + 1013904223) % 4294967296);
  const out: string[] = [];
  let n = 0;
  while (n < chars) {
    const len = 6 + (next() % 9);
    const sentence = Array.from({ length: len }, () => WORDS[next() % WORDS.length]).join(" ");
    out.push(sentence[0].toUpperCase() + sentence.slice(1) + ".");
    n += sentence.length + 2;
  }
  return out.join(" ");
}

/** What message `i` of the session says: its number first, so a message on
 *  the page says which one it is. */
const text = (i: number) => `Message ${i} of the session. ${prose(i + 1, i % 3 === 0 ? 120 : 260)}`;

type TextState = { held: number; whole: boolean; listed: number; last_seq: number };
const LIST = '[data-testid="chat-message"]';
const onPage = () =>
  browser.execute((sel: string) => {
    const all = [...document.querySelectorAll(sel)] as HTMLElement[];
    const number = (el?: HTMLElement) => Number((el?.innerText.match(/Message (\d+) of the session/) ?? [])[1] ?? -1);
    return { count: all.length, first: number(all[0]), last: number(all[all.length - 1]) };
  }, LIST);

describe("a conversation of many thousand messages", () => {
  it("opens on its newest part, and earlier messages come in above as the person goes up", async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(7_200_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });

    const dir = mkdtempSync(join(tmpdir(), "yoai-long-conversation-"));
    const id = "33333333-aaaa-4bbb-8ccc-000000000003";
    const start = Date.UTC(2026, 2, 3, 9, 0, 0);
    writeFileSync(
      join(dir, `${id}.jsonl`),
      Array.from({ length: MESSAGES }, (_, i) => {
        const user = i % 3 === 0;
        return JSON.stringify({
          type: user ? "user" : "assistant",
          sessionId: id,
          cwd: "/scratch/made-up-project",
          timestamp: new Date(start + i * 45_000).toISOString(),
          message: { role: user ? "user" : "assistant", content: [{ type: "text", text: text(i) }] },
        });
      }).join("\n") + "\n",
    );

    const path = await invoke<string>("profile_store_path", { name: "ai-data.json" });
    const scope = path.split(/[\\/]/).slice(-2, -1)[0];
    const ai = await browser.execute(async (p: string) => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(p);
      const ais = ((await store.get("custom-ais")) || []) as { id?: string; name?: string; agentPubKey?: string }[];
      return ais[0] ? { id: ais[0].id ?? "", name: ais[0].name ?? "", agent: ais[0].agentPubKey ?? "" } : null;
    }, path);
    expect(ai?.agent).toBeTruthy();

    // Imported, as a person brings a session in.
    const t0 = Date.now();
    const scanned = await invokeLong<{ archive_id: string }>("import_conversations_scan", { path: dir, mode: null, sourceHint: "claude-code" }, 600_000);
    expect(await invokeLong<number>("import_archive_adopt", { archiveId: scanned.archive_id, aiId: ai!.agent, aiName: ai!.name }, 3_600_000)).toBe(1);
    console.log(`e2e: long conversation | ${MESSAGES} messages imported in ${((Date.now() - t0) / 1000).toFixed(0)} s`);
    const list = await invokeLong<{ hash: string; source?: string | null }[]>("get_conversations", { agentKey: ai!.agent }, 600_000);
    const imported = list.find((c) => (c.source ?? "").startsWith("import:"));
    expect(imported).toBeTruthy();
    const hash = imported!.hash;

    // Read whole, it is refused with its length, in the time of one page.
    const t1 = Date.now();
    const refused = await browser.executeAsync(
      (agentKey: string, conversationHash: string, done: (r: string) => void) => {
        (window as any).__TAURI__.core.invoke("get_conversation_transcript", { agentKey, conversationHash }).then(
          (r: unknown[]) => done(`read ${r.length}`),
          (e: unknown) => done(String(e)),
        );
      },
      ai!.agent,
      hash,
    );
    console.log(`e2e: long conversation | a whole read answered "${refused}" in ${Date.now() - t1} ms`);
    expect(refused).toBe(`too long to read whole: ${MESSAGES}`);

    // Its newest messages are found on their own, without reading the
    // rest: what a first open shows while the rest is read.
    const t5 = Date.now();
    const newest = await invokeLong<{ sequence: number; content: string }[]>("conversation_newest", { agentKey: ai!.agent, conversationHash: hash }, 600_000);
    console.log(`e2e: long conversation | its newest ${newest.length} messages found in ${Date.now() - t5} ms, numbers ${newest[0]?.sequence} to ${newest[newest.length - 1]?.sequence}`);
    expect(newest.length).toBeGreaterThanOrEqual(100);
    expect(newest.length).toBeLessThanOrEqual(600);
    expect(newest[newest.length - 1].sequence).toBe(MESSAGES - 1);
    expect(newest[newest.length - 1].content.startsWith(`Message ${MESSAGES - 1} of the session.`)).toBe(true);
    // Every message from the first of them to the end, none left out.
    expect(newest.map((m) => m.sequence)).toEqual(Array.from({ length: newest.length }, (_, i) => MESSAGES - newest.length + i));

    // Its words are read onto this computer to the end, and say so.
    const t2 = Date.now();
    const filled = await invokeLong<TextState>("conversation_text_fill", { agentKey: ai!.agent, conversationHash: hash }, 3_600_000);
    console.log(`e2e: long conversation | its words read here in ${((Date.now() - t2) / 1000).toFixed(0)} s: ${JSON.stringify(filled)}`);
    expect(filled.whole).toBe(true);
    expect(filled.held).toBe(MESSAGES);
    expect(filled.last_seq).toBe(MESSAGES - 1);
    // Asked again, there is nothing more to read: it answers at once.
    const t3 = Date.now();
    expect((await invokeLong<TextState>("conversation_text_fill", { agentKey: ai!.agent, conversationHash: hash }, 600_000)).held).toBe(MESSAGES);
    console.log(`e2e: long conversation | asked again: answered in ${Date.now() - t3} ms`);

    // Opened from the start page's Continue line.
    await browser.execute(
      (s: string, o: { agent: string; id: string }, h: string) => {
        localStorage.setItem(`last-conversation:${s}`, JSON.stringify({ hash: h, agentKey: o.agent, aiId: o.id, title: "A long session" }));
      },
      scope,
      ai!,
      hash,
    );
    await browser.execute(() => location.reload());
    await browser.pause(2000);
    await waitForChat();
    await browser.pause(3000);
    const offer = await $('[data-testid="continue-last"]');
    await offer.waitForDisplayed({ timeout: 60_000, timeoutMsg: "the start page never offered the conversation" });
    const t4 = Date.now();
    await offer.click();
    await browser.waitUntil(async () => (await onPage()).count > 0, { timeout: 180_000, interval: 500, timeoutMsg: "the long conversation never opened" });
    const opened = await onPage();
    console.log(`e2e: long conversation | opened in ${Date.now() - t4} ms with ${opened.count} messages on the page, numbers ${opened.first} to ${opened.last}`);
    // Its newest message is there, and not all of it is on the page.
    expect(opened.last).toBe(MESSAGES - 1);
    expect(opened.count).toBeLessThan(MESSAGES / 2);
    expect(await $('[data-testid="conversation-arriving"]').isExisting()).toBe(false);

    // A first few earlier parts come in by themselves, and then it rests.
    await browser.waitUntil(async () => (await onPage()).count >= 600, { timeout: 120_000, interval: 1000, timeoutMsg: "earlier messages never came in by themselves" });
    await browser.pause(6000);
    const rested = await onPage();
    console.log(`e2e: long conversation | at rest: ${rested.count} messages, numbers ${rested.first} to ${rested.last}`);
    expect(rested.count).toBeLessThan(900);
    expect(rested.last).toBe(MESSAGES - 1);

    // Going up brings the part before, and the message the person was
    // looking at stays where it was.
    const looking = await browser.execute((sel: string) => {
      const first = document.querySelector(sel) as HTMLElement;
      const list = first.closest(".overflow-y-auto") as HTMLElement;
      list.style.scrollBehavior = "auto";
      list.scrollTop = 600;
      const seen = [...document.querySelectorAll(sel)].find((el) => el.getBoundingClientRect().top >= list.getBoundingClientRect().top) as HTMLElement;
      return { text: seen.innerText.slice(0, 40), top: Math.round(seen.getBoundingClientRect().top) };
    }, LIST);
    await browser.waitUntil(async () => (await onPage()).first < rested.first, { timeout: 60_000, interval: 500, timeoutMsg: "going up brought no earlier messages" });
    await browser.pause(1500);
    const after = await onPage();
    const still = await browser.execute(
      (sel: string, text: string) => {
        const el = [...document.querySelectorAll(sel)].find((m) => (m as HTMLElement).innerText.startsWith(text)) as HTMLElement | undefined;
        return el ? Math.round(el.getBoundingClientRect().top) : null;
      },
      LIST,
      looking.text,
    );
    console.log(`e2e: long conversation | after going up: ${after.count} messages from number ${after.first}; the message in view was at ${looking.top} px and is at ${still} px`);
    expect(after.first).toBeLessThan(rested.first);
    expect(still).not.toBeNull();
    expect(Math.abs((still as number) - looking.top)).toBeLessThan(80);

    await browser.execute((s: string) => localStorage.removeItem(`last-conversation:${s}`), scope);
  });
});
