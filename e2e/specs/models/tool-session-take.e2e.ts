// A session of another program, taken into an AI's conversations and kept
// level with it: the first take makes one conversation, a take with
// nothing new adds nothing, a session that grew gets only what was added,
// in order, and a session imported by hand before goes on in the same
// conversation instead of a second one. Every made-up line here is built
// from a short word list.
import { appendFileSync, mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { waitForChat, invoke, invokeLong } from "./_helpers";

const WORDS = "harbor lantern ticket ledger orchard copper window ferry marble signal garden timber anchor velvet candle meadow".split(" ");
const sentence = (n: number) => Array.from({ length: 9 }, (_, i) => WORDS[(n * 7 + i * 3) % WORDS.length]).join(" ") + ` number ${n}.`;
const line = (session: string, i: number, startMs: number) =>
  JSON.stringify({
    type: i % 2 === 0 ? "user" : "assistant",
    sessionId: session,
    cwd: "/scratch/made-up-project",
    timestamp: new Date(startMs + i * 30_000).toISOString(),
    message: { role: i % 2 === 0 ? "user" : "assistant", content: [{ type: "text", text: sentence(i) }] },
  });
const lines = (session: string, from: number, to: number, startMs: number) =>
  Array.from({ length: to - from }, (_, k) => line(session, from + k, startMs)).join("\n") + "\n";

type Taken = { added: number; written: number; conversation: string; started: boolean };
type Entry = { role: string; content: string; sequence: number };

describe("a session of another program", () => {
  const root = mkdtempSync(join(tmpdir(), "yoai-tool-session-"));
  const start = Date.UTC(2026, 3, 7, 10, 0, 0);
  let ai: { name: string; agent: string };
  const take = (path: string, onlyPerson = false) =>
    invokeLong<Taken>("tool_session_take_dev", { path, aiId: ai.agent, aiName: ai.name, onlyPerson }, 600_000);
  const transcript = (hash: string) => invokeLong<Entry[]>("get_conversation_transcript", { agentKey: ai.agent, conversationHash: hash }, 300_000);
  const imported = async () =>
    (await invokeLong<{ hash: string; source?: string | null; project?: string | null }[]>("get_conversations", { agentKey: ai.agent }, 300_000)).filter((c) => (c.source ?? "") === "import:claude-code");

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });
    const found = await browser.execute(async () => {
      const t = (window as any).__TAURI__;
      const path = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
      const store = await t.store.load(path);
      const ais = ((await store.get("custom-ais")) || []) as { name?: string; agentPubKey?: string }[];
      return ais[0] ? { name: ais[0].name ?? "", agent: ais[0].agentPubKey ?? "" } : null;
    });
    expect(found?.agent).toBeTruthy();
    ai = found!;
  });

  it("becomes one conversation, and a second take with nothing new adds nothing", async function () {
    this.timeout(600_000);
    const file = join(root, "aaaaaaaa-1111-4222-8333-000000000001.jsonl");
    writeFileSync(file, lines("a1", 0, 30, start));
    const first = await take(file);
    console.log(`e2e: session take | first | ${JSON.stringify(first)}`);
    expect(first.started).toBe(true);
    expect(first.added).toBe(30);
    expect(first.written).toBe(30);
    const held = await transcript(first.conversation);
    expect(held.length).toBe(30);
    expect(held.map((e) => e.sequence)).toEqual(Array.from({ length: 30 }, (_, i) => i));
    expect(held[29].content).toBe(sentence(29));
    const listed = await imported();
    expect(listed.length).toBe(1);
    // The conversation carries the project its starting folder is. That
    // folder is not on this computer, so it is named by its path.
    console.log(`e2e: session take | project | ${listed[0].project}`);
    expect(listed[0].project ?? "").toMatch(/^path:[0-9a-f]{32}$/);

    const again = await take(file);
    console.log(`e2e: session take | again | ${JSON.stringify(again)}`);
    expect(again.added).toBe(0);
    expect(again.started).toBe(false);
    expect(again.conversation).toBe(first.conversation);
    expect((await transcript(first.conversation)).length).toBe(30);
  });

  it("that grew gets only what was added, in order, and memory can find it", async function () {
    this.timeout(900_000);
    const file = join(root, "aaaaaaaa-1111-4222-8333-000000000001.jsonl");
    appendFileSync(file, lines("a1", 30, 36, start));
    const more = await take(file);
    console.log(`e2e: session take | grew | ${JSON.stringify(more)}`);
    expect(more.added).toBe(6);
    expect(more.written).toBe(36);
    expect(more.started).toBe(false);
    const held = await transcript(more.conversation);
    expect(held.length).toBe(36);
    expect(held.map((e) => e.sequence)).toEqual(Array.from({ length: 36 }, (_, i) => i));
    expect(held[35].content).toBe(sentence(35));
    expect((await imported()).length).toBe(1);
    // The person's other devices are told how long it is now, in a row of its own.
    const rows = await invoke<{ id: string; structured?: { sys?: string; messages?: number } | null }[]>("list_memory_rows_cached", { scope: "memory" });
    const length = rows.filter((r) => r.structured?.sys === "len");
    console.log(`e2e: session take | length rows | ${JSON.stringify(length.map((r) => [r.id, r.structured?.messages]))}`);
    expect(length.some((r) => r.structured?.messages === 36)).toBe(true);

    await invoke("memory_read_now", { on: true });
    let status: any = null;
    await browser.waitUntil(async () => {
      status = await invoke<any>("memory_reading_status");
      return status && status.read >= 36 && status.read >= status.total && !status.waiting;
    }, { timeout: 600_000, interval: 3_000, timeoutMsg: "memory did not read the whole session" });
    console.log(`e2e: session take | memory | read ${status.read} of ${status.total}, ${status.passages} passages`);
  });

  it("imported by hand before goes on in the same conversation", async function () {
    this.timeout(900_000);
    const dir = join(root, "by-hand");
    mkdirSync(dir);
    const file = join(dir, "bbbbbbbb-1111-4222-8333-000000000002.jsonl");
    const began = start + 86_400_000;
    writeFileSync(file, lines("b2", 0, 10, began));
    const summary = await invokeLong<{ archive_id: string }>("import_conversations_scan", { path: dir, mode: null, sourceHint: "claude-code" }, 300_000);
    expect(await invokeLong<number>("import_archive_adopt", { archiveId: summary.archive_id, aiId: ai.agent, aiName: ai.name }, 600_000)).toBe(1);
    expect((await imported()).length).toBe(2);

    appendFileSync(file, lines("b2", 10, 14, began));
    const on = await take(file);
    console.log(`e2e: session take | after an import by hand | ${JSON.stringify(on)}`);
    expect(on.started).toBe(false);
    expect(on.added).toBe(4);
    expect(on.written).toBe(14);
    const held = await transcript(on.conversation);
    expect(held.length).toBe(14);
    expect(held[13].content).toBe(sentence(13));
    expect((await imported()).length).toBe(2);
  });

  it("can be taken with only what the person said", async function () {
    this.timeout(600_000);
    const file = join(root, "cccccccc-1111-4222-8333-000000000003.jsonl");
    writeFileSync(file, lines("c3", 0, 9, start + 2 * 86_400_000));
    const only = await take(file, true);
    console.log(`e2e: session take | only the person | ${JSON.stringify(only)}`);
    expect(only.added).toBe(5);
    const held = await transcript(only.conversation);
    expect(held.every((e) => e.role === "user")).toBe(true);
    expect(held.map((e) => e.sequence)).toEqual([0, 1, 2, 3, 4]);
  });
});
