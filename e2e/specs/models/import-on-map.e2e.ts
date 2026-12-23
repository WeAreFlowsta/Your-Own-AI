// A Perplexity export, imported and added to an AI, is on the Map as "From
// Perplexity" without anyone asking memory to read (a field report,
// 2026-12-23: "I have imported my old Perplexity data but I don't see that
// in the Memory map"). The Map is already open when the import is added:
// the circle must arrive on the page the person is looking at.
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { waitForChat, invoke, invokeLong, shot } from "./_helpers";

type Group = { id: string; kind: string; name: string; conversations: number };
type MapData = { groups: Group[] };
type Placed = { id: string; name: string };

const map = () => invoke<MapData>("memory_map", { view: null });
const circles = async () => (((await browser.execute(() => (window as any).__yoaiMap?.placed?.() ?? [])) ?? []) as Placed[]);
const GROUP = "conversations:import:perplexity";

describe("an imported export on the Map", () => {
  it("a Perplexity export added to an AI is a From Perplexity circle, on a Map that was already open", async function () {
    this.timeout(900_000);
    await waitForChat();
    const dir = mkdtempSync(join(tmpdir(), "yoai-map-import-"));
    const file = join(dir, "perplexity-export.json");
    const thread = (n: number, title: string, q: string, a: string) => ({
      context_title: title,
      context_uuid: `00000000-0000-4000-8000-00000000000${n}`,
      created_at: `2026-03-0${n}T10:00:00.000Z`,
      mode: "concise",
      entries: [
        { query: q, answer: a, created_at: `2026-03-0${n}T10:00:05.000Z` },
        { query: `And a follow-up about ${title.toLowerCase()}?`, answer: "Yes, the same applies.", created_at: `2026-03-0${n}T10:02:00.000Z` },
      ],
    });
    writeFileSync(file, JSON.stringify({ conversations: [
      thread(1, "Importing a car to La Palma", "What papers does importing a car to La Palma need?", "The registration, proof of residence and a customs agent's filing."),
      thread(2, "Sourdough hydration", "What hydration suits a beginner's sourdough?", "About seventy percent is forgiving."),
      thread(3, "Ferry timetables", "When do ferries leave Santa Cruz de La Palma?", "Most mornings, with fewer on Sundays."),
    ] }));
    const ai = await browser.execute(async () => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { name?: string; agentPubKey?: string }[];
      return { name: ais[0]?.name ?? "", agent: ais[0]?.agentPubKey ?? "" };
    });

    // The person is on the Map.
    await browser.url("tauri://localhost/your-memory/");
    await (await $('[data-testid="memory-map-stage"] canvas')).waitForExist({ timeout: 60_000 });

    const scan = await invokeLong<{ archive_id: string; conversation_count: number; source?: string }>("import_conversations_scan", { path: file, mode: null, sourceHint: null }, 120_000);
    console.log(`e2e: import scan ${JSON.stringify(scan)}`);
    expect(scan.conversation_count).toBe(3);
    // Read, and in no AI yet: not on the Map, by design.
    expect(((await map()).groups ?? []).some((g) => g.id === GROUP)).toBe(false);

    const added = await invokeLong<number>("import_archive_adopt", { archiveId: scan.archive_id, aiId: ai.agent, aiName: ai.name }, 300_000);
    const t0 = Date.now();
    console.log(`e2e: added ${added} conversation(s) to ${ai.name}`);
    expect(added).toBe(3);

    // No memory_read_now here, on purpose: what a person waits for.
    let groups: Group[] = [];
    await browser.waitUntil(async () => {
      groups = (await map()).groups ?? [];
      return groups.some((g) => g.id === GROUP && g.conversations === 3);
    }, { timeout: 300_000, interval: 2_000, timeoutMsg: `the import is not in the Map's data after five minutes: ${JSON.stringify(groups.map((g) => [g.id, g.conversations]))}` });
    console.log(`e2e: the Map's data holds the import ${Math.round((Date.now() - t0) / 1000)} s after it was added`);

    // And on the page that was open all along, without leaving it.
    await browser.waitUntil(async () => (await circles()).some((c) => c.id === `group:${GROUP}`), { timeout: 60_000, interval: 1_000, timeoutMsg: `the open Map never drew the circle: ${JSON.stringify((await circles()).map((c) => c.id))}` });
    console.log(`e2e: the open Map drew From Perplexity ${Math.round((Date.now() - t0) / 1000)} s after the import was added`);
    await shot("import-on-map");
  });
});
