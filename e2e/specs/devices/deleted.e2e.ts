// An AI deleted on one device goes from the other (devices-live.sh, after
// its own phases, with both devices on this build):
//   g (device A driven): A deletes the AI both devices hold, through the
//     dialog on Your AIs, and backs up. A's list of deletes names it.
//   h (device B driven): B, which still had the AI, reads A's list from
//     its Vault's copy: the AI is gone from B, and B's own list of deletes
//     names it too, so B never hands it back.
// The AI is found by its founding key, the same on both devices; the key
// goes from phase g to phase h in a file (DELETED_FILE).
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { waitForChat, invoke, shot } from "../models/_helpers";

const PHASE = process.env.DELETED_PHASE ?? "";
const NAME = process.env.DEVICES_NAME ?? "";
const FILE = process.env.DELETED_FILE ?? "";
type Ai = { id: string; name: string; agent: string; founding: string };

const read = (key: string) =>
  browser.execute(async (k: string) => {
    const t = (window as any).__TAURI__;
    const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
    return (await store.get(k)) || [];
  }, key);
const ais = async (): Promise<Ai[]> => ((await read("custom-ais")) as any[]).map((a) => ({ id: a.id ?? "", name: a.name ?? "", agent: a.agentPubKey ?? "", founding: a.foundingKey ?? a.agentPubKey ?? "" }));
const deleted = async () => ((await read("deleted-ais")) as { founding: string; at: number }[]).map((d) => d.founding);
const press = async (sel: string) => {
  const el = await $(sel);
  await el.waitForExist({ timeout: 30_000 });
  await browser.execute((s: string) => (document.querySelector(s) as HTMLElement | null)?.click(), sel);
};

describe(`a deleted AI, phase ${PHASE}`, () => {
  it(PHASE === "g" ? "G: A deletes an AI both devices hold, and backs up" : "H: the AI goes from B, and B keeps the delete on record", async function () {
    this.timeout(1_200_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });
    if (PHASE === "g") {
      expect(NAME).toBeTruthy();
      const who = (await ais()).find((a) => a.name === NAME && a.founding);
      console.log(`e2e: deleted | A holds ${JSON.stringify((await ais()).map((a) => a.name))}`);
      expect(who).toBeTruthy();
      await browser.url("tauri://localhost/your-ais/");
      await press(`[data-ai-id="${who!.id}"] [title="Delete AI"]`);
      await (await $('[data-testid="delete-ai-words"]')).waitForDisplayed({ timeout: 30_000 });
      const words = await browser.execute(() => (document.querySelector('[data-testid="delete-ai-words"]') as HTMLElement | null)?.innerText ?? "");
      console.log(`e2e: deleted | the dialog on A: ${JSON.stringify(words.replace(/\s+/g, " "))}`);
      expect(words).toContain("on your other devices when they next connect");
      await press('[data-testid="delete-ai-purge"]');
      await browser.waitUntil(async () => !(await ais()).some((a) => a.founding === who!.founding), { timeout: 180_000, interval: 2_000, timeoutMsg: "the AI was still on A three minutes after the delete" });
      expect(await deleted()).toContain(who!.founding);
      // The list of deletes rides the settings this device publishes.
      const backup = await invoke<Record<string, unknown>>("vault_backup_now");
      console.log(`e2e: deleted | backup ${JSON.stringify(backup).slice(0, 300)}`);
      expect(backup.manifest).toBe("written");
      writeFileSync(FILE, who!.founding);
      await shot("deleted-a");
    } else if (PHASE === "h") {
      expect(existsSync(FILE)).toBe(true);
      const founding = readFileSync(FILE, "utf8").trim();
      const before = await ais();
      console.log(`e2e: deleted | B starts with ${JSON.stringify(before.map((a) => [a.name, a.founding === founding]))}`);
      const started = Date.now();
      await browser.waitUntil(async () => !(await ais()).some((a) => a.founding === founding), { timeout: 900_000, interval: 5_000, timeoutMsg: "the AI deleted on A was still on B after fifteen minutes" });
      console.log(`e2e: deleted | gone from B after ${Math.round((Date.now() - started) / 1000)} s (it was ${before.some((a) => a.founding === founding) ? "" : "NOT "}on B when B started)`);
      await browser.waitUntil(async () => (await deleted()).includes(founding), { timeout: 60_000, interval: 2_000, timeoutMsg: "B did not keep the delete on record" });
      // It stays gone through another look at the other device's settings.
      await invoke("vault_backup_now").catch(() => undefined);
      await browser.pause(20_000);
      expect((await ais()).some((a) => a.founding === founding)).toBe(false);
      await browser.url("tauri://localhost/your-ais/");
      await browser.pause(2_000);
      expect(await browser.execute(() => document.body.innerText)).not.toContain(NAME);
      await shot("deleted-b");
    } else {
      throw new Error("set DELETED_PHASE to g or h");
    }
  });
});
