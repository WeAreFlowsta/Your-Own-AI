// Settings > Routing with a plan: the dial, the closed job list, a job put
// on this computer, and the spending rules by the NAME of the model that
// takes each question (an everyday question, a new question after a hard
// answer, and a long message must not land on the Hard model).
// Decide-only: the router is asked where a question would go and no reply
// is generated online, so no credits are spent.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-4b node e2e/run.mjs online --spec <this file>
import { invoke, scrollTo, shot, waitForChat } from "../models/_helpers";
import { ONLINE_MODEL, haveIdentity, setRoutingPrefs, signInAsTestIdentity } from "./_online";

type Route = { model: string; reason: string };
const EVERYDAY = `online:${ONLINE_MODEL}`;
const HARD_MODEL = process.env.YOAI_E2E_HARD_MODEL ?? "online:gpt-6.3-astra";
const PICKS = { onlineEveryday: EVERYDAY, onlineHard: HARD_MODEL, onlineHardCode: HARD_MODEL, onlineHardGeneral: HARD_MODEL };
const PLAIN = "What is a good name for a bakery's winter newsletter?";
const HARD = "Design a lock-free queue for many producers and one consumer, and prove it is linearizable.";
const route = (extra: Record<string, unknown>) =>
  invoke<Route>("route_model", { mode: "online-offline", query: PLAIN, task: "general", difficulty: "unknown", lean: "balanced", onlineShare: "frontier", ...PICKS, ...extra });

const text = (sel: string) => browser.execute((s: string) => (document.querySelector(s) as HTMLElement | null)?.innerText ?? "", sel);
const there = (sel: string) => browser.execute((s: string) => !!document.querySelector(s), sel);
const PLACES = { routingPlaceEveryday: null, routingPlaceHard: null, routingPlaceLead: null, routingPlaceReading: null, routingPlaceHands: null };

