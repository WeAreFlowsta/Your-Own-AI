// Settings, Appearance: the theme (Light, Dark, or Auto with the computer)
// and the highlight color apply at once, and are still there after the
// page is loaded again.
import { waitForChat, shot } from "./_helpers";

const look = () =>
  browser.execute(() => ({
    light: document.documentElement.classList.contains("theme-light") || document.body.classList.contains("theme-light"),
    dark: document.documentElement.classList.contains("theme-dark") || document.body.classList.contains("theme-dark"),
    highlight: document.documentElement.dataset.highlight ?? "",
    computerDark: window.matchMedia("(prefers-color-scheme: dark)").matches,
    page: getComputedStyle(document.body).getPropertyValue("--bg-main").trim(),
    solid: getComputedStyle(document.documentElement).getPropertyValue("--highlight-solid").trim(),
  }));

async function openAppearance() {
  await browser.url("tauri://localhost/settings/");
  await (await $('[data-testid="theme-light"]')).waitForExist({ timeout: 60_000 });
  await browser.execute(() => document.querySelector('[data-testid="theme-light"]')?.scrollIntoView({ block: "center" }));
}

const press = (testId: string) => browser.execute((id: string) => (document.querySelector(`[data-testid="${id}"]`) as HTMLElement).click(), testId);

describe("the look of the app", () => {
  before(async function () {
    this.timeout(300_000);
    await waitForChat();
  });

  after(async () => {
    // As a new install has it: Auto, and the first highlight.
    await openAppearance().catch(() => {});
    await press("theme-auto").catch(() => {});
    await press("highlight-ocean").catch(() => {});
  });

  it("changes theme at once, follows the computer on Auto, and keeps the choice", async function () {
    this.timeout(300_000);
    await openAppearance();
    await press("theme-light");
    await browser.waitUntil(async () => (await look()).light, { timeout: 10_000, timeoutMsg: "Light did not apply" });
    const light = await look();
    expect(light.dark).toBe(false);
    await shot("appearance-light");

    await press("theme-dark");
    await browser.waitUntil(async () => (await look()).dark, { timeout: 10_000, timeoutMsg: "Dark did not apply" });
    const dark = await look();
    expect(dark.light).toBe(false);
    // The page really changed, not only a class.
    expect(dark.page).not.toBe(light.page);
    await shot("appearance-dark");

    // Still dark after the page is loaded again.
    await openAppearance();
    expect((await look()).dark).toBe(true);

    await press("theme-auto");
    await browser.waitUntil(async () => { const l = await look(); return l.computerDark ? l.dark : l.light; }, { timeout: 10_000, timeoutMsg: "Auto did not follow the computer" });
    const auto = await look();
    console.log(`e2e: appearance | the computer is ${auto.computerDark ? "dark" : "light"}, Auto shows ${auto.dark ? "dark" : "light"}`);
    expect(auto.dark).toBe(auto.computerDark);
    expect(auto.light).toBe(!auto.computerDark);
  });

  it("changes the highlight color at once and keeps it", async function () {
    this.timeout(300_000);
    await openAppearance();
    await press("highlight-ocean");
    await browser.waitUntil(async () => (await look()).highlight === "ocean", { timeout: 10_000 });
    const ocean = await look();
    await press("highlight-emerald");
    await browser.waitUntil(async () => (await look()).highlight === "emerald", { timeout: 10_000, timeoutMsg: "the highlight did not change" });
    const emerald = await look();
    console.log(`e2e: appearance | highlight ocean ${ocean.solid} -> emerald ${emerald.solid}`);
    expect(emerald.solid).not.toBe(ocean.solid);
    expect(await browser.execute(() => document.querySelector('[data-testid="highlight-emerald"]')?.getAttribute("aria-pressed"))).toBe("true");
    await shot("appearance-emerald");
    // Still emerald after the page is loaded again.
    await openAppearance();
    expect((await look()).highlight).toBe("emerald");
  });
});
