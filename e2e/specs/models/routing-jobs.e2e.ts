// Settings > Routing, "Where each job runs", as someone with no plan and a
// server of their own sees it: the list is closed until asked for, chat is
// one row, and a row put on "Your server" or "This computer" is where the
// router sends the question. A second engine on this computer stands in
// for the server (models/_standInServer.ts).
//
// The app's own models must be small ones, or Auto has no reason to pick
// the server: run it on the kept 2B folder.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-2b node e2e/run.mjs models --spec <this file>
import { invoke, invokeLong, scrollTo, shot, waitForChat } from "./_helpers";
import { SERVED_AS, SERVER_URL, startStandInServer, stopStandInServer } from "./_standInServer";

type Route = { model: string; reason: string };
const CODE = "Write a function that reverses a linked list.";
const route = (extra: Record<string, unknown> = {}) =>
  invoke<Route>("route_model", { mode: "offline", query: CODE, task: "code", difficulty: "easy", lean: "balanced", ...extra });

async function settings() {
  await browser.url("tauri://localhost/settings/");
  await (await $('[data-testid="routing-jobs"]')).waitForExist({ timeout: 60_000 });
  await browser.pause(1_500);
}
const text = (sel: string) => browser.execute((s: string) => (document.querySelector(s) as HTMLElement | null)?.innerText ?? "", sel);
const there = (sel: string) => browser.execute((s: string) => !!document.querySelector(s), sel);
const stored = (key: string) =>
  browser.execute(async (k: string) => {
    const store = await (window as any).__TAURI__.store.load("settings.json");
    return ((await store.get(k)) ?? "") as string;
  }, key);
async function openList() {
  if (await there('[data-testid="routing-jobs-open"]')) {
    await scrollTo('[data-testid="routing-jobs-open"]');
    await (await $('[data-testid="routing-jobs-open"]')).click();
  }
  await (await $('[data-testid="job-everyday"]')).waitForExist({ timeout: 10_000 });
}
async function pick(job: string, choice: string, shows: string) {
  await scrollTo(`[data-testid="job-${job}-choice"]`);
  await (await $(`[data-testid="job-${job}-choice"]`)).click();
  await (await $(`[data-testid="job-${job}-pick-${choice}"]`)).waitForExist({ timeout: 10_000 });
  await (await $(`[data-testid="job-${job}-pick-${choice}"]`)).click();
  await browser.waitUntil(async () => (await text(`[data-testid="job-${job}-choice"]`)).includes(shows), { timeout: 10_000, timeoutMsg: `${job} did not show ${shows}` });
  // The router reads the store mirror, written just after the click.
  await browser.pause(1_000);
}

describe("where each job runs, with no plan", () => {
  before(async function () {
    if (!process.env.YOAI_E2E_LONG || process.platform !== "linux") return;
    await startStandInServer();
  });

  after(async () => {
    stopStandInServer();
    await Promise.race([invoke("remove_external_engine").catch(() => undefined), new Promise((r) => setTimeout(r, 5_000))]);
  });

  it("is closed until asked for, has one chat row, and a row's place is where the question goes", async function () {
    if (!process.env.YOAI_E2E_LONG || process.platform !== "linux") this.skip();
    this.timeout(900_000);
    await waitForChat();
    await invoke("remove_external_engine").catch(() => undefined);

    // No server, no plan: what most people see.
    await settings();
    expect(await text('[data-testid="routing-jobs-summary"]')).toBe("Every job is on Recommended.");
    expect(await there('[data-testid="job-everyday"]')).toBe(false);
    expect(await there('[data-testid="routing-own-hardware"]')).toBe(true);
    expect(await there('[data-testid="routing-your-server"]')).toBe(false);
    expect(await there('[data-testid="dial-balanced"]')).toBe(false);
    await scrollTo('[data-testid="routing-own-hardware"]');
    await browser.pause(300);
    await shot("routing-jobs-01-no-plan-closed");

    // Opened: chat is one row; the live web and hard questions have none.
    await openList();
    expect(await text('[data-testid="job-everyday"]')).toContain("Chat questions");
    expect(await there('[data-testid="job-hard"]')).toBe(false);
    expect(await there('[data-testid="job-fresh"]')).toBe(false);
    expect(await text('[data-testid="job-everyday-line"]')).toBe("The best model here for each question");

    // A server of their own connected: every job can also go there.
    const info = await invokeLong<{ healthy: boolean; models: string[] }>("set_external_engine", { url: SERVER_URL }, 300_000);
    expect(info.healthy).toBe(true);
    expect(info.models).toContain(SERVED_AS);
    await settings();
    expect(await there('[data-testid="routing-your-server"]')).toBe(true);
    await openList();

    // The menu: Recommended, the online models behind a plan, their own hardware.
    await scrollTo('[data-testid="job-everyday-choice"]');
    await (await $('[data-testid="job-everyday-choice"]')).click();
    await (await $('[data-testid="job-everyday-pick-server"]')).waitForExist({ timeout: 10_000 });
    const menu = await text('[data-testid="job-everyday"]');
    console.log(`e2e: routing jobs | the chat menu: ${JSON.stringify(menu)}`);
    expect(menu).toContain("Needs a plan");
    expect(menu).toContain("This computer");
    expect(menu).toContain("Your server");
    await browser.pause(300);
    await shot("routing-jobs-02-no-plan-menu");
    await (await $('[data-testid="job-everyday-pick-server"]')).click();
    await browser.waitUntil(async () => (await text('[data-testid="job-everyday-choice"]')).includes("Your server"), { timeout: 10_000 });
    await browser.pause(1_000);

    // "Your server": the one chat row speaks for hard questions too.
    expect(await stored("routingPlaceEveryday")).toBe("server");
    expect(await stored("routingPlaceHard")).toBe("server");
    const onServer = await route({ query: "Say hello.", task: "general" });
    console.log(`e2e: routing jobs | your server | ${onServer.model} | ${onServer.reason}`);
    expect(onServer.model).toBe(`external:${SERVED_AS}`);

    // "This computer": never the server, though it is graded stronger for code.
    await pick("everyday", "device", "This computer");
    const here = await route();
    console.log(`e2e: routing jobs | this computer | ${here.model} | ${here.reason}`);
    expect(here.model.startsWith("external:")).toBe(false);

    // Closed again after a reload, the list says one job is set.
    await settings();
    await scrollTo('[data-testid="routing-jobs-summary"]');
    await browser.waitUntil(async () => (await text('[data-testid="routing-jobs-summary"]')) === "1 job is set by you. The rest are on Recommended.", { timeout: 10_000, timeoutMsg: `the closed list says ${JSON.stringify(await text('[data-testid="routing-jobs-summary"]'))}` });

    // Back on Recommended: the stronger of the two answers.
    await openList();
    await scrollTo('[data-testid="routing-jobs-reset"]');
    await (await $('[data-testid="routing-jobs-reset"]')).click();
    await browser.waitUntil(async () => (await text('[data-testid="job-everyday-choice"]')).includes("Recommended"), { timeout: 10_000 });
    await browser.pause(1_000);
    expect(await stored("routingPlaceEveryday")).toBe("");
    expect(await stored("routingPlaceHard")).toBe("");
    const auto = await route();
    console.log(`e2e: routing jobs | recommended | ${auto.model} | ${auto.reason}`);
    expect(auto.model).toBe(`external:${SERVED_AS}`);
    await scrollTo('[data-testid="routing-jobs"]');
    await browser.pause(300);
    await shot("routing-jobs-03-no-plan-open");
  });
});
