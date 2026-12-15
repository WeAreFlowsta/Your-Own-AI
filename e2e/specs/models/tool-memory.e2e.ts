// Another program's notes about a project, brought into that project's
// memory: nothing is read until the person switches "Project memory too"
// on; then each note becomes one item for the project (the whole note
// when it is short, its own one-line description when it is long), under
// one entry in Recent; a note edited there changes its item, a note
// deleted there closes it, and an item the person corrected stays as they
// left it. The notes folder is kept as documents of the AI the sessions
// go to, under the project's name, and the project is in the project
// list. The program's store is written into the test app's own home
// folder (e2e/profile), never the real one.
import { mkdirSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { waitForChat, invoke, shot } from "./_helpers";

const RUN = Date.now().toString(36);
const TOOL = "claude-code";
const BY = `import:${TOOL}`;

type Choice = { tool: string; mode: string; aiId: string; aiName: string; onlyPerson: boolean; foldersOff: string[]; memory: boolean };
type Status = { tool: string; found: boolean; folders: { key: string; folder: string | null; name: string }[]; choice: Choice; taken: number; running: boolean; notes: number };
type Kept = { id: string; text: string; item: { state: string; confirmed?: unknown; audience?: { kind: string; project?: string }; source?: { kind?: string; why?: string; doc?: { file?: string; project?: string } | null } } };
type Change = { id: string; what: string; items: string[]; by: string };

const note = (name: string, description: string, body: string) => `---\nname: ${name}\ndescription: ${description}\nmetadata:\n  type: project\n---\n\n${body}\n`;
const text = (testId: string) => browser.execute((id: string) => document.querySelector(`[data-testid="${id}"]`)?.textContent?.replace(/\s+/g, " ").trim() ?? null, testId);
const press = async (testId: string) => {
  const el = await $(`[data-testid="${testId}"]`);
  await el.waitForExist({ timeout: 20_000 });
  await browser.execute((id: string) => (document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null)?.click(), testId);
};

describe("another program's notes about a project", () => {
  const home = process.env.YOAI_E2E_HOME ?? resolve(process.cwd(), "e2e/profile");
  const key = `-scratch-orchard-${RUN}`;
  const store = join(home, ".claude", "projects", key);
  const notes = join(store, "memory");
  const work = join(home, "work", `orchard-${RUN}`);
  const SHORT = `Pears are picked in ${RUN} week nine. See [[press-day]].`;
  const SHORT_NEXT = `Pears are picked in ${RUN} week ten, after the first frost.`;
  const LONG_LINE = `The cider press runs on ${RUN} Thursdays.`;
  const GONE = `The old barn ${RUN} is used for crates.`;
  let ai: { id: string; name: string; agent: string };

  const status = async () => (await invoke<Status[]>("tool_import_status")).find((s) => s.tool === TOOL)!;
  const choose = async (mode: string, memory: boolean) => {
    // The choice as the page would send it: what is set already, with the mode and the switch.
    const now = (await status()).choice;
    return invoke<Status[]>("tool_import_set", { choice: { ...now, tool: TOOL, mode, aiId: ai.agent, aiName: ai.name, memory } });
  };
  /** The items this run's notes became, by the note's file. */
  const mine = async () => {
    const all = await invoke<Kept[]>("memory_items");
    const out: Record<string, Kept> = {};
    for (const i of all) {
      const doc = i.item.source?.doc;
      if (i.item.source?.why === BY && doc?.project === key && doc.file) out[doc.file] = i;
    }
    return out;
  };
  const until = async (what: string, ok: (m: Record<string, Kept>) => boolean, timeout = 180_000) => {
    let m: Record<string, Kept> = {};
    await browser.waitUntil(async () => {
      m = await mine();
      return ok(m);
    }, { timeout, interval: 2_000, timeoutMsg: `${what}: ${JSON.stringify(Object.entries(m).map(([f, i]) => [f, i.item.state, i.text.slice(0, 60)]))}` });
    console.log(`e2e: tool memory | ${what} | ${JSON.stringify(Object.entries(m).map(([f, i]) => [f, i.item.state, i.text.slice(0, 70)]))}`);
    return m;
  };

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });
    const found = await browser.execute(async () => {
      const t = (window as any).__TAURI__;
      const path = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
      const st = await t.store.load(path);
      const ais = ((await st.get("custom-ais")) || []) as { id?: string; name?: string; agentPubKey?: string }[];
      return ais[0] ? { id: ais[0].id ?? "", name: ais[0].name ?? "", agent: ais[0].agentPubKey ?? "" } : null;
    });
    expect(found?.agent).toBeTruthy();
    ai = found!;
    mkdirSync(notes, { recursive: true });
    mkdirSync(work, { recursive: true });
    // One session, so the program's store names the folder the project is in.
    const session = join(store, "dddddddd-2222-4333-8444-00000000000d.jsonl");
    writeFileSync(
      session,
      [0, 1].map((i) => JSON.stringify({ type: i ? "assistant" : "user", cwd: work, timestamp: new Date(Date.UTC(2026, 4, 11, 9, i, 0)).toISOString(), message: { role: i ? "assistant" : "user", content: [{ type: "text", text: `orchard ${RUN} line ${i}.` }] } })).join("\n") + "\n",
    );
    const then = new Date(Date.now() - 10 * 60_000);
    utimesSync(session, then, then);
    writeFileSync(join(notes, "MEMORY.md"), "- [picking](picking.md)\n- [press-day](press-day.md)\n- [barn](barn.md)\n");
    writeFileSync(join(notes, "picking.md"), note("picking", "When pears are picked.", SHORT));
    writeFileSync(join(notes, "press-day.md"), note("press-day", LONG_LINE, `${"The press is cleaned, then run, then cleaned again. ".repeat(40)}`));
    writeFileSync(join(notes, "barn.md"), note("barn", "What the old barn is for.", GONE));
  });

  it("says how many notes there are and reads none until the switch is on", async function () {
    const s = await status();
    console.log(`e2e: tool memory | found | notes ${s.notes}, memory ${s.choice.memory}, mode ${s.choice.mode}`);
    expect(s.notes).toBeGreaterThanOrEqual(3);
    expect(s.choice.memory ?? false).toBe(false);
    expect(Object.keys(await mine()).length).toBe(0);

    await browser.url("tauri://localhost/add-ons/imports/");
    await press(`tool-import-options-${TOOL}`);
    await (await $(`[data-testid="tool-import-panel-${TOOL}"]`)).waitForExist({ timeout: 10_000 });
    const panel = (await text(`tool-import-panel-${TOOL}`)) ?? "";
    console.log(`e2e: tool memory | the options | ${panel.slice(0, 400)}`);
    expect(panel).toContain("Project memory too");
    expect(panel).toMatch(/Claude Code keeps \d+ notes about your projects\./);
    await shot("tool-memory-options");
  });

  it("brings each note in as one item of its project, under one entry in Recent", async function () {
    this.timeout(600_000);
    await choose("realtime", true);
    const m = await until("the notes are in", (x) => Object.keys(x).length === 3);
    // The index is not a note.
    expect(Object.keys(m).sort()).toEqual(["barn.md", "picking.md", "press-day.md"]);
    // A short note whole (a link to another note reads as its name); a long one as its own description.
    expect(m["picking.md"].text).toBe(SHORT.replace("[[press-day]]", "press-day"));
    expect(m["press-day.md"].text).toBe(LONG_LINE);
    expect(m["barn.md"].text).toBe(GONE);
    for (const i of Object.values(m)) {
      expect(i.item.state).toBe("current");
      expect(i.item.audience?.kind).toBe("project");
      expect(i.item.source?.kind).toBe("import");
      expect(i.item.confirmed ?? null).toBe(null);
    }
    const project = m["barn.md"].item.audience?.project;
    expect(Object.values(m).every((i) => i.item.audience?.project === project)).toBe(true);
    const ids = Object.values(m).map((i) => i.id).sort();
    const kept = (await invoke<Change[]>("memory_changes")).filter((c) => c.by === BY && c.what === "kept" && c.items.some((i) => ids.includes(i)));
    console.log(`e2e: tool memory | entries in Recent | ${JSON.stringify(kept.map((c) => c.items.length))}`);
    expect(kept.length).toBe(1);
    expect([...kept[0].items].sort()).toEqual(ids);
  });

  it("lists the project, and keeps the notes folder as that AI's documents under the project's name", async function () {
    const projects = await invoke<string[]>("tool_projects");
    console.log(`e2e: tool memory | projects from the program | ${JSON.stringify(projects)}`);
    expect(projects).toContain(work);
    const folders = await invoke<{ folder_id: string; documents: number; meta: { path: string; ai_ids: string[]; label?: string | null } }[]>("corpus_folders");
    const folder = folders.find((f) => f.meta.path === notes);
    console.log(`e2e: tool memory | the notes folder among documents | ${JSON.stringify(folder ? [folder.meta.label, folder.meta.ai_ids, folder.documents] : null)}`);
    expect(folder?.meta.label).toBe(`orchard-${RUN}: Claude Code memory`);
    expect(folder?.meta.ai_ids).toContain(ai.id);
  });

  it("follows a note that changed, closes the item of a note that is gone, and leaves what the person corrected", async function () {
    this.timeout(600_000);
    const before = await mine();
    // The person corrects one item here.
    const theirs = `The press runs on ${RUN} Fridays now.`;
    await invoke("memory_item_change", { id: before["press-day.md"].id, edit: { do: "correct", text: theirs } });
    // In the other program: one note edited, the corrected one edited too, one deleted.
    writeFileSync(join(notes, "picking.md"), note("picking", "When pears are picked.", SHORT_NEXT));
    writeFileSync(join(notes, "press-day.md"), note("press-day", `${LONG_LINE} And on Mondays.`, "x ".repeat(900)));
    rmSync(join(notes, "barn.md"));
    await choose("realtime", true);
    const m = await until("the notes were followed", (x) => x["picking.md"]?.text === SHORT_NEXT && x["barn.md"]?.item.state === "not_needed");
    expect(m["picking.md"].id).toBe(before["picking.md"].id);
    expect(m["picking.md"].item.state).toBe("current");
    expect(m["press-day.md"].text).toBe(theirs);
    const closed = (await invoke<Change[]>("memory_changes")).filter((c) => c.by === BY && c.what === "closed" && c.items.includes(before["barn.md"].id));
    expect(closed.length).toBe(1);

    await browser.url("tauri://localhost/your-memory/");
    await browser.pause(3_000);
    await shot("tool-memory-memory-page");
  });

  it("brings nothing more once the switch is off", async function () {
    this.timeout(300_000);
    await choose("realtime", false);
    writeFileSync(join(notes, "late.md"), note("late", "A late note.", `A note ${RUN} written after the switch went off.`));
    await choose("realtime", false);
    await browser.pause(10_000);
    expect(Object.keys(await mine())).not.toContain("late.md");
    await choose("off", false);
  });
});
