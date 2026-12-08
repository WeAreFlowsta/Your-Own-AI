// The Map, on the built app: About you is there before anything is kept,
// with the line that says the map grows; what is kept from a conversation
// becomes a subject with its own circle; pressing a circle shows what the
// subject holds; a subject can be named; the List shows the same content.
// Conversations are on it too, as circles that open: one for where they
// came from, and one for a project that is known only by its conversations.
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { waitForChat, ask, waitForReplyDone, invoke, invokeLong, shot } from "./_helpers";

type Subject = { id: string; ids: string[]; name: string; nameAccepted: boolean; kind: string; items: number };
type Group = { id: string; kind: string; name: string; project: string | null; conversations: number; subjects: number; kept: number };
type MapData = { subjects: Subject[]; links: unknown[]; projects: unknown[]; unplaced: number; groups: Group[] };
type Placed = { id: string; name: string; x: number; y: number };
type Item = { id: string; text: string; item: { state: string; subject?: string | null } };

const map = () => invoke<MapData>("memory_map", { view: null });
/** Every circle, and the subjects' circles (a group's circle is named `group:`). */
// (A page that is changing answers nothing at all: that is no circles yet.)
const circles = async () => (((await browser.execute(() => (window as any).__yoaiMap?.placed?.() ?? [])) ?? []) as Placed[]);
const placed = async () => (await circles()).filter((p) => !p.id.startsWith("group:"));
/** The Map's sentence without the conversations it counts, which arrive as memory reads them. */
const sentence = async () => (await textOf('[data-testid="map-sentence"]')).replace(/, \d[\d,]* conversations?/, "");
const press = async (el: WebdriverIO.Element) => {
  await el.waitForExist({ timeout: 20_000 });
  await browser.execute((e) => (e as HTMLElement).click(), el);
};
const textOf = async (sel: string) => (await browser.execute((s) => (document.querySelector(s) as HTMLElement | null)?.innerText ?? "", sel)) as string;
const openMemory = async () => {
  await browser.url("tauri://localhost/your-memory/");
  await (await $('[data-testid="memory-map-stage"] canvas')).waitForExist({ timeout: 60_000 });
};

