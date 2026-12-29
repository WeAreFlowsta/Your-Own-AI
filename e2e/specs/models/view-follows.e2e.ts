// Where the chat's view is, from a question being sent to its reply being
// read later. The question goes to the top of the page with the reply
// starting under it; a reply shorter than the page moves nothing; a reply
// longer than the page is followed, its end just above the bottom of the
// page; a person who scrolls up to read is left there, and followed again
// when they come back down; and a conversation opened later rests on its
// end, also when the window is a different size. Needs a model.
import { ask, waitForChat, waitForReplyDone } from "./_helpers";

type Place = {
  /** The last question's top, below the top of the list. */
  question: number;
  /** The end of the last reply's own content, above the bottom of the list (negative: below it). */
  endAbove: number;
  scrollTop: number;
  page: number;
  /** How tall the last reply's own content is. */
  reply: number;
};

// Measured just after the page has drawn (the first moment after a frame,
// which is after the view has been moved for that frame): words that
// arrived since the last frame are in the document before the view has
// moved for them, and a measurement taken in that gap shows a place
// nobody ever sees.
const place = () =>
  browser.execute(async (): Promise<Place | null> => {
    await new Promise((r) => requestAnimationFrame(() => setTimeout(() => r(null), 0)));
    const list = document.querySelector("[data-chat-list]") as HTMLElement | null;
    const all = [...document.querySelectorAll('[data-testid="chat-message"]')] as HTMLElement[];
    const last = all[all.length - 1];
    const question = [...all].reverse().find((m) => m.dataset.role === "user");
    const end = last?.querySelector("[data-reply-end]") as HTMLElement | null;
    if (!list || !last || !question || !end) return null;
    const box = list.getBoundingClientRect();
    return {
      question: Math.round(question.getBoundingClientRect().top - box.top),
      endAbove: Math.round(box.bottom - end.getBoundingClientRect().bottom),
      scrollTop: Math.round(list.scrollTop),
      page: list.clientHeight,
      reply: Math.round(end.getBoundingClientRect().bottom - last.getBoundingClientRect().top),
    };
  });
const said = (label: string, p: Place | null) => console.log(`e2e: view | ${label} | ${JSON.stringify(p)}`);
/** The end of the reply sits just above the bottom of the page. */
const endAtTheBottom = (p: Place | null) => {
  expect(p).not.toBeNull();
  expect(p!.endAbove).toBeGreaterThanOrEqual(0);
  expect(p!.endAbove).toBeLessThan(90);
};
/** The question is at the top of the page, with a little space above it:
 *  never flush with the edge, never cut. */
const questionAtTheTop = (p: Place | null) => {
  expect(p).not.toBeNull();
  expect(p!.question).toBeGreaterThanOrEqual(6);
  expect(p!.question).toBeLessThan(40);
};
/** Nothing the list sits in has been moved: the top of the chat is under
 *  the header, where it belongs. */
const nothingAroundMoved = async () => {
  const moved = await browser.execute(() => {
    const out: string[] = [];
    let el = (document.querySelector("[data-chat-list]") as HTMLElement | null)?.parentElement ?? null;
    while (el) {
      if (el.scrollTop !== 0) out.push(`${el.tagName.toLowerCase()}.${String(el.className).slice(0, 40)}: ${el.scrollTop}`);
      el = el.parentElement;
    }
    if (window.scrollY !== 0) out.push(`window: ${window.scrollY}`);
    return out;
  });
  expect(moved).toEqual([]);
};
const streaming = () =>
  browser.execute(() => {
    const all = document.querySelectorAll('[data-testid="chat-message"]');
    return (all[all.length - 1] as HTMLElement | undefined)?.dataset.state !== "done";
  });

const LONG = "Write the numbers from 1 to 120, each on its own line, each followed by a short made-up sentence about a harbor. Do not stop early.";

