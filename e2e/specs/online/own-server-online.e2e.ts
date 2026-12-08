// With a plan and a server of the person's own: the dial's position for
// hard and up-to-date questions, and an easy question kept on the server
// when it is as good as the everyday online model. Decide-only: no reply
// is generated online, so no credits are spent. A second engine on this
// computer stands in for the server (models/_standInServer.ts).
//
// The app's own models must be small ones, or Auto has no reason to pick
// the server: run it on the kept 2B folder.
//
//   YOAI_E2E_LONG=1 YOAI_E2E_MODELS_DIR=~/.cache/yoai-models-2b node e2e/run.mjs online --spec <this file>
import { readFileSync } from "node:fs";
import { invoke, invokeLong, scrollTo, shot, waitForChat } from "../models/_helpers";
import { SERVED_AS, SERVER_URL, startStandInServer, stopStandInServer } from "../models/_standInServer";
import { APP_LOG, ONLINE_MODEL, cheapPicks, haveIdentity, setRoutingPrefs, signInAsTestIdentity } from "./_online";

type Route = { model: string; reason: string };
const PICKS = {
  onlineEveryday: `online:${ONLINE_MODEL}`,
  onlineHard: `online:${ONLINE_MODEL}`,
  onlineHardCode: `online:${ONLINE_MODEL}`,
  onlineHardGeneral: `online:${ONLINE_MODEL}`,
};
const EASY = "Write a function that adds two numbers.";
const HARD = "Design a lock-free queue for many producers and one consumer, and prove it is linearizable.";
const route = (extra: Record<string, unknown>) =>
  invoke<Route>("route_model", { mode: "online-offline", query: EASY, task: "code", difficulty: "easy", lean: "balanced", ...PICKS, ...extra });

/** The router's own note of its last "as good" check against the server. */
function lastServerCheck(): string {
  const lines = readFileSync(APP_LOG, "utf8").split("\n").filter((l) => l.includes("[router] as-good check, your server"));
  return lines.pop() ?? "";
}

describe("a plan and your own server", () => {
  before(async function () {
    if (!process.env.YOAI_E2E_LONG || process.platform !== "linux" || !haveIdentity()) return;
    await startStandInServer();
  });

  after(async () => {
    stopStandInServer();
    await Promise.race([
      (async () => {
        await invoke("remove_external_engine").catch(() => undefined);
        await setRoutingPrefs({ routingOnlineShare: null, chatServerPref: null }).catch(() => undefined);
      })(),
      new Promise((r) => setTimeout(r, 8_000)),
    ]);
  });

  it("hard and up-to-date questions go online, the rest stays on their own hardware; an easy question is kept on a server that is as good", async function () {
    if (!process.env.YOAI_E2E_LONG || process.platform !== "linux" || !haveIdentity()) this.skip();
    this.timeout(900_000);
    await waitForChat();
    const session = await signInAsTestIdentity();
    expect(session.tier).toBe("pro");
    await setRoutingPrefs({ ...cheapPicks(), onlineEntitled: "yes", routingOnlineShare: null, chatServerPref: null });
    await invoke("remove_external_engine").catch(() => undefined);

    // The dial, as someone with a plan sees it: four positions.
    await browser.url("tauri://localhost/online-models/");
    await browser.pause(3_000);
    await browser.url("tauri://localhost/settings/");
    await (await $('[data-testid="dial-hard"]')).waitForExist({ timeout: 60_000 });
    const positions = (await browser.execute(() => [...document.querySelectorAll('[data-testid^="dial-"]')].map((b) => (b as HTMLElement).innerText.split("\n")[0].trim()))) as string[];
    console.log(`e2e: dial positions ${JSON.stringify(positions)}`);
    expect(positions).toEqual(["Online-first", "Balanced", "Hard and up-to-date only", "Local-first"]);

    // Chosen in Settings, the router reads it from there (no dial sent).
    await scrollTo('[data-testid="dial-hard"]');
    await (await $('[data-testid="dial-hard"]')).click();
    await browser.waitUntil(async () => browser.execute(() => document.querySelector('[data-testid="dial-hard"]')?.getAttribute("aria-pressed") === "true"), { timeout: 10_000 });
    await browser.pause(1_000);
    await shot("own-server-online-01-dial");

    const easyAlone = await route({});
    console.log(`e2e: hard-only, easy, no server | ${easyAlone.model} | ${easyAlone.reason}`);
    expect(easyAlone.model.startsWith("online:")).toBe(false);
    expect(easyAlone.model.startsWith("external:")).toBe(false);

    const hard = await route({ query: HARD, difficulty: "hard" });
    console.log(`e2e: hard-only, hard | ${hard.model} | ${hard.reason}`);
    expect(hard.model.startsWith("online:")).toBe(true);
    expect(hard.reason).toContain("a hard question");

    const live = await route({ query: "What is the weather in Lisbon today?", task: "general", difficulty: "unknown" });
    console.log(`e2e: hard-only, live web | ${live.model} | ${live.reason}`);
    expect(live.model.startsWith("online:")).toBe(true);

    // The server connected: the easy question goes to it, never online.
    const info = await invokeLong<{ healthy: boolean; models: string[]; tps: number | null }>("set_external_engine", { url: SERVER_URL }, 300_000);
    console.log(`e2e: connected | ${JSON.stringify(info.models)} | ${info.tps ? Math.round(info.tps) : "?"} tok/s`);
    expect(info.healthy).toBe(true);
    const easyServer = await route({});
    console.log(`e2e: hard-only, easy, server | ${easyServer.model} | ${easyServer.reason}`);
    expect(easyServer.model).toBe(`external:${SERVED_AS}`);
    const hardServer = await route({ query: HARD, difficulty: "hard" });
    console.log(`e2e: hard-only, hard, server | ${hardServer.model} | ${hardServer.reason}`);
    expect(hardServer.model.startsWith("online:")).toBe(true);

    // Balanced: the router compares the server with the everyday online
    // model and says which way it went; the answer follows what it said.
    const balanced = await route({ onlineShare: "balanced" });
    const check = lastServerCheck();
    console.log(`e2e: balanced, easy, server | ${balanced.model} | ${balanced.reason}`);
    console.log(`e2e: the router's check | ${check.slice(check.indexOf("[router]"))}`);
    expect(check).not.toBe("");
    if (check.trimEnd().endsWith("-> server")) {
      expect(balanced.model).toBe(`external:${SERVED_AS}`);
      expect(balanced.reason).toContain("kept on your server: as good for this question");
    } else {
      expect(balanced.model.startsWith("online:")).toBe(true);
    }

    // "This computer" for chat: the server is never asked.
    await setRoutingPrefs({ chatServerPref: "device" });
    const here = await route({});
    console.log(`e2e: hard-only, easy, this computer | ${here.model} | ${here.reason}`);
    expect(here.model.startsWith("external:")).toBe(false);
    expect(here.model.startsWith("online:")).toBe(false);
  });
});
