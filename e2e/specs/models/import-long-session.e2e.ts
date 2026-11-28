// What a long coding session costs to import, measured: a made-up Claude
// Code session of about a thousand messages is written to a scratch folder,
// imported and given to an AI; then a second, short session is imported the
// same way, which says what a few more messages cost once the AI's record is
// that long. After each: how long the conversation list and the long
// conversation take to read, and how long memory's reader takes to make it
// searchable. Nothing here is anyone's real history: every sentence is made
// from a small list of words. Prints figures, and holds memory to the whole
// import: every imported message is searchable, also when memory's reader
// looked while the import was still being written. Long: YOAI_E2E_LONG.
import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { waitForChat, invoke, invokeLong } from "./_helpers";

const LONG_MESSAGES = Number(process.env.YOAI_E2E_IMPORT_MESSAGES || 1040);
const SHORT_MESSAGES = 20;
const WORDS = "harbor lantern ticket ledger orchard copper window ferry marble signal garden timber anchor velvet candle meadow bridge pepper canvas summit river basket thimble quarry saddle".split(" ");

/** A made-up sentence stream of about `chars` characters, steady for a seed. */
function prose(seed: number, chars: number): string {
  let s = seed * 2654435761 % 4294967296;
  const next = () => (s = (s * 1664525 + 1013904223) % 4294967296);
  const out: string[] = [];
  let n = 0;
  while (n < chars) {
    const len = 6 + (next() % 9);
    const words = Array.from({ length: len }, () => WORDS[next() % WORDS.length]);
    const sentence = words.join(" ");
    out.push(sentence[0].toUpperCase() + sentence.slice(1) + ".");
    n += sentence.length + 2;
  }
  return out.join(" ");
}

/** One session file in the shape the tool writes: a line per message. */
function sessionFile(dir: string, id: string, startMs: number, messages: number, seed: number) {
  const lines: string[] = [];
  for (let i = 0; i < messages; i++) {
    const user = i % 3 === 0;
    lines.push(JSON.stringify({
      type: user ? "user" : "assistant",
      sessionId: id,
      cwd: "/scratch/made-up-project",
      timestamp: new Date(startMs + i * 45_000).toISOString(),
      message: { role: user ? "user" : "assistant", content: [{ type: "text", text: prose(seed + i, user ? 320 : 1200) }] },
    }));
  }
  writeFileSync(join(dir, `${id}.jsonl`), lines.join("\n") + "\n");
}

const secs = (ms: number) => (ms / 1000).toFixed(1);

describe("a long coding session, imported", () => {
  it("is timed: the import, a short one after it, listing, reading and memory", async function () {
    if (!process.env.YOAI_E2E_LONG) this.skip();
    this.timeout(7_200_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });

    const root = mkdtempSync(join(tmpdir(), "yoai-import-measure-"));
    const longDir = join(root, "long");
    const shortDir = join(root, "short");
    mkdirSync(longDir);
    mkdirSync(shortDir);
    const start = Date.UTC(2026, 2, 3, 9, 0, 0);
    sessionFile(longDir, "11111111-aaaa-4bbb-8ccc-000000000001", start, LONG_MESSAGES, 1);
    sessionFile(shortDir, "22222222-aaaa-4bbb-8ccc-000000000002", start + 86_400_000 * 3, SHORT_MESSAGES, 900_001);

    const ai = await browser.execute(async () => {
      const t = (window as any).__TAURI__;
      const path = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
      const store = await t.store.load(path);
      const ais = ((await store.get("custom-ais")) || []) as { name?: string; agentPubKey?: string }[];
      return ais[0] ? { name: ais[0].name ?? "", agent: ais[0].agentPubKey ?? "" } : null;
    });
    expect(ai?.agent).toBeTruthy();

    const listTime = async () => {
      const t0 = Date.now();
      const list = await invokeLong<{ hash: string; source?: string | null }[]>("get_conversations", { agentKey: ai!.agent }, 600_000);
      return { ms: Date.now() - t0, list };
    };
    const importFolder = async (dir: string) => {
      const t0 = Date.now();
      const summary = await invokeLong<{ archive_id: string; conversation_count: number; message_count?: number }>("import_conversations_scan", { path: dir, mode: null, sourceHint: "claude-code" }, 600_000);
      const scanMs = Date.now() - t0;
      const t1 = Date.now();
      const written = await invokeLong<number>("import_archive_adopt", { archiveId: summary.archive_id, aiId: ai!.agent, aiName: ai!.name }, 3_600_000);
      return { scanMs, adoptMs: Date.now() - t1, written, summary };
    };
    const memoryRead = async (expected: number) => {
      const t0 = Date.now();
      await invoke("memory_read_now", { on: true });
      let s: any = null;
      await browser.waitUntil(async () => {
        s = await invoke<any>("memory_reading_status");
        return s && s.read >= expected && s.read >= s.total && !s.waiting;
      }, { timeout: 3_000_000, interval: 5_000, timeoutMsg: "memory's reader did not finish" });
      return { ms: Date.now() - t0, read: s.read as number, passages: s.passages as number };
    };

    const before = await listTime();
    console.log(`e2e: import measure | before | list ${before.list.length} conversation(s) in ${before.ms} ms`);

    const long = await importFolder(longDir);
    console.log(`e2e: import measure | long session | ${LONG_MESSAGES} messages | read from the file in ${long.scanMs} ms | written in ${secs(long.adoptMs)} s (${(long.adoptMs / LONG_MESSAGES).toFixed(0)} ms a message) | ${long.written} conversation(s)`);
    expect(long.written).toBe(1);

    const afterLong = await listTime();
    const imported = afterLong.list.find((c) => (c.source ?? "").startsWith("import:"));
    expect(imported).toBeTruthy();
    const t0 = Date.now();
    const transcript = await invokeLong<unknown[]>("get_conversation_transcript", { agentKey: ai!.agent, conversationHash: imported!.hash }, 600_000);
    console.log(`e2e: import measure | after the long session | list ${afterLong.list.length} in ${afterLong.ms} ms | the long conversation read in ${Date.now() - t0} ms (${transcript.length} messages)`);

    const mem1 = await memoryRead(LONG_MESSAGES);
    console.log(`e2e: import measure | memory after the long session | searchable in ${secs(mem1.ms)} s | ${mem1.read} messages, ${mem1.passages} passages`);

    const short = await importFolder(shortDir);
    console.log(`e2e: import measure | short session after it | ${SHORT_MESSAGES} messages | written in ${secs(short.adoptMs)} s (${(short.adoptMs / SHORT_MESSAGES).toFixed(0)} ms a message) | ${short.written} conversation(s)`);
    expect(short.written).toBe(1);

    const afterShort = await listTime();
    const mem2 = await memoryRead(LONG_MESSAGES + SHORT_MESSAGES);
    console.log(`e2e: import measure | after the short session | list ${afterShort.list.length} in ${afterShort.ms} ms | memory searchable in ${secs(mem2.ms)} s | ${mem2.read} messages, ${mem2.passages} passages`);
  });
});
