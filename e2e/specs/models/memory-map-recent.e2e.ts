// A conversation is on the Map by itself, with nothing pressed and nothing
// kept: the person talks, opens Memory, and what they just said is a small
// circle of its own beside "In Your Own AI", named by the conversation's
// title and dated. Pressing it shows the conversation, which opens in the
// record. The place's circle still counts and lists every conversation.
import { waitForChat, ask, waitForReplyDone, invoke, shot } from "./_helpers";

type Group = { id: string; kind: string; name: string; conversations: number; startedAt?: number; beside?: string };
type MapData = { subjects: { kind: string; items: number }[]; groups: Group[] };
type Placed = { id: string; name: string; x: number; y: number };

const map = () => invoke<MapData>("memory_map", { view: null });
const circles = async () => (((await browser.execute(() => (window as any).__yoaiMap?.placed?.() ?? [])) ?? []) as Placed[]);
const textOf = async (sel: string) => (await browser.execute((s) => (document.querySelector(s) as HTMLElement | null)?.innerText ?? "", sel)) as string;

describe("a conversation stands on the Map by itself", () => {
  it("what was just said has its own circle, beside the place it came from", async function () {
    this.timeout(600_000);
    await waitForChat();
    await ask("I'm planning a trip from Lisbon to Porto in May. Reply with one short sentence.");
    await waitForReplyDone();
    // Nothing is kept, and no Remember is pressed.
    expect(((await invoke<{ item: { state: string } }[]>("memory_items")) ?? []).filter((i) => i.item.state === "current").length).toBe(0);

    await browser.url("tauri://localhost/your-memory/");
    await (await $('[data-testid="memory-map-stage"] canvas')).waitForExist({ timeout: 60_000 });
    let one: Group | undefined;
    await browser.waitUntil(async () => !!(one = (await map()).groups.find((g) => g.kind === "conversation")), { timeout: 120_000, interval: 2_000, timeoutMsg: "the conversation has no circle of its own" });
    const data = await map();
    console.log(`e2e: map groups: ${JSON.stringify(data.groups.map((g) => [g.id, g.kind, g.name, g.conversations]))}`);
    const listed = await invoke<{ hash: string; startedAt: number; title: string | null }[]>("memory_map_conversations", { view: null, group: "conversations:app" });
    console.log(`e2e: the place's conversations: ${JSON.stringify(listed.map((c) => [c.hash.slice(0, 16), c.startedAt, (c.title ?? "").slice(0, 30)]))}`);
    expect(one!.name.toLowerCase()).toContain("planning a trip");
    expect(one!.beside).toBe("conversations:app");
    // It adds nothing to the count; the place's circle counts it.
    expect(one!.conversations).toBe(0);
    expect(data.groups.find((g) => g.id === "conversations:app")?.conversations).toBe(1);
    // Nothing was kept from it, so it is not a subject.
    expect(data.subjects.some((s) => s.kind === "conversation")).toBe(false);

    // Drawn, under its title.
    await browser.waitUntil(async () => (await circles()).some((p) => p.id === `group:${one!.id}`), { timeout: 60_000, timeoutMsg: "the conversation's circle was not drawn" });
    const drawn = (await circles()).find((p) => p.id === `group:${one!.id}`)!;
    console.log(`e2e: drawn as ${JSON.stringify(drawn.name)}`);
    expect(drawn.name.toLowerCase()).toContain("planning a trip");
    await browser.pause(4_000); // the circles settle
    await shot("memory-map-recent-conversation");
  });

  it("pressing it shows the conversation, which opens in the record", async function () {
    this.timeout(300_000);
    const one = (await map()).groups.find((g) => g.kind === "conversation")!;
    await browser.execute((id) => (window as any).__yoaiMap.select(id), `group:${one.id}`);
    await browser.waitUntil(async () => (await textOf('[data-testid="map-group-name"]')).toLowerCase().includes("planning a trip"), { timeout: 20_000, timeoutMsg: "the panel did not open on the conversation" });
    expect(await textOf('[data-testid="map-group-words"]')).toBe("A conversation. Your AIs can find what was said in it.");
    await browser.waitUntil(async () => (await $$('[data-testid="map-group-conversation"]').length) === 1, { timeout: 30_000, timeoutMsg: "the conversation is not listed under its circle" });
    await shot("memory-map-recent-panel");
    await browser.execute((e) => (e as HTMLElement).click(), await $('[data-testid="map-group-conversation"]'));
    await browser.waitUntil(async () => (await browser.getUrl()).includes("/memory"), { timeout: 30_000, timeoutMsg: "the conversation did not open in the record" });
  });
});
