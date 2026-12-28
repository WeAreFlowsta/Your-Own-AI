// Conversations deleted on one device while the other is open stay deleted
// (devices-live.sh with DEVICES_CONV_DELETE=1, after its four phases; Eric
// 12-16: two conversations he deleted "synced back pretty quickly" with
// another device of his open).
//   i (device A driven, B open on the rendezvous): A deletes every
//     conversation on its Conversations page, the way a person does, and
//     the page is read again every 15 s for seven minutes: none may return.
//   j (device B driven, A open): the same conversations go from B, and
//     stay gone for three minutes.
// The conversations' start times go from phase i to phase j in a file.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { waitForChat, invoke, shot } from "../models/_helpers";

const PHASE = process.env.CONV_DELETED_PHASE ?? "";
const FILE = process.env.CONV_DELETED_FILE ?? "";
type Row = { hash: string; started_at: number; source?: string | null; title?: string | null; agent_key?: string };

const ais = () =>
  browser.execute(async () => {
    const t = (window as any).__TAURI__;
    const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
    return (((await store.get("custom-ais")) || []) as any[]).map((a) => a.agentPubKey).filter(Boolean) as string[];
  });
/** Every conversation the records hold now, read fresh, across the AIs. */
const held = async (): Promise<Row[]> => {
  const out: Row[] = [];
  for (const agent of await ais()) {
    const rows = await invoke<Row[]>("get_conversations", { agentKey: agent, maxAgeSecs: null, caller: "e2e" }).catch(() => [] as Row[]);
    out.push(...rows);
  }
  return out;
};
/** The rows the Conversations page shows after opening it again. */
const shown = async (): Promise<number> => {
  await browser.url("tauri://localhost/chat/");
  await browser.pause(500);
  await browser.url("tauri://localhost/conversations/");
  await (await $('[data-testid="conversations-page"]')).waitForExist({ timeout: 60_000 });
  await browser.pause(4_000);
  return browser.execute(() => document.querySelectorAll('[data-testid="conversations-row"]').length);
};
const brief = (rows: Row[]) => rows.map((r) => `${r.hash.slice(0, 10)}@${r.started_at}${r.source ? `(${r.source.slice(0, 14)})` : ""}`);

describe(`deleted conversations, phase ${PHASE}`, () => {
  it(PHASE === "i" ? "I: deleted on A with B open, none comes back" : "J: they go from B and stay gone", async function () {
    this.timeout(1_500_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });
    if (PHASE === "i") {
      // The conversation both devices wrote in has to be here first.
      await browser.waitUntil(async () => (await shown()) > 0, { timeout: 300_000, interval: 5_000, timeoutMsg: "A's Conversations page listed nothing to delete" });
      const before = await held();
      const rowsBefore = await shown();
      console.log(`e2e: conv-deleted | A holds ${before.length} in its records, the page shows ${rowsBefore}: ${JSON.stringify(brief(before))}`);
      expect(before.length).toBeGreaterThan(0);
      writeFileSync(FILE, JSON.stringify(before.map((r) => r.started_at)));
      await (await $('[data-testid="conversations-select-all"]')).click();
      await (await $('[data-testid="conversations-delete-selected"]')).click();
      const confirm = await $('[data-testid="conversations-delete-confirm"]');
      await confirm.waitForDisplayed({ timeout: 30_000 });
      await shot("conv-deleted-dialog");
      await browser.execute(() => {
        const box = document.querySelector('[data-testid="conversations-delete-confirm"]');
        const b = [...(box?.querySelectorAll("button") ?? [])].find((x) => /^Delet/.test((x as HTMLElement).innerText.trim())) as HTMLElement | undefined;
        b?.click();
      });
      await browser.waitUntil(async () => !(await confirm.isDisplayed().catch(() => false)), { timeout: 300_000, interval: 2_000, timeoutMsg: "the delete dialog never closed" });
      const deletedAt = Date.now();
      const starts = new Set(before.map((r) => r.started_at));
      const looks: string[] = [];
      let back: Row[] = [];
      let backOnPage = 0;
      while (Date.now() - deletedAt < 420_000) {
        const now = (await held()).filter((r) => starts.has(r.started_at));
        const page = await shown();
        looks.push(`${Math.round((Date.now() - deletedAt) / 1000)}s:${now.length}/${page}`);
        if (now.length > back.length) back = now;
        backOnPage = Math.max(backOnPage, page);
        await browser.pause(15_000);
      }
      console.log(`e2e: conv-deleted | looks (seconds: in the records / on the page): ${looks.join(" ")}`);
      console.log(`e2e: conv-deleted | came back on A: ${JSON.stringify(brief(back))}; most rows on the page after the delete: ${backOnPage}`);
      await shot("conv-deleted-a");
      const backup = await invoke<Record<string, unknown>>("vault_backup_now").catch((e) => ({ error: String(e) }));
      console.log(`e2e: conv-deleted | backup ${JSON.stringify(backup).slice(0, 200)}`);
      expect(back).toEqual([]);
      expect(backOnPage).toBe(0);
    } else if (PHASE === "j") {
      expect(existsSync(FILE)).toBe(true);
      const starts = new Set(JSON.parse(readFileSync(FILE, "utf8")) as number[]);
      const mine = async () => (await held()).filter((r) => starts.has(r.started_at));
      const first = await mine();
      console.log(`e2e: conv-deleted | B starts with ${first.length} of the deleted ones: ${JSON.stringify(brief(first))}; the page shows ${await shown()}`);
      const started = Date.now();
      await browser.waitUntil(async () => (await mine()).length === 0 && (await shown()) === 0, { timeout: 600_000, interval: 10_000, timeoutMsg: "the conversations deleted on A were still on B after ten minutes" });
      console.log(`e2e: conv-deleted | gone from B after ${Math.round((Date.now() - started) / 1000)} s`);
      const looks: string[] = [];
      let worst = 0;
      const from = Date.now();
      while (Date.now() - from < 180_000) {
        const n = (await mine()).length;
        const page = await shown();
        looks.push(`${Math.round((Date.now() - from) / 1000)}s:${n}/${page}`);
        worst = Math.max(worst, n, page);
        await browser.pause(15_000);
      }
      console.log(`e2e: conv-deleted | B's looks after: ${looks.join(" ")}`);
      await shot("conv-deleted-b");
      expect(worst).toBe(0);
    } else {
      throw new Error("set CONV_DELETED_PHASE to i or j");
    }
  });
});
