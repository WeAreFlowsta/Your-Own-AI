// Bringing in another program's sessions, by "Import once" or "Realtime
// sync": nothing is read until the person chooses; once takes what there
// is, leaves out the folders the person left out, and goes back to off;
// realtime takes what a session adds after its program has paused, and
// leaves a session still being written to for later. The sessions are
// written into the test app's own home folder (e2e/profile), never the
// real one, and every line is built from a short word list. The last steps
// do the same for a program that writes its sessions as files in another
// shape, and for one that keeps them all in one database.
import { appendFileSync, mkdirSync, utimesSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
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
  // The folder the bakery sessions were held in: a real one on this
  // computer. The client's ("/scratch/client") is not.
  const work = join(home, "work", "bakery");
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
    mkdirSync(work, { recursive: true });
    mkdirSync(client, { recursive: true });
    writeFileSync(a, lines(work, 1, 0, 12, start));
    writeFileSync(b, lines(work, 40, 0, 8, start + 3_600_000));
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
    expect(s.folders[0].folder).toBe(work);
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
    appendFileSync(a, lines(work, 1, 12, 16, start));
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

  it("knows the folder of an imported conversation's project on this computer, and only a real one", async function () {
    this.timeout(300_000);
    const list = await imported();
    const all = await invokeLong<{ hash: string; project_name?: string | null }[]>("get_conversations", { agentKey: ai.agent }, 300_000);
    const named = (name: string) => all.find((x) => list.some((l) => l.hash === x.hash) && x.project_name === name)?.hash;
    const folderOf = (hash: string, knownFolders: string[] = []) =>
      invoke<string | null>("conversation_project_folder", { agentKey: ai.agent, conversationHash: hash, knownFolders });
    const bakeryConversation = named("bakery");
    const clientConversation = named("client");
    expect(bakeryConversation).toBeTruthy();
    expect(clientConversation).toBeTruthy();
    // Held in a folder that is here: that folder.
    expect(await folderOf(bakeryConversation!)).toBe(work);
    // Held in a folder that is not on this computer: none, never a guess,
    // also when other folders are known here.
    expect(await folderOf(clientConversation!)).toBeNull();
    expect(await folderOf(clientConversation!, [work])).toBeNull();
    // A conversation that is no import has none.
    expect(await folderOf("not-a-conversation", [work])).toBeNull();
  });

  it("stops when switched off", async function () {
    this.timeout(300_000);
    await choose("off");
    appendFileSync(b, lines(work, 40, 8, 10, start + 3_600_000));
    paused(b);
    await choose("off");
    await browser.pause(8_000);
    const s = await status();
    console.log(`e2e: tool import | off | ${s.messages} message(s), ${s.behind} behind`);
    expect(s.choice.mode).toBe("off");
    expect(s.messages).toBe(30);
    expect(s.behind).toBe(1);
  });

  const statusOf = async (tool: string) => (await invoke<Status[]>("tool_import_status")).find((x) => x.tool === tool)!;
  const chooseFor = (tool: string, mode: string) =>
    invoke<Status[]>("tool_import_set", { choice: { tool, mode, aiId: ai.agent, aiName: ai.name, onlyPerson: false, foldersOff: [] } });
  const untilFor = async (tool: string, what: string, ok: (s: Status) => boolean, timeout = 180_000) => {
    let s: Status | null = null;
    await browser.waitUntil(async () => {
      s = await statusOf(tool);
      return ok(s);
    }, { timeout, interval: 2_000, timeoutMsg: `${tool}, ${what}: ${JSON.stringify(s)}` });
    console.log(`e2e: tool import | ${tool} | ${what} | mode ${s!.choice.mode}, ${s!.taken} session(s), ${s!.messages} message(s), ${s!.behind} behind`);
    return s!;
  };
  const importedFrom = async (tool: string) =>
    (await invokeLong<{ hash: string; source?: string | null; title?: string | null }[]>("get_conversations", { agentKey: ai.agent }, 300_000)).filter((x) => (x.source ?? "") === `import:${tool}`);
  const transcript = (hash: string) => invokeLong<{ content: string; sequence: number }[]>("get_conversation_transcript", { agentKey: ai.agent, conversationHash: hash }, 300_000);

  it("brings in a program that writes its sessions in another shape, and leaves the first program as it was", async function () {
    this.timeout(900_000);
    const day = join(home, ".codex", "sessions", "2026", "05", "12");
    const file = join(day, "rollout-2026-05-12T09-00-00-dddddddd-2222-4333-8444-00000000000d.jsonl");
    const began = Date.UTC(2026, 4, 12, 9, 0, 0);
    const said = (from: number, to: number) =>
      Array.from({ length: to - from }, (_, k) => {
        const i = from + k;
        const person = i % 2 === 0;
        return JSON.stringify({
          timestamp: new Date(began + (i + 1) * 30_000).toISOString(),
          type: "response_item",
          payload: { type: "message", role: person ? "user" : "assistant", content: [{ type: person ? "input_text" : "output_text", text: sentence(120, i) }] },
        });
      }).join("\n") + "\n";
    mkdirSync(day, { recursive: true });
    writeFileSync(
      file,
      JSON.stringify({ timestamp: new Date(began).toISOString(), type: "session_meta", payload: { id: "dddddddd", cwd: "/scratch/depot" } }) + "\n" +
        JSON.stringify({ timestamp: new Date(began + 1_000).toISOString(), type: "response_item", payload: { type: "function_call", name: "shell" } }) + "\n" +
        said(0, 6),
    );
    paused(file);

    let s = await statusOf("codex");
    expect([s.found, s.sessions, s.choice.mode, s.taken, s.behind]).toEqual([true, 1, "off", 0, 1]);
    expect(s.folders.map((f) => [f.name, f.folder, f.sessions])).toEqual([["depot", "/scratch/depot", 1]]);
    expect((await importedFrom("codex")).length).toBe(0);

    await chooseFor("codex", "once");
    s = await untilFor("codex", "once", (x) => x.choice.mode === "off" && x.taken === 1 && !x.running);
    expect(s.messages).toBe(6);
    expect(s.behind).toBe(0);

    // The session goes on and its program pauses: realtime sync adds only what is new.
    appendFileSync(file, said(6, 8));
    paused(file);
    await chooseFor("codex", "realtime");
    s = await untilFor("codex", "after the pause", (x) => x.messages === 8 && x.behind === 0 && !x.running);
    const list = await importedFrom("codex");
    expect(list.length).toBe(1);
    const held = await transcript(list[0].hash);
    expect(held.map((m) => m.content)).toEqual(Array.from({ length: 8 }, (_, i) => sentence(120, i)));
    await chooseFor("codex", "off");

    // The first program's own choice and count did not move.
    const first = await status();
    expect([first.choice.mode, first.messages, first.running]).toEqual(["off", 30, false]);
  });

  it("brings in a program that keeps every session in one database, by what each session has added", async function () {
    this.timeout(900_000);
    const dir = join(home, ".config", "Cursor", "User", "globalStorage");
    mkdirSync(dir, { recursive: true });
    const db = new DatabaseSync(join(dir, "state.vscdb"));
    db.exec("CREATE TABLE IF NOT EXISTS cursorDiskKV (key TEXT PRIMARY KEY, value BLOB)");
    const put = db.prepare("INSERT OR REPLACE INTO cursorDiskKV (key, value) VALUES (?, ?)");
    const began = Date.UTC(2026, 4, 13, 9, 0, 0);
    const conversation = (upTo: number, changedAt: number) =>
      put.run(
        "composerData:eeeeeeee",
        JSON.stringify({
          composerId: "eeeeeeee",
          name: "Ferry timetable",
          createdAt: began,
          lastUpdatedAt: changedAt,
          workspaceIdentifier: { id: "w", uri: { fsPath: "/scratch/quay" } },
          // Every third entry is a step with no words, as a tool step is.
          fullConversationHeadersOnly: Array.from({ length: upTo }, (_, i) => ({ bubbleId: `b${i}`, type: i % 3 === 0 ? 1 : 2 })),
        }),
      );
    const bubbles = (from: number, to: number) => {
      for (let i = from; i < to; i++) {
        put.run(`bubbleId:eeeeeeee:b${i}`, JSON.stringify({ text: i % 3 === 2 ? "" : sentence(200, i), createdAt: new Date(began + i * 30_000).toISOString() }));
      }
    };
    const words = (upTo: number) => Array.from({ length: upTo }, (_, i) => i).filter((i) => i % 3 !== 2).map((i) => sentence(200, i));
    bubbles(0, 6);
    conversation(6, Date.now() - 10 * 60_000);

    let s = await statusOf("cursor");
    expect([s.found, s.sessions, s.choice.mode, s.taken, s.behind]).toEqual([true, 1, "off", 0, 1]);
    expect(s.folders.map((f) => [f.name, f.folder])).toEqual([["quay", "/scratch/quay"]]);

    await chooseFor("cursor", "realtime");
    s = await untilFor("cursor", "realtime", (x) => x.taken === 1 && x.messages === 4 && x.behind === 0 && !x.running);

    // The conversation was added to a moment ago: it waits.
    bubbles(6, 9);
    conversation(9, Date.now());
    await chooseFor("cursor", "realtime");
    await browser.pause(8_000);
    s = await statusOf("cursor");
    console.log(`e2e: tool import | cursor | just added to | ${s.messages} message(s), ${s.behind} behind`);
    expect([s.messages, s.behind]).toEqual([4, 1]);

    // Nothing more for a while: what it added comes in, and nothing twice.
    conversation(9, Date.now() - 10 * 60_000);
    await chooseFor("cursor", "realtime");
    s = await untilFor("cursor", "after the pause", (x) => x.messages === 6 && x.behind === 0 && !x.running);
    db.close();
    const list = await importedFrom("cursor");
    expect(list.length).toBe(1);
    expect(list[0].title).toBe("Ferry timetable");
    expect((await transcript(list[0].hash)).map((m) => m.content)).toEqual(words(9));
    await chooseFor("cursor", "off");
  });
});