describe("where each job runs, with a plan", () => {
  after(async () => {
    await Promise.race([setRoutingPrefs({ ...PLACES, routingOnlineShare: null }).catch(() => undefined), new Promise((r) => setTimeout(r, 8_000))]);
  });

  it("an everyday question, a new question after a hard one and a long message do not take the Hard model", async function () {
    if (!process.env.YOAI_E2E_LONG || process.platform !== "linux" || !haveIdentity()) this.skip();
    this.timeout(600_000);
    await waitForChat();
    const session = await signInAsTestIdentity();
    expect(session.tier).toBe("pro");
    await setRoutingPrefs({ ...PLACES, onlineEntitled: "yes", routingOnlineShare: null });

    const plain = await route({});
    console.log(`e2e: routing spend | an ordinary question | ${plain.model} | ${plain.reason}`);
    expect(plain.model).toBe(EVERYDAY);

    const hard = await route({ query: HARD, task: "reasoning", difficulty: "hard" });
    console.log(`e2e: routing spend | a hard question | ${hard.model} | ${hard.reason}`);
    expect(hard.model).toBe(HARD_MODEL);

    // After the hard answer: "tell me more" stays with the model that gave
    // it; a question with a subject of its own is routed afresh.
    const before = { prevSide: "online", prevModel: HARD_MODEL, prevTask: "reasoning" };
    const more = await route({ query: "tell me more", ...before });
    console.log(`e2e: routing spend | "tell me more" after it | ${more.model} | ${more.reason}`);
    expect(more.model).toBe(HARD_MODEL);
    const fresh = await route({ query: "and what is the capital of France?", ...before });
    console.log(`e2e: routing spend | a new question after it | ${fresh.model} | ${fresh.reason}`);
    expect(fresh.model).not.toBe(HARD_MODEL);
    expect(fresh.model).toBe(EVERYDAY);

    // A message too long for this computer: the Everyday model when its
    // window holds it.
    const long = await route({ turnTokens: 220_000 });
    console.log(`e2e: routing spend | a long message | ${long.model} | ${long.reason}`);
    expect(long.reason).toContain("too long for any model on this device");
    expect(long.model).toBe(EVERYDAY);
    const longHard = await route({ query: HARD, task: "reasoning", difficulty: "hard", turnTokens: 220_000 });
    console.log(`e2e: routing spend | a long hard message | ${longHard.model} | ${longHard.reason}`);
    expect(longHard.model).toBe(HARD_MODEL);
  });

  it("the screen: one dial, a closed list, and a job put on this computer stays there", async function () {
    if (!process.env.YOAI_E2E_LONG || process.platform !== "linux" || !haveIdentity()) this.skip();
    this.timeout(600_000);
    await browser.url("tauri://localhost/settings/");
    await (await $('[data-testid="dial-balanced"]')).waitForExist({ timeout: 60_000 });
    await browser.pause(2_000);
    expect(await text('[data-testid="routing-jobs-summary"]')).toBe("Every job is on Recommended.");
    expect(await there('[data-testid="job-everyday"]')).toBe(false);
    await scrollTo("#settings-routing");
    await browser.pause(300);
    await shot("routing-jobs-10-plan-closed");
    if (await there('[data-testid="routing-went"]')) {
      console.log(`e2e: routing jobs | where your questions went: ${JSON.stringify(await text('[data-testid="routing-went"]'))}`);
      await scrollTo('[data-testid="routing-went"]');
      await browser.pause(300);
      await shot("routing-jobs-11-plan-went");
    }

    await scrollTo('[data-testid="routing-jobs-open"]');
    await (await $('[data-testid="routing-jobs-open"]')).click();
    await (await $('[data-testid="job-hard"]')).waitForExist({ timeout: 10_000 });
    for (const job of ["everyday", "hard", "fresh"]) {
      console.log(`e2e: routing jobs | ${job}: ${JSON.stringify(await text(`[data-testid="job-${job}"]`))}`);
      expect(await text(`[data-testid="job-${job}-choice"]`)).toContain("Recommended");
    }
    await scrollTo('[data-testid="routing-jobs"]');
    await browser.pause(300);
    await shot("routing-jobs-12-plan-open");

    // "Needs current information" offers only models that can search.
    await scrollTo('[data-testid="job-fresh-choice"]');
    await (await $('[data-testid="job-fresh-choice"]')).click();
    await browser.pause(500);
    const searchers = (await browser.execute(() => [...document.querySelectorAll('[data-testid^="job-fresh-pick-"]')].map((b) => (b as HTMLElement).innerText.split("\n")[0]))) as string[];
    console.log(`e2e: routing jobs | live web models offered: ${JSON.stringify(searchers)}`);
    expect(searchers.length).toBeGreaterThan(1);
    // Fewer than every chat model: the ones the catalog marks as able to search.
    const everyModel = (await invoke<{ id: string }[]>("list_online_models")).length;
    console.log(`e2e: routing jobs | ${searchers.length - 1} of ${everyModel} online models can search`);
    expect(searchers.length - 1).toBeLessThan(everyModel);
    await browser.keys("Escape");
    await browser.execute(() => (document.querySelector(".fixed.inset-0.z-40") as HTMLElement | null)?.click());

    // Hard questions on this computer: the menu, then the router.
    await scrollTo('[data-testid="job-hard-choice"]');
    await (await $('[data-testid="job-hard-choice"]')).click();
    await (await $('[data-testid="job-hard-pick-device"]')).waitForExist({ timeout: 10_000 });
    await browser.pause(300);
    await shot("routing-jobs-13-plan-hard-menu");
    await (await $('[data-testid="job-hard-pick-device"]')).click();
    await browser.waitUntil(async () => (await text('[data-testid="job-hard-choice"]')).includes("This computer"), { timeout: 10_000 });
    await browser.pause(1_000);
    const home = await route({ query: HARD, task: "reasoning", difficulty: "hard" });
    console.log(`e2e: routing jobs | a hard question, Hard on this computer | ${home.model} | ${home.reason}`);
    expect(home.model.startsWith("online:")).toBe(false);
    expect(home.reason).toBe("offline: your choice for hard questions");
    // An ordinary question is not the Hard job: it goes where it went.
    const plain = await route({});
    console.log(`e2e: routing jobs | an ordinary question meanwhile | ${plain.model} | ${plain.reason}`);
    expect(plain.model).toBe(EVERYDAY);

    // Back on Recommended.
    await scrollTo('[data-testid="routing-jobs-reset"]');
    await (await $('[data-testid="routing-jobs-reset"]')).click();
    await browser.waitUntil(async () => (await text('[data-testid="job-hard-choice"]')).includes("Recommended"), { timeout: 10_000 });
    await browser.pause(1_000);
    const again = await route({ query: HARD, task: "reasoning", difficulty: "hard" });
    console.log(`e2e: routing jobs | a hard question, Recommended again | ${again.model} | ${again.reason}`);
    expect(again.model).toBe(HARD_MODEL);
  });
});
