// A place with more conversations than stand beside it on the Map opens
// into its own map: pressing "In Your Own AI" shows that place's
// conversations as circles, with the place's name in the row of views, and
// "Everywhere" goes back. (The older ones by month are covered by the unit
// tests: a fresh profile cannot hold conversations from months ago.)
import { waitForChat, ask, waitForReplyDone, invoke, shot } from "./_helpers";

type Group = { id: string; kind: string; name: string; conversations: number };
type MapData = { subjects: { kind: string }[]; groups: Group[] };
type Placed = { id: string; name: string };

const map = (place: string | null = null) => invoke<MapData>("memory_map", { view: { ai: null, project: null, earlier: false, place } });
const circles = async () => (((await browser.execute(() => (window as any).__yoaiMap?.placed?.() ?? [])) ?? []) as Placed[]);
const SAID = ["The flour order is forty bags.", "The oven is serviced each March.", "The shop closes at three on Sundays.", "The rota changes on the first Monday.", "The yeast comes from Lesaffre."];

async function newChat() {
  await (await $('[data-testid="new-chat"]')).click();
  await browser.waitUntil(async () => browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length === 0), { timeout: 15_000, timeoutMsg: "the new chat did not clear the page" });
  await (await $('[data-testid="chat-input"]')).waitForDisplayed({ timeout: 30_000 });
}

describe("a place with many conversations opens into its own map", () => {
  it("five conversations: four stand beside the place, which counts all five", async function () {
    this.timeout(1_800_000);
    await waitForChat();
    for (const [i, said] of SAID.entries()) {
      if (i > 0) await newChat();
      await ask(`${said} Reply with one short sentence.`);
      await waitForReplyDone();
    }
    await browser.url("tauri://localhost/your-memory/");
    await (await $('[data-testid="memory-map-stage"] canvas')).waitForExist({ timeout: 60_000 });
    await browser.waitUntil(async () => (await map()).groups.find((g) => g.id === "conversations:app")?.conversations === 5, { timeout: 180_000, interval: 3_000, timeoutMsg: "the place does not count five conversations" });
    const top = await map();
    console.log(`e2e: top groups: ${JSON.stringify(top.groups.map((g) => [g.id, g.kind, g.name, g.conversations]))}`);
    expect(top.groups.filter((g) => g.kind === "conversation").length).toBe(4);
    await shot("memory-map-place-top");
  });

  it("pressing the place opens its map, and Everywhere goes back", async function () {
    this.timeout(300_000);
    await browser.execute(() => (window as any).__yoaiMap.select("group:conversations:app"));
    const pill = await $('[data-testid="map-view-place"]');
    await pill.waitForExist({ timeout: 30_000 });
    expect(await pill.getAttribute("data-place")).toBe("app");
    const inside = await map("app");
    console.log(`e2e: place groups: ${JSON.stringify(inside.groups.map((g) => [g.id, g.kind, g.name, g.conversations]))}`);
    expect(inside.groups.length).toBe(5);
    expect(inside.groups.every((g) => g.kind === "conversation" && g.conversations === 1)).toBe(true);
    expect(inside.subjects.length).toBe(0);
    await browser.waitUntil(async () => (await circles()).filter((p) => p.id.startsWith("group:conversation:")).length === 5, { timeout: 60_000, timeoutMsg: "the place's five conversations were not drawn" });
    await browser.pause(4_000); // the circles settle
    await shot("memory-map-place-open");
    // One of them, pressed, shows the conversation.
    await browser.execute((id) => (window as any).__yoaiMap.select(id), `group:${inside.groups[0].id}`);
    await browser.waitUntil(async () => (await $$('[data-testid="map-group-conversation"]').length) === 1, { timeout: 30_000, timeoutMsg: "the pressed conversation is not shown" });
    // Back to the whole map.
    await browser.execute((e) => (e as HTMLElement).click(), await $('[data-testid="map-view-project"][data-project=""]'));
    await browser.waitUntil(async () => !(await $('[data-testid="map-view-place"]').isExisting()), { timeout: 30_000, timeoutMsg: "Everywhere did not leave the place's map" });
    await browser.waitUntil(async () => (await circles()).some((p) => p.id === "group:conversations:app"), { timeout: 60_000, timeoutMsg: "the whole map did not come back" });
  });
});