describe("the Map", () => {
  it("has About you from the first day, and says it will grow", async function () {
    this.timeout(300_000);
    await waitForChat();
    await openMemory();
    await browser.waitUntil(async () => (await placed()).length === 1, { timeout: 60_000, timeoutMsg: "the first circle was not drawn" });
    const only = (await placed())[0];
    expect(only.name).toBe("About you");
    expect((await map()).subjects.map((s) => [s.name, s.kind, s.items])).toEqual([["About you", "about_you", 0]]);
    expect(await textOf('[data-testid="map-grow-line"]')).toBe("Your map grows as memory learns more.");
    expect(await sentence()).toBe("What your AIs can use: 1 subject, 0 items.");
    // The canvas is drawn on: its middle is not the page's ground.
    const drawn = (await browser.execute(() => {
      const c = document.querySelector('[data-testid="memory-map-stage"] canvas') as HTMLCanvasElement | null;
      if (!c) return 0;
      const px = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data;
      const seen = new Set<string>();
      for (let i = 0; i < px.length; i += 4 * 97) seen.add(`${px[i]},${px[i + 1]},${px[i + 2]}`);
      return seen.size;
    })) as number;
    console.log(`e2e: the map's canvas holds ${drawn} different colors`);
    expect(drawn).toBeGreaterThan(8);
    await shot("memory-map-first-day");
  });

  it("what is kept from a conversation is a subject with its own circle, and pressing it shows what it holds", async function () {
    this.timeout(600_000);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await ask("Our flour supplier is Mill and Sons and they deliver on Tuesdays. Reply with one short sentence.");
    await waitForReplyDone();
    // Said in the chat: there is no Remember button under a reply.
    await ask("remember that");
    await waitForReplyDone();
    await browser.waitUntil(async () => (await invoke<Item[]>("memory_items")).some((i) => i.item.state === "current"), { timeout: 60_000, timeoutMsg: "nothing was kept" });
    const kept = (await invoke<Item[]>("memory_items")).find((i) => i.item.state === "current")!;
    console.log(`e2e: kept in subject ${kept.item.subject}`);
    expect(kept.item.subject ?? "").toMatch(/^sub-conv-[0-9a-f]{16}$/);

    await openMemory();
    await browser.waitUntil(async () => (await placed()).length === 2, { timeout: 60_000, timeoutMsg: "the new subject has no circle" });
    const data = await map();
    const subject = data.subjects.find((s) => s.kind === "conversation")!;
    console.log(`e2e: the map: ${JSON.stringify(data.subjects.map((s) => [s.name, s.items]))}`);
    expect(subject.items).toBe(1);
    // Not named by the person yet: shown by the conversation's title and the day, on this computer's clock.
    const shown = (await placed()).find((p) => p.id === subject.id)!.name;
    console.log(`e2e: shown as ${JSON.stringify(shown)}`);
    const today = new Date().toLocaleDateString("en-US", { month: "long", day: "numeric" });
    expect(shown.endsWith(`, ${today}`)).toBe(true);
    expect(await sentence()).toBe("What your AIs can use: 2 subjects, 1 item.");

    // A real press on the circle, where it is drawn.
    await browser.pause(4_000); // the circles settle
    const at = (await placed()).find((p) => p.id === subject.id)!;
    const opened = () =>
      browser
        .waitUntil(async () => (await (await $('[data-testid="map-panel"]')).getAttribute("data-subject")) === subject.id, { timeout: 8_000 })
        .then(() => true)
        .catch(() => false);
    await browser.action("pointer").move({ x: Math.round(at.x), y: Math.round(at.y) }).down().up().perform().catch(() => undefined);
    let pressed = await opened();
    console.log(`e2e: the driver's pointer press on the circle opened it: ${pressed}`);
    if (!pressed) {
      // The same press as the page's own pointer events, through the drawing's own hit test.
      await browser.execute((x: number, y: number) => {
        const c = document.querySelector('[data-testid="memory-map-stage"] canvas') as HTMLCanvasElement;
        const ev = (type: string) => c.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, pointerId: 1, pointerType: "mouse", isPrimary: true, button: 0, buttons: type === "pointerdown" ? 1 : 0, view: window }));
        ev("pointermove");
        return new Promise<void>((done) =>
          setTimeout(() => {
            ev("pointerdown");
            ev("pointerup");
            c.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, clientX: x, clientY: y, view: window }));
            done();
          }, 400),
        );
      }, at.x, at.y);
      pressed = await opened();
      console.log(`e2e: pointer events at the circle's place opened it: ${pressed}`);
    }
    if (!pressed) await browser.execute((id) => (window as any).__yoaiMap.select(id), subject.id);
    await browser.waitUntil(async () => (await textOf('[data-testid="map-panel-name"]')) === shown, { timeout: 20_000, timeoutMsg: "the panel did not open on the subject" });
    await (await $('[data-testid="map-panel-item"]')).waitForExist({ timeout: 20_000 });
    // The panel shows the item as it was kept (the reply's own words, whatever the model said).
    expect(await textOf('[data-testid="map-panel-item"]')).toContain((kept as Item & { text: string }).text.slice(0, 40));
    expect(await textOf('[data-testid="map-panel-count"]')).toBe("1 item");
    await shot("memory-map-subject");
    expect(pressed).toBe(true);
  });

  it("a subject can be named, and the name is the person's from then on", async function () {
    this.timeout(300_000);
    await press(await $('[data-testid="map-rename"]'));
    const input = await $('[data-testid="map-name-input"]');
    await input.waitForExist({ timeout: 20_000 });
    await browser.execute((e) => {
      const el = e as HTMLInputElement;
      el.focus();
      el.value = "Flour supplier";
      el.dispatchEvent(new Event("input", { bubbles: true }));
    }, input);
    await press(await $('[data-testid="map-name-save"]'));
    await browser.waitUntil(async () => (await textOf('[data-testid="map-panel-name"]')) === "Flour supplier", { timeout: 30_000, timeoutMsg: "the new name did not show" });
    const named = (await map()).subjects.find((s) => s.kind === "conversation")!;
    expect([named.name, named.nameAccepted]).toEqual(["Flour supplier", true]);
    expect((await placed()).some((p) => p.name === "Flour supplier")).toBe(true);
  });

  it("See where this came from opens the conversation's record at that message", async function () {
    this.timeout(300_000);
    const subject = (await map()).subjects.find((s) => s.kind === "conversation")!;
    await browser.execute((id) => (window as any).__yoaiMap.select(id), subject.id);
    await press(await $('[data-testid="item-source"]'));
    await browser.waitUntil(async () => (await browser.execute(() => location.pathname)) === "/memory/", { timeout: 30_000, timeoutMsg: "the record did not open" });
    const at = await $('[data-testid="record-entry"][data-asked-for="1"]');
    await at.waitForExist({ timeout: 120_000 });
    const words = (await browser.execute((e) => (e as HTMLElement).innerText, at)) as string;
    console.log(`e2e: the record opened at: ${JSON.stringify(words.replace(/\s+/g, " ").slice(0, 160))}`);
    // It is the reply the item was kept from.
    const kept = (await invoke<Item[]>("memory_items")).find((i) => i.item.state === "current" && (i.item.subject ?? "") === subject.id) as (Item & { text: string }) | undefined;
    expect(words.replace(/\s+/g, " ")).toContain((kept?.text ?? "").replace(/\s+/g, " ").slice(0, 30));
    await shot("memory-map-record-at-message");
    await openMemory();
  });

  it("the List holds the same subjects, and what the person writes about themselves lands in About you", async function () {
    this.timeout(300_000);
    await invoke("memory_keep_words", { text: "I bake on Saturdays." });
    await browser.execute(() => window.dispatchEvent(new CustomEvent("yoai-memory-changed")));
    await browser.waitUntil(async () => (await sentence()) === "What your AIs can use: 2 subjects, 2 items.", { timeout: 30_000, timeoutMsg: "the map did not follow what was kept" });
    await press(await $('[data-testid="map-mode-list"]'));
    await (await $('[data-testid="map-list"]')).waitForExist({ timeout: 20_000 });
    const rows = (await browser.execute(() => Array.from(document.querySelectorAll('[data-testid="map-subject-row"]')).map((r) => (r as HTMLElement).innerText.replace(/\s+/g, " ")))) as string[];
    console.log(`e2e: the list: ${JSON.stringify(rows)}`);
    expect(rows.length).toBe(2);
    expect(rows[0]).toContain("About you");
    expect(rows[0]).toContain("1 item");
    expect(rows[1]).toContain("Flour supplier");
    await press(await $('[data-testid="map-subject-row"]'));
    await browser.waitUntil(async () => (await textOf('[data-testid="map-panel-name"]')) === "About you", { timeout: 20_000 });
    expect(await textOf('[data-testid="map-panel-item"]')).toContain("I bake on Saturdays.");
    await shot("memory-map-list");
    await press(await $('[data-testid="map-mode-map"]'));
    await browser.pause(1_500);
    await shot("memory-map-two-subjects");
  });

  it("an item can be corrected, moved to another subject and forgotten, from the subject's panel", async function () {
    this.timeout(300_000);
    const all = () => invoke<Item[]>("memory_items");
    const panelItems = async () => ((await browser.execute(() => document.querySelectorAll('[data-testid="map-panel-item"]').length)) as number);
    const you = (await map()).subjects.find((s) => s.kind === "about_you")!;
    const other = (await map()).subjects.find((s) => s.kind === "conversation")!;
    await browser.execute((id) => (window as any).__yoaiMap.select(id), you.id);
    await (await $('[data-testid="map-panel-item"]')).waitForExist({ timeout: 20_000 });

    // Correct: the words change, and the item is still the person's.
    await press(await $('[data-testid="item-correct"]'));
    const box = await $('[data-testid="item-correct-text"]');
    await box.waitForExist({ timeout: 20_000 });
    await browser.execute((e) => {
      const el = e as HTMLTextAreaElement;
      el.focus();
      el.value = "I bake on Saturdays and Sundays.";
      el.dispatchEvent(new Event("input", { bubbles: true }));
    }, box);
    await press(await $('[data-testid="item-correct-save"]'));
    await browser.waitUntil(async () => (await all()).some((i) => i.text === "I bake on Saturdays and Sundays." && i.item.state === "current"), { timeout: 60_000, timeoutMsg: "the correction was not saved" });
    await browser.waitUntil(async () => (await textOf('[data-testid="map-panel-item"]')).includes("Saturdays and Sundays"), { timeout: 30_000, timeoutMsg: "the panel did not show the corrected words" });

    // Move: it leaves About you for the other subject.
    await press(await $('[data-testid="item-move"]'));
    await press(await $(`[data-testid="item-move-to"][data-subject="${other.id}"]`));
    await browser.waitUntil(async () => other.ids.includes((await all()).find((i) => i.text === "I bake on Saturdays and Sundays.")?.item.subject ?? ""), { timeout: 60_000, timeoutMsg: "the item did not move" });
    await (await $('[data-testid="map-panel-empty"]')).waitForExist({ timeout: 30_000 });
    const after = await map();
    console.log(`e2e: after the move: ${JSON.stringify(after.subjects.map((s) => [s.name, s.items]))}`);
    expect(after.subjects.find((s) => s.id === you.id)!.items).toBe(0);
    expect(after.subjects.find((s) => s.id === other.id)!.items).toBe(2);

    // Forget: one fewer in the subject, and the list of changes has all three.
    await browser.execute((id) => (window as any).__yoaiMap.select(id), other.id);
    await browser.waitUntil(async () => (await panelItems()) === 2, { timeout: 30_000, timeoutMsg: "the subject's two items were not listed" });
    await press(await $('[data-testid="item-forget"]'));
    // Forget says once more what it does, and that it can be undone.
    const ask = await $('[data-testid="item-forget-ask"]');
    await ask.waitForExist({ timeout: 20_000 });
    expect((await browser.execute((e) => (e as HTMLElement).innerText, ask)) as string).toContain("You can undo this from Recent.");
    await press(await $('[data-testid="item-forget-yes"]'));
    await browser.waitUntil(async () => (await map()).subjects.find((s) => s.id === other.id)?.items === 1, { timeout: 60_000, timeoutMsg: "the item was not forgotten" });
    const whats = (await invoke<{ what: string }[]>("memory_changes")).map((c) => c.what);
    console.log(`e2e: changes: ${JSON.stringify(whats)}`);
    for (const what of ["corrected", "moved", "forgotten"]) expect(whats).toContain(what);
    await shot("memory-map-item-actions");
  });

  it("on opening, the view moves into place once and then stays: no zooming in and out", async function () {
    this.timeout(300_000);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    await browser.url("tauri://localhost/your-memory/");
    // The reading starts in the Memory page itself: started while the page
    // before it was still leaving, it was lost with that page.
    await browser.waitUntil(async () => browser.execute(() => location.pathname.includes("your-memory") && document.readyState !== "loading"), { timeout: 30_000, timeoutMsg: "the Memory page did not start" });
    // How close the view is, read every 50 ms from the moment the drawing exists, for 5 s.
    await browser.execute(() => {
      const w = window as any;
      w.__zoomLog = [];
      const t0 = performance.now();
      const id = setInterval(() => {
        const z = w.__yoaiMap?.zoom?.();
        if (typeof z === "number") w.__zoomLog.push([Math.round(performance.now() - t0), Math.round(z * 100) / 100]);
        if (performance.now() - t0 > 5000) clearInterval(id);
      }, 50);
    });
    await browser.pause(5600);
    const log = ((await browser.execute(() => (window as any).__zoomLog)) ?? []) as [number, number][];
    const steps = log.filter((p, i) => i === 0 || p[1] !== log[i - 1][1]);
    console.log(`e2e: the view over 5 s (ms, zoom) where it changed: ${JSON.stringify(steps)}; ${(await placed()).length} circles`);
    expect(log.length).toBeGreaterThan(40);
    expect((await placed()).length).toBeGreaterThan(1);
    // At most one change of view: from About you alone to the whole map.
    // The move is drawn over a few frames, so a reading can land inside
    // it: one move is every change going the same way, never back.
    const turns = steps.slice(1).map((p, i) => Math.sign(p[1] - steps[i][1]));
    expect(new Set(turns).size).toBeLessThanOrEqual(1);
    expect(steps.length).toBeLessThanOrEqual(6);
    // And it is still in the last second.
    const late = log.filter((p) => p[0] > 4000).map((p) => p[1]);
    expect(new Set(late).size).toBe(1);
    await shot("memory-map-settled");
  });

  it("holds conversations as circles that open: where they came from, and a project known by its conversations", async function () {
    this.timeout(900_000);
    // A made-up session of another program, started in a project folder.
    const dir = mkdtempSync(join(tmpdir(), "yoai-map-session-"));
    const file = join(dir, "dddddddd-4444-4555-8666-00000000000d.jsonl");
    const said = ["Which oven did we choose for the bakery?", "The deck oven, for its even heat.", "And the mixer?", "The twenty quart one."];
    writeFileSync(file, said.map((text, i) => JSON.stringify({ type: i % 2 === 0 ? "user" : "assistant", cwd: "/scratch/corner-bakery", timestamp: new Date(Date.UTC(2026, 1, 2, 9, i)).toISOString(), message: { content: [{ type: "text", text }] } })).join("\n") + "\n");
    const ai = await browser.execute(async () => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const ais = ((await store.get("custom-ais")) || []) as { name?: string; agentPubKey?: string }[];
      return { name: ais[0]?.name ?? "", agent: ais[0]?.agentPubKey ?? "" };
    });
    await invokeLong("tool_session_take_dev", { path: file, aiId: ai.agent, aiName: ai.name, onlyPerson: false }, 300_000);
    await invoke("memory_read_now", { on: true });

    await openMemory();
    let groups: Group[] = [];
    await browser.waitUntil(async () => {
      groups = (await map()).groups ?? [];
      return groups.some((g) => g.id === "conversations:app" && g.conversations >= 1) && groups.some((g) => g.kind === "project" && g.name === "corner-bakery");
    }, { timeout: 300_000, interval: 3_000, timeoutMsg: `the conversations are not on the map: ${JSON.stringify(groups)}` });
    console.log(`e2e: the map's groups: ${JSON.stringify(groups.map((g) => [g.id.slice(0, 40), g.kind, g.name, g.conversations]))}`);
    const project = groups.find((g) => g.kind === "project" && g.name === "corner-bakery")!;
    expect(project.conversations).toBe(1);

    // Their circles are drawn, and the sentence counts the conversations.
    await openMemory();
    await browser.waitUntil(async () => (await circles()).some((c) => c.id === "group:conversations:app") && (await circles()).some((c) => c.id === `group:${project.id}`), { timeout: 60_000, timeoutMsg: "the groups have no circles" });
    expect(await textOf('[data-testid="map-sentence"]')).toMatch(/, \d+ conversations\.$/);
    await shot("memory-map-groups");

    // Pressing where they came from lists them; one opens in the record.
    await browser.execute(() => (window as any).__yoaiMap.select("group:conversations:app"));
    await (await $('[data-testid="map-group-conversation"]')).waitForExist({ timeout: 30_000 });
    expect(await textOf('[data-testid="map-group-name"]')).toBe("In Your Own AI");
    expect(await textOf('[data-testid="map-group-words"]')).toMatch(/^\d+ conversations?\. Your AIs can find what was said in them\.$/);
    await shot("memory-map-group-panel");

    // The List holds the same groups.
    await press(await $('[data-testid="map-mode-list"]'));
    const rows = (await browser.execute(() => Array.from(document.querySelectorAll('[data-testid="map-group-row"]')).map((r) => (r as HTMLElement).innerText.replace(/\s+/g, " ")))) as string[];
    console.log(`e2e: the list's groups: ${JSON.stringify(rows)}`);
    expect(rows.some((r) => r.startsWith("In Your Own AI"))).toBe(true);
    expect(rows.some((r) => r.startsWith("corner-bakery") && r.includes("1 conversation"))).toBe(true);
    await press(await $('[data-testid="map-mode-map"]'));

    // Pressing the project opens into it: its conversations are one circle there.
    await browser.execute((id: string) => (window as any).__yoaiMap.select(id), `group:${project.id}`);
    await browser.waitUntil(async () => (await textOf('[data-testid="map-sentence"]')).includes(" in corner-bakery:"), { timeout: 30_000, timeoutMsg: "the project did not open" });
    await browser.waitUntil(async () => (await circles()).some((c) => c.id === `group:conversations:${project.id}`), { timeout: 30_000, timeoutMsg: "the project's conversations have no circle" });
    await browser.execute((id: string) => (window as any).__yoaiMap.select(id), `group:conversations:${project.id}`);
    await (await $('[data-testid="map-group-conversation"]')).waitForExist({ timeout: 30_000 });
    expect(await textOf('[data-testid="map-group-conversation"]')).toContain("Which oven did we choose for the bakery?");
    await shot("memory-map-project-opened");

    // The conversation opens in the record.
    await press(await $('[data-testid="map-group-conversation"]'));
    await browser.waitUntil(async () => (await browser.getUrl()).includes("/memory"), { timeout: 30_000, timeoutMsg: "the record did not open" });
  });
  it("holds what an AI was given: a folder of documents and a skill, on that AI's map and marked on everyone's", async function () {
    this.timeout(600_000);
    // A folder with two notes, given to the first AI only; a skill, chosen for the same AI only.
    const folder = mkdtempSync(join(tmpdir(), "yoai-map-folder-"));
    writeFileSync(join(folder, "ovens.md"), "# Ovens\n\nThe deck oven bakes evenly.\n");
    writeFileSync(join(folder, "mixers.md"), "# Mixers\n\nThe twenty quart mixer is enough.\n");
    const home = process.env.YOAI_E2E_HOME ?? resolve(process.cwd(), "e2e/profile");
    const skill = join(home, ".your-own-ai-build", "skills", "bread-schedule");
    mkdirSync(skill, { recursive: true });
    writeFileSync(join(skill, "SKILL.md"), "---\nname: bread-schedule\ndescription: Plans a day of baking from the orders.\n---\n\nList the orders, then the bakes in order.\n");
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    const ais = await browser.execute(async (name: string) => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      const list = ((await store.get("custom-ais")) || []) as { id: string; name: string; skills?: string[] }[];
      list[0].skills = [name];
      await store.set("custom-ais", list);
      await store.save();
      return list.map((a) => ({ id: a.id, name: a.name }));
    }, "bread-schedule");
    expect(ais.length).toBeGreaterThan(1);
    await invoke("corpus_folder_add", { path: folder, aiId: ais[0].id, kind: null });
    await invokeLong("corpus_folder_sync", { folderId: null }, 300_000).catch(() => null);
    const name = folder.split("/").pop()!;

    // On everyone's map: both are there, marked as not for every AI.
    await openMemory();
    await browser.waitUntil(async () => (await circles()).some((c) => c.id.startsWith("group:folder:")) && (await circles()).some((c) => c.id === "group:skill:bread-schedule"), { timeout: 60_000, timeoutMsg: `the folder and the skill have no circles: ${JSON.stringify((await circles()).map((c) => c.id))}` });
    await shot("memory-map-given");
    const folderCircle = (await circles()).find((c) => c.id.startsWith("group:folder:"))!;
    expect(folderCircle.name).toBe(name);
    await browser.execute((id: string) => (window as any).__yoaiMap.select(id), folderCircle.id);
    await (await $('[data-testid="map-given-name"]')).waitForExist({ timeout: 20_000 });
    expect(await textOf('[data-testid="map-given-name"]')).toBe(name);
    expect(await textOf('[data-testid="map-given-who"]')).toBe(`Only ${ais[0].name} has it.`);
    console.log(`e2e: the folder's panel: ${await textOf('[data-testid="map-given-words"]')} | ${await textOf('[data-testid="map-given-who"]')}`);
    // Pressing the folder opened into it: back to the whole map for the skill.
    await press(await $('[data-testid="map-view-project"][data-project=""]'));
    await browser.waitUntil(async () => (await circles()).some((c) => c.id === "group:skill:bread-schedule"), { timeout: 30_000, timeoutMsg: "the whole map did not come back" });
    await browser.execute(() => (window as any).__yoaiMap.select("group:skill:bread-schedule"));
    await browser.waitUntil(async () => (await textOf('[data-testid="map-given-name"]')) === "bread-schedule", { timeout: 20_000, timeoutMsg: "the skill's panel did not show" });
    expect(await textOf('[data-testid="map-given-detail"]')).toBe("Plans a day of baking from the orders.");
    expect(await textOf('[data-testid="map-given-who"]')).toBe(`Only ${ais[0].name} has it.`);
    await shot("memory-map-skill-panel");

    // The List holds them too.
    await press(await $('[data-testid="map-mode-list"]'));
    const rows = (await browser.execute(() => Array.from(document.querySelectorAll('[data-testid="map-group-row"]')).map((r) => `${(r as HTMLElement).dataset.kind}: ${(r as HTMLElement).innerText.replace(/\s+/g, " ")}`))) as string[];
    console.log(`e2e: the list's rows for what was given: ${JSON.stringify(rows.filter((r) => /^(folder|skill)/.test(r)))}`);
    expect(rows.some((r) => r.startsWith(`folder: ${name}`))).toBe(true);
    expect(rows.some((r) => r.startsWith("skill: bread-schedule"))).toBe(true);
    await press(await $('[data-testid="map-mode-map"]'));

    // On the map of an AI that was not given them, neither is there.
    await press(await $(`[data-testid="memory-owner-ai"][data-ai-id="${ais[1].id}"]`));
    await browser.waitUntil(async () => (await textOf('[data-testid="map-sentence"]')).startsWith(`What ${ais[1].name} can use`), { timeout: 30_000, timeoutMsg: "the other AI's map did not show" });
    await browser.pause(3_000);
    expect((await circles()).some((c) => c.id.startsWith("group:folder:") || c.id.startsWith("group:skill:"))).toBe(false);
    // And on the map of the AI that has them, both are.
    await press(await $(`[data-testid="memory-owner-ai"][data-ai-id="${ais[0].id}"]`));
    await browser.waitUntil(async () => (await circles()).some((c) => c.id.startsWith("group:folder:")) && (await circles()).some((c) => c.id === "group:skill:bread-schedule"), { timeout: 30_000, timeoutMsg: "the AI that has them does not show them" });
  });
  it("opens a folder of notes into its own map: the most linked notes, a pressed note with what it links to, and any note found by name", async function () {
    this.timeout(600_000);
    const folder = mkdtempSync(join(tmpdir(), "yoai-map-notes-"));
    const notes: Record<string, string> = {
      Ovens: "The deck oven. See [[Bread]] and [[Suppliers]].",
      Bread: "Baked in [[Ovens]] from [[Flour]].",
      Flour: "Bought from [[Suppliers]].",
      Suppliers: "Mill and Sons deliver on Tuesdays.",
      "Holiday hours": "Closed on the first of January.",
    };
    for (const [name, text] of Object.entries(notes)) writeFileSync(join(folder, `${name}.md`), `# ${name}\n\n${text}\n`);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
    const ai = await browser.execute(async () => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(await t.core.invoke("profile_store_path", { name: "ai-data.json" }));
      return (((await store.get("custom-ais")) || []) as { id: string }[])[0].id;
    });
    const folderId = await invoke<string>("corpus_folder_add", { path: folder, aiId: ai, kind: null });
    await invokeLong("corpus_folder_sync", { folderId: null }, 300_000).catch(() => null);
    const name = folder.split("/").pop()!;

    await openMemory();
    const circle = `group:folder:${folderId}`;
    await browser.waitUntil(async () => (await circles()).some((c) => c.id === circle), { timeout: 60_000, timeoutMsg: "the folder has no circle" });
    await browser.execute((id: string) => (window as any).__yoaiMap.select(id), circle);
    await (await $('[data-testid="map-view-folder"]')).waitForExist({ timeout: 30_000 });
    await browser.waitUntil(async () => (await textOf('[data-testid="map-sentence"]')) === `In ${name}: 5 notes, 4 linked with another.`, { timeout: 30_000, timeoutMsg: `the folder's sentence: ${await textOf('[data-testid="map-sentence"]')}` });
    await browser.waitUntil(async () => (await circles()).filter((c) => c.id.startsWith("note:")).length === 5, { timeout: 30_000, timeoutMsg: "the notes have no circles" });
    expect(await textOf('[data-testid="map-folder-how"]')).toBe("Press a note to see what it links to.");
    await shot("memory-map-folder");

    // A pressed note is shown with the notes it is linked with: Suppliers wrote no link, two notes link to it.
    const suppliers = (await circles()).find((c) => c.name === "Suppliers")!;
    await browser.execute((id: string) => (window as any).__yoaiMap.select(id), suppliers.id);
    await browser.waitUntil(async () => (await textOf('[data-testid="map-note-name"]')) === "Suppliers", { timeout: 30_000, timeoutMsg: "the pressed note is not at the center" });
    expect(await textOf('[data-testid="map-note-links"]')).toBe("Linked with 2 notes");
    await browser.waitUntil(async () => (await circles()).filter((c) => c.id.startsWith("note:")).map((c) => c.name).sort().join() === "Flour,Ovens,Suppliers", { timeout: 30_000, timeoutMsg: `not the pressed note's neighbors: ${JSON.stringify((await circles()).map((c) => c.name))}` });
    await shot("memory-map-folder-note");

    // Any note is reached by its name, also one that is not shown now.
    await browser.execute(() => {
      const box = document.querySelector('[data-testid="map-note-search"]') as HTMLInputElement;
      box.value = "holiday";
      box.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await press(await $('[data-testid="map-note-result"]'));
    await browser.waitUntil(async () => (await textOf('[data-testid="map-note-name"]')) === "Holiday hours", { timeout: 30_000, timeoutMsg: "the found note is not at the center" });
    expect(await textOf('[data-testid="map-note-links"]')).toBe("No links");

    // The folder's name goes back to its most linked notes; Everywhere goes back to the Map.
    await press(await $('[data-testid="map-view-folder"]'));
    await browser.waitUntil(async () => (await circles()).filter((c) => c.id.startsWith("note:")).length === 5, { timeout: 30_000, timeoutMsg: "the folder's map did not come back" });
    await press(await $('[data-testid="map-view-project"][data-project=""]'));
    await browser.waitUntil(async () => (await circles()).some((c) => c.id === circle), { timeout: 30_000, timeoutMsg: "the Map did not come back" });
  });
});
