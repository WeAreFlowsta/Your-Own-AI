// Settings > Routing, as someone without a plan sees it and then with one.
// No plan: their own hardware first, the job list, one line for online.
// A plan: the dial first, the job list, their own hardware after. How
// routing decides is last in both. Pictures (e2e/shots/routing-*.png)
// plus the order of the section's headings.
import { shot, waitForChat } from "../models/_helpers";
import { haveIdentity, signInAsTestIdentity } from "./_online";

const headings = () =>
  browser.execute(() =>
    // On screen only: what a closed list holds is not shown.
    [...document.querySelectorAll("#settings-routing h3, #settings-routing h4")].filter((h) => (h as HTMLElement).offsetParent !== null).map((h) => (h as HTMLElement).innerText.trim()),
  ) as Promise<string[]>;

async function scrollToHeading(text: string) {
  await browser.execute((t: string) => {
    const h = [...document.querySelectorAll("#settings-routing h2, #settings-routing h3, #settings-routing h4")].find((x) => (x as HTMLElement).innerText.trim() === t) as HTMLElement | undefined;
    h?.scrollIntoView({ block: "start", behavior: "instant" as ScrollBehavior });
  }, text);
  await browser.pause(400);
}

async function openRouting() {
  await browser.url("tauri://localhost/settings/");
  await (await $("#settings-routing")).waitForExist({ timeout: 60_000 });
  await browser.pause(2_000);
}

describe("Settings > Routing, with no plan and with one", () => {
  it("without a plan: offline settings for everyone, one line for online", async function () {
    this.timeout(180_000);
    await waitForChat();
    await openRouting();
    const h = await headings();
    console.log(`e2e: no plan headings ${JSON.stringify(h)}`);
    expect(h.indexOf("On your own hardware")).toBeGreaterThanOrEqual(0);
    expect(h.indexOf("On your own hardware")).toBeLessThan(h.indexOf("Where each job runs"));
    expect(h.indexOf("Where each job runs")).toBeLessThan(h.indexOf("Online models"));
    expect(h.indexOf("Online models")).toBeLessThan(h.indexOf("How routing decides"));
    // No online controls without a plan.
    expect(h).not.toContain("How much goes online");
    await scrollToHeading("Routing");
    await shot("routing-noplan-1");
    await scrollToHeading("Online models");
    await shot("routing-noplan-2");
  });

  it("with a plan: the online settings in order under Online models", async function () {
    if (!haveIdentity()) this.skip();
    this.timeout(240_000);
    const session = await signInAsTestIdentity();
    expect(session.tier).toBe("pro");
    // The page reads the plan when it loads.
    await browser.url("tauri://localhost/online-models/");
    await browser.pause(3_000);
    await openRouting();
    await browser.waitUntil(async () => (await headings()).includes("How much goes online"), { timeout: 60_000, timeoutMsg: "the online settings never showed" });
    await browser.pause(1_500);
    const h = await headings();
    console.log(`e2e: plan headings ${JSON.stringify(h)}`);
    const at = (t: string) => h.indexOf(t);
    for (const [a, b] of [
      ["How much goes online", "Where each job runs"],
      ["Where each job runs", "On your own hardware"],
      ["On your own hardware", "How routing decides"],
    ]) {
      expect(at(a)).toBeGreaterThanOrEqual(0);
      expect(at(a)).toBeLessThan(at(b));
    }
    // The list is closed: the models Auto may use are one step deeper.
    expect(h).not.toContain("Models automatic routing may use");
    await scrollToHeading("Routing");
    await shot("routing-plan-1");
    await scrollToHeading("Where each job runs");
    await shot("routing-plan-2");
    await scrollToHeading("On your own hardware");
    await shot("routing-plan-3");
    await scrollToHeading("How routing decides");
    await shot("routing-plan-4");
  });
});
