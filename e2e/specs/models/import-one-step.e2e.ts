// Importing is one step: the file is read and its conversations go into the
// chosen AI, the card says where they are with links to see them, and the
// Imports page can be found from Settings and from Conversations (a field
// report, 2026-12-23: Imports was looked for in Settings, and a read import
// looked finished while it still had to be added to an AI).
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { waitForChat, invoke, shot } from "./_helpers";

type MapData = { groups: { id: string; conversations: number }[] };
const GROUP = "conversations:import:perplexity";
const click = (testId: string) => browser.execute((t) => (document.querySelector(`[data-testid="${t}"]`) as HTMLElement | null)?.click(), testId);
const path = () => browser.execute(() => location.pathname);

describe("importing in one step", () => {
  it("a picked file lands in the AI, says so with links, and Imports is reachable from Settings and Conversations", async function () {
    this.timeout(600_000);
    await waitForChat();
    const dir = mkdtempSync(join(tmpdir(), "yoai-one-step-"));
    const file = join(dir, "perplexity-export.json");
    const thread = (n: number, title: string, q: string, a: string) => ({
      context_title: title,
      context_uuid: `00000000-0000-4000-8000-00000000001${n}`,
      created_at: `2026-04-0${n}T10:00:00.000Z`,
      mode: "concise",
      entries: [{ query: q, answer: a, created_at: `2026-04-0${n}T10:00:05.000Z` }],
    });
    writeFileSync(file, JSON.stringify({ conversations: [
      thread(1, "Tide tables", "When is high tide at Tazacorte?", "Twice a day, about six hours apart."),
      thread(2, "Bread flour", "Which flour suits a country loaf?", "A strong white flour with some wholemeal."),
    ] }));
    const aiName = await browser.execute(async () => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      return ((((await store.get("custom-ais")) || []) as { name?: string }[])[0]?.name ?? "");
    });

    // Settings has a door to Imports.
    await browser.url("tauri://localhost/settings/");
    await (await $('[data-testid="settings-open-imports"]')).waitForExist({ timeout: 60_000 });
    await click("settings-open-imports");
    await browser.waitUntil(async () => (await path()).includes("/add-ons/imports"), { timeout: 30_000, timeoutMsg: "Settings did not open Imports" });

    // One step: no second button is pressed.
    await browser.waitUntil(() => browser.execute(() => typeof (window as any).__yoaiImport === "function"), { timeout: 60_000, timeoutMsg: "the import card never mounted" });
    await browser.execute((p) => { void (window as any).__yoaiImport(p); }, file);
    const landed = await $('[data-testid="import-landed"]');
    await landed.waitForExist({ timeout: 300_000 });
    const said = (await landed.getText()).replace(/\s+/g, " ");
    console.log(`e2e: the card says: ${said}`);
    expect(said).toContain(`2 conversations from Perplexity are now in ${aiName}.`);
    expect(said).toContain("See them in Conversations");
    expect(said).toContain("See them on the Memory map");
    expect(await (await $('[data-testid="import-read-next"]')).isExisting()).toBe(false);
    // The Map counts from the list of conversations the app keeps, which is
    // read again a moment after the card speaks.
    await browser.waitUntil(async () => ((await invoke<MapData>("memory_map", { view: null })).groups ?? []).some((g) => g.id === GROUP && g.conversations === 2), { timeout: 30_000, interval: 500, timeoutMsg: "the Map never counted the two imported conversations" });
    await shot("import-one-step");

    // The two links go where they say.
    await click("import-see-map");
    await (await $('[data-testid="memory-map-stage"] canvas')).waitForExist({ timeout: 60_000 });
    await browser.url("tauri://localhost/add-ons/imports/");
    await browser.waitUntil(() => browser.execute(() => typeof (window as any).__yoaiImport === "function"), { timeout: 60_000 });

    // Conversations has a door to Imports too.
    await browser.url("tauri://localhost/conversations/");
    await (await $('[data-testid="conversations-bring-in"]')).waitForExist({ timeout: 60_000 });
    await shot("conversations-bring-in");
    await click("conversations-bring-in");
    await browser.waitUntil(async () => (await path()).includes("/add-ons/imports"), { timeout: 30_000, timeoutMsg: "Conversations did not open Imports" });
  });
});