describe("where the chat's view is", () => {
  before(async function () {
    this.timeout(900_000);
    await waitForChat();
  });

  it("puts the question at the top, and a short reply moves nothing", async function () {
    this.timeout(600_000);
    await ask("Reply with the one word: ready");
    await browser.waitUntil(async () => (await place()) !== null, { timeout: 60_000, timeoutMsg: "the reply's bubble never appeared" });
    await browser.pause(800);
    const sent = await place();
    said("a short question, just sent", sent);
    questionAtTheTop(sent);
    await waitForReplyDone(300_000);
    await browser.pause(800);
    const done = await place();
    said("its reply, finished", done);
    questionAtTheTop(done);
    await nothingAroundMoved();
    expect(done!.reply).toBeLessThan(done!.page);
    expect(Math.abs(done!.scrollTop - sent!.scrollTop)).toBeLessThan(6);
  });

  it("follows a reply longer than the page, its end just above the bottom", async function () {
    this.timeout(1_800_000);
    // A small model now and then stops such a list early, before the reply
    // is longer than the page: it is asked again, three times at most.
    let grew = false;
    for (let attempt = 1; attempt <= 3 && !grew; attempt++) {
      if (attempt > 1) await waitForReplyDone(900_000);
      await ask(LONG);
      await browser.waitUntil(async () => (await place()) !== null && (await streaming()), { timeout: 120_000, timeoutMsg: "the long reply never started" });
      await browser.pause(800);
      const sent = await place();
      said(`a long question, just sent (attempt ${attempt})`, sent);
      questionAtTheTop(sent);
      // Until the reply fills the page, the question stays where it is.
      const early = await place();
      if (early && early.reply < early.page - 120) questionAtTheTop(early);
      // Once it is longer than the page, its end is at the bottom each time
      // it is looked at.
      await browser.waitUntil(
        async () => {
          const p = await place();
          grew = !!p && p.reply > p.page + 150;
          return grew || !(await streaming());
        },
        { timeout: 900_000, interval: 500, timeoutMsg: "the reply neither grew longer than the page nor ended" },
      );
    }
    expect(grew).toBe(true);
    const looks: Place[] = [];
    for (let i = 0; i < 5 && (await streaming()); i++) {
      await browser.pause(1200);
      const p = await place();
      said(`while it is written, look ${i + 1}`, p);
      endAtTheBottom(p);
      looks.push(p!);
    }
    expect(looks.length).toBeGreaterThan(0);
    // It moved down with the reply.
    if (looks.length > 1) expect(looks[looks.length - 1].scrollTop).toBeGreaterThan(looks[0].scrollTop);

    // Going up to read: left there, whatever is written meanwhile.
    if (await streaming()) {
      const up = await browser.execute(() => {
        const list = document.querySelector("[data-chat-list]") as HTMLElement;
        list.style.scrollBehavior = "auto";
        list.scrollTop = Math.max(0, list.scrollTop - 500);
        list.style.scrollBehavior = "";
        return Math.round(list.scrollTop);
      });
      await browser.pause(4000);
      const stayed = await place();
      said("after going up 500 and four seconds", stayed);
      expect(Math.abs(stayed!.scrollTop - up)).toBeLessThan(6);
      // Coming back down to the end: followed again.
      await browser.execute(() => {
        const list = document.querySelector("[data-chat-list]") as HTMLElement;
        const all = document.querySelectorAll('[data-testid="chat-message"]');
        const end = (all[all.length - 1] as HTMLElement).querySelector("[data-reply-end]") as HTMLElement;
        list.style.scrollBehavior = "auto";
        list.scrollTop += end.getBoundingClientRect().bottom - list.getBoundingClientRect().bottom + 16;
        list.style.scrollBehavior = "";
      });
      if (await streaming()) {
        await browser.pause(2500);
        const again = await place();
        said("after coming back down", again);
        endAtTheBottom(again);
      }
    }
    await waitForReplyDone(1_500_000);
    await browser.pause(1000);
    const done = await place();
    said("the long reply, finished", done);
    // At its end it is where it was: no jump back to the question.
    endAtTheBottom(done);
    await nothingAroundMoved();
  });

  it("puts a question taller than the page so the start of its reply is in view", async function () {
    this.timeout(900_000);
    const paste = Array.from({ length: 60 }, (_, i) => `Line ${i + 1} of a long note about the harbor ferry and its timetable.`).join("\n");
    await ask(`${paste}\n\nReply with the one word: ready`);
    await browser.waitUntil(async () => (await place()) !== null && (await streaming()), { timeout: 120_000, timeoutMsg: "the reply to the long question never started" });
    await browser.pause(1000);
    const sent = await browser.execute(() => {
      const list = document.querySelector("[data-chat-list]") as HTMLElement;
      const all = [...document.querySelectorAll('[data-testid="chat-message"]')] as HTMLElement[];
      const reply = all[all.length - 1];
      const question = all[all.length - 2];
      const box = list.getBoundingClientRect();
      return {
        page: list.clientHeight,
        questionHeight: Math.round(question.getBoundingClientRect().height),
        // The top of the reply (its picture and row of buttons), below the top of the page.
        replyTop: Math.round(reply.getBoundingClientRect().top - box.top),
      };
    });
    console.log(`e2e: view | a question taller than the page | ${JSON.stringify(sent)}`);
    expect(sent.questionHeight).toBeGreaterThan(sent.page);
    expect(sent.replyTop).toBeGreaterThan(0);
    expect(sent.replyTop).toBeLessThanOrEqual(sent.page - 100);
    await waitForReplyDone(600_000);
    await nothingAroundMoved();
  });

  it("holds the end at the bottom when the window changes size", async function () {
    this.timeout(300_000);
    const size = await browser.getWindowSize();
    await browser.setWindowSize(size.width, Math.max(520, size.height - 220));
    await browser.pause(1500);
    const smaller = await place();
    said("a smaller window", smaller);
    endAtTheBottom(smaller);
    await browser.setWindowSize(size.width, size.height);
    await browser.pause(1500);
    const back = await place();
    said("the window as it was", back);
    endAtTheBottom(back);
  });

  it("opens the conversation later on its end", async function () {
    this.timeout(600_000);
    await browser.execute(() => location.reload());
    await browser.pause(2000);
    await waitForChat();
    await browser.pause(3000);
    const offer = await $('[data-testid="continue-last"]');
    await offer.waitForDisplayed({ timeout: 60_000, timeoutMsg: "the start page never offered the conversation" });
    await offer.click();
    await browser.waitUntil(async () => (await place()) !== null, { timeout: 180_000, timeoutMsg: "the conversation never opened" });
    await browser.pause(4000);
    const opened = await place();
    said("opened again", opened);
    endAtTheBottom(opened);
    // And it stays there.
    await browser.pause(3000);
    endAtTheBottom(await place());
  });
});
