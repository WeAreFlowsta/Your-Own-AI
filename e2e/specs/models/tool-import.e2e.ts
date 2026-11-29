// Bringing in another program's sessions, by "Import once" or "Realtime
// sync": nothing is read until the person chooses; once takes what there
// is, leaves out the folders the person left out, and goes back to off;
// realtime takes what a session adds after its program has paused, and
// leaves a session still being written to for later. The sessions are
// written into the test app's own home folder (e2e/profile), never the
// real one, and every line is built from a short word list.
import { appendFileSync, mkdirSync, utimesSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { waitForChat, invoke, invokeLong } from "./_helpers";

const WORDS = "harbor lantern ticket ledger orchard copper window ferry marble signal garden timber anchor velvet candle meadow".split(" ");
const sentence = (seed: number, n: number) => Array.from({ length: 9 }, (_, i) => WORDS[(seed + n * 7 + i * 3) % WORDS.length]).join(" ") + ` number ${n}.`;
const lines = (cwd: string, seed: number, from: number, to: number, startMs: number) =>
  Array.from({ length: to - from }, (_, k) => {
    const i = from + k;
    return JSON.stringify({
      type: i % 2 === 0 ? "user" : "assistant",
      cwd,
      timestamp: new Date(startMs + i * 30_000).toISOString(),
      message: { role: i % 2 === 0 ? "user" : "assistant", content: [{ type: "text", text: sentence(seed, i) }] },
    });
  }).join("\n") + "\n";
/** The program stopped writing to this file a while ago. */
const paused = (file: string) => {
  const then = new Date(Date.now() - 10 * 60_000);
  utimesSync(file, then, then);
};

type Folder = { key: string; folder: string | null; name: string; sessions: number; on: boolean };
type Choice = { tool: string; mode: string; aiId: string; aiName: string; onlyPerson: boolean; foldersOff: string[] };
type Status = { tool: string; found: boolean; sessions: number; folders: Folder[]; choice: Choice; taken: number; messages: number; behind: number; running: boolean };

describe("another program's sessions", () => {
  const home = process.env.YOAI_E2E_HOME ?? resolve(process.cwd(), "e2e/profile");
  const store = join(home, ".claude", "projects");
  const bakery = join(store, "-scratch-bakery");
  const client = join(store, "-scratch-client");
  const start = Date.UTC(2026, 4, 11, 9, 0, 0);
  const a = join(bakery, "aaaaaaaa-2222-4333-8444-00000000000a.jsonl");
  const b = join(bakery, "bbbbbbbb-2222-4333-8444-00000000000b.jsonl");
  const c = join(client, "cccccccc-2222-4333-8444-00000000000c.jsonl");
  let ai: { name: string; agent: string };

  const status = async () => (await invoke<Status[]>("tool_import_status"))[0];
  const choose = (mode: string, foldersOff: string[] = []) =>
    invoke<Status[]>("tool_import_set", { choice: { tool: "claude-code", mode, aiId: ai.agent, aiName: ai.name, onlyPerson: false, foldersOff } });
  const until = async (what: string, ok: (s: Status) => boolean, timeout = 180_000) => {
    let s: Status | null = null;
    await browser.waitUntil(async () => {
      s = await status();
      return ok(s);
    }, { timeout, interval: 2_000, timeoutMsg: `${what}: ${JSON.stringify(s)}` });
    console.log(`e2e: tool import | ${what} | mode ${s!.choice.mode}, ${s!.taken} session(s), ${s!.messages} message(s), ${s!.behind} behind`);
    return s!;
  };
  const imported = async () =>
    (await invokeLong<{ hash: string; source?: string | null; title?: string | null }[]>("get_conversations", { agentKey: ai.agent }, 300_000)).filter((x) => (x.source ?? "") === "import:claude-code");

  before(async function () {
    this.timeout(600_000);
    await waitForChat();
    await browser.setTimeout({ script: 180_000 });
    const found = await browser.execute(async () => {
      const t = (window as any).__TAURI__;
      const path = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
      const st = await t.store.load(path);
      const ais = ((await st.get("custom-ais")) || []) as { name?: string; agentPubKey?: string }[];
      return ais[0] ? { name: ais[0].name ?? "", agent: ais[0].agentPubKey ?? "" } : null;
    });
    expect(found?.agent).toBeTruthy();
    ai = found!;
    mkdirSync(bakery, { recursive: true });
    mkdirSync(client, { recursive: true });
    writeFileSync(a, lines("/scratch/bakery", 1, 0, 12, start));
    writeFileSync(b, lines("/scratch/bakery", 40, 0, 8, start + 3_600_000));
    writeFileSync(c, lines("/scratch/client", 80, 0, 6, start + 7_200_000));
    [a, b, c].forEach(paused);
  });

  it("is found and left alone until the person chooses", async function () {
    const s = await status();
    console.log(`e2e: tool import | found | ${JSON.stringify(s)}`);
    expect(s.found).toBe(true);
    expect(s.sessions).toBe(3);
    expect(s.choice.mode).toBe("off");
    expect(s.taken).toBe(0);
    expect(s.behind).toBe(3);
    expect(s.folders.map((f) => [f.name, f.sessions, f.on])).toEqual([["bakery", 2, true], ["client", 1, true]]);
    expect(s.folders[0].folder).toBe("/scratch/bakery");
    expect((await imported()).length).toBe(0);
  });

  it("imports once what the chosen folders hold, then goes back to off", async function () {
    this.timeout(600_000);
    await choose("once", ["-scratch-client"]);
    const s = await until("once, without the client folder", (x) => x.choice.mode === "off" && x.taken === 2 && !x.running);
    expect(s.messages).toBe(20);
    expect(s.choice.foldersOff).toEqual(["-scratch-client"]);
    expect(s.choice.aiId).toBe(ai.agent);
    expect(s.folders.find((f) => f.name === "client")?.on).toBe(false);
    expect((await imported()).length).toBe(2);
  });

  it("with realtime sync takes the rest, then what a session adds once its program has paused", async function () {
    this.timeout(900_000);
    await choose("realtime");
    let s = await until("realtime, every folder", (x) => x.taken === 3 && x.messages === 26 && !x.running);
    expect(s.choice.mode).toBe("realtime");
    expect(s.behind).toBe(0);

    // The program is writing to a session right now: it waits.
    appendFileSync(a, lines("/scratch/bakery", 1, 12, 16, start));
    await choose("realtime");
    await browser.pause(8_000);
    s = await status();
    console.log(`e2e: tool import | still being written to | ${s.messages} message(s), ${s.behind} behind`);
    expect(s.messages).toBe(26);
    expect(s.behind).toBe(1);

    // The program paused: what it added comes in, and nothing twice.
    paused(a);
    await choose("realtime");
    s = await until("after the pause", (x) => x.messages === 30 && x.behind === 0 && !x.running);
    expect(s.taken).toBe(3);
    const list = await imported();
    expect(list.length).toBe(3);
    const grown = await invokeLong<{ content: string; sequence: number }[]>("get_conversation_transcript", { agentKey: ai.agent, conversationHash: list.find((x) => (x.title ?? "").startsWith(sentence(1, 0).slice(0, 20)))!.hash }, 300_000);
    expect(grown.length).toBe(16);
    expect(grown[15].content).toBe(sentence(1, 15));
  });

  it("stops when switched off", async function () {
    this.timeout(300_000);
    await choose("off");
    appendFileSync(b, lines("/scratch/bakery", 40, 8, 10, start + 3_600_000));
    paused(b);
    await choose("off");
    await browser.pause(8_000);
    const s = await status();
    console.log(`e2e: tool import | off | ${s.messages} message(s), ${s.behind} behind`);
    expect(s.choice.mode).toBe("off");
    expect(s.messages).toBe(30);
    expect(s.behind).toBe(1);
  });
});
