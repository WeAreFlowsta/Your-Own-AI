// Projects and project memory: how long things take and what the person
// sees (10-17: "the best experience possible for devs using yoai").
// The 10-16 evening session is the reason: a project note took five minutes
// to save and the memory seven to read back, because every save and read
// walked every AI's whole conversation list, and a slow read started a
// second memory conversation (one folder had 18 on one AI).
//
// Every timed step is checked against a budget and written to
// e2e/shots/projects-timings.json, so a run is a measurement as well as a
// pass. The agent legs need the Build helper on this machine (skipped
// otherwise); the memory legs need only the records.
import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { SHOTS } from "../../wdio.conf";
import { shot, invoke, waitForChat, ask, lastReply, resetAiModels, seedConversations } from "./_helpers";

const RUN = Date.now().toString(36);
const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/project-${RUN}`);
const DEPLOY = `make ship-${RUN}`;
// YOAI_E2E_HELPER: another copy of the helper to drive (a new release, before the app installs it).
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");

const timings: Record<string, { ms: number; budget: number }> = {};
async function timed<T>(name: string, budget: number, step: () => Promise<T>): Promise<T> {
  const t0 = Date.now();
  const out = await step();
  const ms = Date.now() - t0;
  timings[name] = { ms, budget };
  console.log(`e2e: ${name} ${ms} ms (budget ${budget})`);
  expect(ms).toBeLessThan(budget);
  return out;
}

type Writer = { key: string; name: string };
const writers = () =>
  browser.execute(async () => {
    const t = (window as any).__TAURI__;
    const path = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
    const store = await t.store.load(path);
    const ais = ((await store.get("custom-ais")) || []) as { agentPubKey?: string; name: string }[];
    return ais.filter((a) => a.agentPubKey).map((a) => ({ key: a.agentPubKey!, name: a.name }));
  }) as Promise<Writer[]>;

/** The memory conversations the index names for a folder: [agent, hash]. */
async function indexed(folder: string): Promise<[string, string][]> {
  const path = await invoke<string>("profile_store_path", { name: "project-memory-index.json" });
  const file = await invoke<{ content?: string }>("read_file_for_context", { filePath: path }).catch(() => ({ content: "" }));
  const all = JSON.parse(file.content || "{}") as Record<string, [string, string][]>;
  return all[folder] ?? [];
}
const perWriter = (rows: [string, string][]) =>
  rows.reduce<Record<string, number>>((m, [a]) => ((m[a.slice(0, 12)] = (m[a.slice(0, 12)] ?? 0) + 1), m), {});

const memory = (fresh = false) =>
  invoke<{ content: string; updatedAt: number; revisions: number }>("project_memory_get", { folder: FOLDER, fresh });

type KeptItem = { text: string; savedBy: string; item: { state: string; audience?: { kind: string; project?: string } } };
/** What memory holds now for a project: the kept items whose audience is that project. */
async function keptFor(folder: string): Promise<KeptItem[]> {
  const pid = await invoke<string>("project_identity_for", { folder });
  return (await invoke<KeptItem[]>("memory_items")).filter((i) => i.item.state === "current" && i.item.audience?.kind === "project" && i.item.audience.project === pid);
}

/** The agent's own tools, called the way the agent calls them. */
async function mcp(name: string, args: Record<string, unknown>, w: Writer) {
  const r = await fetch("http://127.0.0.1:11435/mcp", {
    method: "POST",
    headers: { "content-type": "application/json", "x-project": FOLDER, "x-agent-key": w.key, "x-agent-label": w.name },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }),
  });
  const body = await r.json();
  return { text: String(body?.result?.content?.[0]?.text ?? ""), isError: !!body?.result?.isError };
}

async function waitFor(what: string, timeout: number, check: () => Promise<boolean>) {
  await browser.waitUntil(check, { timeout, interval: 500, timeoutMsg: what });
}

describe("projects: memory saves and reads in seconds, one memory conversation per AI", () => {
  let a: Writer;
  let b: Writer | undefined;

  before(async () => {
    mkdirSync(FOLDER, { recursive: true });
    // A git project of its own: the profile it lies in is ignored by this repo, and a file git ignores is not given to the AI.
    execFileSync("git", ["init", "-q", FOLDER]);
    writeFileSync(resolve(FOLDER, "README.md"), "# Test project\n\nA folder for the project-memory tests.\n");
    await waitForChat();
    await waitFor("no AI was provisioned", 180_000, async () => (await writers()).length > 0);
    [a, b] = await writers();
    console.log(`e2e: writers ${a.name}${b ? ` and ${b.name}` : ""}; folder ${FOLDER}`);
  });

  after(() => {
    writeFileSync(resolve(SHOTS, "projects-timings.json"), JSON.stringify({ run: RUN, at: new Date().toISOString(), timings }, null, 2));
  });

  it("saves revisions on one memory conversation per AI and reads them back at once", async function () {
    this.timeout(300_000);
    await timed("save: first revision (starts the conversation)", 15_000, () =>
      invoke("project_memory_save", { writerKey: a.key, writerLabel: a.name, folder: FOLDER, content: "- first revision" }),
    );
    await timed("save: second revision", 10_000, () =>
      invoke("project_memory_save", { writerKey: a.key, writerLabel: a.name, folder: FOLDER, content: `- second revision\n- Deploys run with \`${DEPLOY}\`` }),
    );
    const quick = await timed("read: from the copy", 1_000, () => memory());
    expect(quick.content).toContain(DEPLOY);
    const fresh = await timed("read: from the records", 10_000, () => memory(true));
    expect(fresh.content).toContain(DEPLOY);
    expect(fresh.revisions).toBe(2);
    expect(fresh.updatedAt).toBeGreaterThan(0);
    const rows = await indexed(FOLDER);
    console.log(`e2e: index ${JSON.stringify(perWriter(rows))}`);
    expect(rows.length).toBe(1);
  });

  it("keeps the agent's note as a memory item for this project, at once", async function () {
    this.timeout(300_000);
    const before = (await memory(true)).revisions;
    const answer = await timed("agent note: the tool answers", 2_000, () => mcp("remember_for_project", { note: "Tests run with `npm test`." }, a));
    expect(answer.isError).toBe(false);
    await timed("agent note: in memory", 20_000, () =>
      waitFor("the agent's note never reached memory", 20_000, async () => (await keptFor(FOLDER)).some((i) => i.text.includes("npm test"))),
    );
    const item = (await keptFor(FOLDER)).find((i) => i.text.includes("npm test"))!;
    console.log(`e2e: kept for the project: ${JSON.stringify(item)}`);
    expect(item.savedBy.startsWith("ai:")).toBe(true);
    // The older project text is not written any more.
    expect((await memory(true)).revisions).toBe(before);
    expect((await indexed(FOLDER)).length).toBe(1);
  });

  it("gives a second AI its own conversation, and only one", async function () {
    if (!b) this.skip();
    this.timeout(120_000);
    await timed("save: a second AI's first revision", 15_000, () =>
      invoke("project_memory_save", { writerKey: b!.key, writerLabel: b!.name, folder: FOLDER, content: `- Deploys run with \`${DEPLOY}\`\n- revised by the second AI` }),
    );
    await invoke("project_memory_save", { writerKey: b!.key, writerLabel: b!.name, folder: FOLDER, content: `- Deploys run with \`${DEPLOY}\`\n- revised again` });
    const rows = await indexed(FOLDER);
    console.log(`e2e: index ${JSON.stringify(perWriter(rows))}`);
    expect(Object.values(perWriter(rows))).toEqual([1, 1]);
    expect((await memory(true)).content).toContain("revised again");
  });

});

describe("projects: the agent in a project", () => {
  let haveHelper = false;

  before(async () => {
    haveHelper = await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false);
    if (!haveHelper) return;
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
    // The agent serves on the AI's own model when the AI is pinned to a file
    // (a 4 GB card cannot hold the catalog coder at an agent window).
    const loaded = await invoke<string | null>("get_current_model");
    await browser.execute(async (file: string) => {
      const t = (window as any).__TAURI__;
      const path = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
      const store = await t.store.load(path);
      const ais = ((await store.get("custom-ais")) || []) as { model?: string }[];
      for (const x of ais) x.model = file;
      await store.set("custom-ais", ais);
      await store.save();
    }, loaded);
    await browser.url("tauri://localhost/chat/");
    await waitForChat();
  });

  after(async () => {
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
    writeFileSync(resolve(SHOTS, "projects-timings.json"), JSON.stringify({ run: RUN, at: new Date().toISOString(), timings }, null, 2));
  });

  async function openProject(label: string) {
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await timed(`open project: session up (${label})`, 120_000, async () => {
      await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
      await waitFor("the agent session never came up", 120_000, async () => {
        const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
        return s.running && !!s.sessionId;
      });
    });
  }

  it("opens the project, and Project memory opens Memory on it", async function () {
    if (!haveHelper) this.skip();
    this.timeout(300_000);
    await openProject("first");
    await shot("projects-open");
    await (await $('[data-testid="project-pill"]')).click();
    await (await $('[data-testid="open-project-memory"]')).click();
    // "Project memory" opens Memory on this project: its name at the top,
    // the Map's sentence about it, and its own rules on the Rules board.
    const leaf = FOLDER.split("/").filter(Boolean).pop()!;
    const line = await $('[data-testid="memory-project-line"]');
    await line.waitForDisplayed({ timeout: 30_000 });
    expect(await line.getText()).toContain(leaf);
    await waitFor("the Map's sentence never named the project", 30_000, async () =>
      ((await browser.execute(() => (document.querySelector('[data-testid="map-sentence"]') as HTMLElement | null)?.innerText ?? "")) as string).includes(` in ${leaf}:`),
    );
    await shot("projects-memory-map");
    // What an AI kept for this project sits in the project's subject, and
    // one press makes it a rule of the project.
    const pidHere = await invoke<string>("project_identity_for", { folder: FOLDER });
    const mapHere = await invoke<{ subjects: { id: string; kind: string; project: string | null; items: number }[] }>("memory_map", { view: { ai: null, project: pidHere } });
    const subjectHere = mapHere.subjects.find((s) => s.project === pidHere);
    console.log(`e2e: the project's view: ${JSON.stringify(mapHere.subjects.map((s) => [s.kind, s.items]))}`);
    expect(subjectHere?.items ?? 0).toBeGreaterThan(0);
    await browser.execute((id) => (window as any).__yoaiMap.select(id), subjectHere!.id);
    const makeRule = await $('[data-testid="item-make-rule"]');
    await makeRule.waitForExist({ timeout: 30_000 });
    const itsFile = () => { try { return readFileSync(resolve(FOLDER, "AGENTS.md"), "utf8"); } catch { return ""; } };
    const before = itsFile();
    await browser.execute((e) => (e as HTMLElement).click(), makeRule);
    await (await $('[data-testid="item-ruled"]')).waitForExist({ timeout: 60_000 });
    // It goes into the project's own instructions, where its AIs read it.
    await browser.waitUntil(() => itsFile().split("\n- ").length === before.split("\n- ").length + 1, { timeout: 30_000, timeoutMsg: `the rule is not in the project's AGENTS.md: ${itsFile()}` });
    await browser.execute((e) => (e as HTMLElement).click(), await $('[data-testid="memory-tab"][data-tab="rules"]'));
    const rules = await $('[data-testid="project-rules"]');
    await rules.waitForDisplayed({ timeout: 30_000 });
    expect(await rules.getText()).toContain("Project instructions");
    expect(await rules.getText()).toContain(leaf);
    await shot("projects-memory-rules");
    // "Show everywhere" leaves the project's view.
    await browser.execute((e) => (e as HTMLElement).click(), await $('[data-testid="memory-project-clear"]'));
    await line.waitForExist({ reverse: true, timeout: 20_000 });
    // Back to the chat, the project still open.
    await browser.execute(() => history.back());
    await (await $('[data-testid="chat-input"]')).waitForDisplayed({ timeout: 60_000 });
    await (await $('[data-testid="project-pill"]')).waitForDisplayed({ timeout: 30_000, timeoutMsg: "back in the chat, the project was no longer open" });
  });

  it("is given the project's rules in a new session", async function () {
    if (!haveHelper) this.skip();
    this.timeout(900_000);
    // The run's 8 GB cap holds the chat model at an agent window, the app
    // and the window - not the helper model besides (three runs went over).
    // The reply does not need it; anything that does starts it again.
    await invoke("stop_utility_server").catch(() => {});
    // A rule for this project is given with every message in it.
    const pid = await invoke<string>("project_identity_for", { folder: FOLDER });
    await invoke("save_memory_row", {
      agentKey: null,
      row: {
        id: `deploy-${RUN}`, scope: `project:${pid}`, kind: "rule", text: `Deploys in this project run with \`${DEPLOY}\`.`, structured: null,
        as_of: Date.now(), saved_by: "person", provenance: "authored", pinned: true, topics: [], replaces: [], deleted: false, updated_at: Date.now(), action_hash: null,
      },
    });
    await ask("Without using any tools: what command runs deploys in this project? Answer with the command only.");
    // A small local model may still reach for a tool (10-17: it asked to run
    // `find`, and the turn waited on the card). Decline, as a person who
    // wants the answer from memory would; the agent then answers.
    let declined = 0;
    const reply = await timed("agent: first reply in the project", 600_000, async () => {
      await browser.waitUntil(async () => {
        const deny = await $('[data-testid="permission-deny"]');
        if (await deny.isExisting().catch(() => false)) {
          await deny.click().catch(() => {});
          declined++;
        }
        return (await lastReply())?.state === "done";
      }, { timeout: 600_000, interval: 1_000, timeoutMsg: "the agent never finished" });
      return (await lastReply())!;
    });
    if (declined) console.log(`e2e: declined ${declined} tool request(s)`);
    console.log(`e2e: reply "${reply.text.slice(0, 200)}"`);
    await shot("projects-agent-reply");
    // What the session's last call carried: is the rule in it, and where.
    const { agent: request } = (await (await fetch("http://127.0.0.1:11435/internal/last-chat-request")).json()) as { agent: { messages?: { role: string; content: unknown }[] } | null };
    const text = (c: unknown) => (typeof c === "string" ? c : Array.isArray(c) ? c.map((p: { text?: string }) => p.text ?? "").join("\n") : "");
    const shape = (request?.messages ?? []).map((m) => `${m.role}:${text(m.content).length}${text(m.content).includes(DEPLOY) ? "*" : ""}`);
    console.log(`e2e: the session's last call (role:characters, * holds the rule): ${shape.join(" ")}`);
    const person = [...(request?.messages ?? [])].reverse().find((m) => m.role === "user" && text(m.content).includes("<user_query>"));
    console.log(`e2e: the person's prompt as sent: ${JSON.stringify(text(person?.content).slice(0, 1500))}`);
    console.log(`e2e: the end of that prompt: ${JSON.stringify(text(person?.content).slice(-700))}`);
    console.log(`e2e: each message of that call (role, has the project heading, has the other rule): ${JSON.stringify((request?.messages ?? []).map((m) => [m.role, text(m.content).includes("Rules for this project:"), text(m.content).includes("npm test")]))}`);
    console.log(`e2e: the project's rules in the records now: ${JSON.stringify((await invoke<{ kind: string; text: string; deleted: boolean }[]>("list_memory_rows", { agentKey: null, scope: `project:${pid}` })).filter((r) => !r.deleted).map((r) => [r.kind, r.text.slice(0, 50)]))}; the session: ${JSON.stringify(await invoke("build_agent_status"))}`);
    expect(shape.some((x) => x.endsWith("*"))).toBe(true);
    // The rule rides beside the person's prompt too, under its heading.
    expect(text(person?.content)).toContain("Rules for this project:");
    expect(text(person?.content)).toContain(DEPLOY);
    console.log(`e2e: the reply holds the project's command: ${reply.text.includes(DEPLOY)}`);
    expect(reply.text).toContain(DEPLOY);
  });

  it("keeps a note made mid-session, and closing the project rewrites nothing", async function () {
    if (!haveHelper) this.skip();
    this.timeout(600_000);
    const [w0] = await writers();
    const LINT = `pnpm lint-${RUN}`;
    const saved = await mcp("remember_for_project", { note: `Lint with \`${LINT}\`.` }, w0);
    expect(saved.isError).toBe(false);
    await waitFor("the mid-session note never reached memory", 20_000, async () => (await keptFor(FOLDER)).some((i) => i.text.includes(LINT)));
    const before = (await memory(true)).revisions;
    const rowsBefore = await indexed(FOLDER);
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); });
    // No summary is written when a session ends: what it learned is kept
    // as items, each with an undo. The older project text stays as it was.
    await browser.pause(30_000);
    expect((await memory(true)).revisions).toBe(before);
    expect((await indexed(FOLDER)).length).toBe(rowsBefore.length);
    expect((await keptFor(FOLDER)).some((i) => i.text.includes(LINT))).toBe(true);
  });
});

// Last: these legs unload the models (they need none) and leave a big AI
// behind. With the big AI in place, the agent legs above went over the
// run's 8 GB cap; before it, they fit.
/** A finished live read answers callers for 15 s (conversation_cache::LIVE_REUSE). */
const REUSE_MS = 16_000;
const BIG = Number(process.env.YOAI_E2E_BIG_N ?? 1000);

describe(`projects at the size of a well-used AI (${BIG} conversations)`, () => {
  let w: Writer;
  const folder = `${FOLDER}-big`;

  before(async function () {
    this.timeout(1_800_000);
    mkdirSync(folder, { recursive: true });
    await waitForChat();
    w = (await writers())[0];
    // These legs need no model: free the chat and helper models' memory
    // (the run's 8 GB cap stopped a first attempt with both loaded).
    await invoke("stop_llama_server").catch(() => {});
    await invoke("stop_utility_server").catch(() => {});
    // Veebo had 1,071 conversations on 10-16; every save and read walked
    // them. Give one AI as many, the way the app writes them.
    const t0 = Date.now();
    const made = await seedConversations(w.key, w.name, BIG);
    timings[`seed: ${BIG} conversations`] = { ms: Date.now() - t0, budget: 1_800_000 };
    console.log(`e2e: seeded ${made} conversations on ${w.name} in ${Date.now() - t0} ms`);
  });

  after(() => {
    writeFileSync(resolve(SHOTS, "projects-timings.json"), JSON.stringify({ run: RUN, at: new Date().toISOString(), timings }, null, 2));
  });

  it("answers many reads of a big AI's list with one read", async function () {
    this.timeout(900_000);
    await browser.pause(REUSE_MS);
    const one = await timed("big list: one live read", 300_000, () =>
      invoke<unknown[]>("get_conversations", { agentKey: w.key, maxAgeSecs: null, caller: "e2e one" }),
    );
    expect(one.length).toBeGreaterThanOrEqual(BIG);
    await browser.pause(REUSE_MS);
    const single = timings["big list: one live read"].ms;
    // Shared: about one read plus handing the list back eight times. One
    // after another would be eight reads.
    const many = await timed("big list: eight at once", Math.max(3_000, single * 2.5), () =>
      Promise.all(Array.from({ length: 8 }, (_, i) => invoke<unknown[]>("get_conversations", { agentKey: w.key, maxAgeSecs: null, caller: `e2e burst ${i}` }))),
    );
    for (const m of many) expect(m.length).toBe(one.length);
  });

  it("saves the project text and keeps a project note in seconds on that AI", async function () {
    this.timeout(600_000);
    // The first save for a folder the index has never seen reads the list once.
    await timed("big: first save (one list read)", 120_000, () =>
      invoke("project_memory_save", { writerKey: w.key, writerLabel: w.name, folder, content: `- Deploys run with \`${DEPLOY}\`` }),
    );
    await timed("big: next save (index, no list read)", 5_000, () =>
      invoke("project_memory_save", { writerKey: w.key, writerLabel: w.name, folder, content: `- Deploys run with \`${DEPLOY}\`\n- second` }),
    );
    const note = await fetch("http://127.0.0.1:11435/mcp", {
      method: "POST",
      headers: { "content-type": "application/json", "x-project": folder, "x-agent-key": w.key, "x-agent-label": w.name },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "remember_for_project", arguments: { note: "Big-AI note." } } }),
    }).then((r) => r.json());
    expect(note?.result?.isError).toBe(false);
    await timed("big: agent note in memory", 10_000, () =>
      waitFor("the note never reached memory", 10_000, async () => (await keptFor(folder)).some((i) => i.text.includes("Big-AI note."))),
    );
    const fresh = await timed("big: read from the records", 10_000, () =>
      invoke<{ revisions: number }>("project_memory_get", { folder, fresh: true }),
    );
    expect(fresh.revisions).toBe(2);
    expect((await indexed(folder)).length).toBe(1);
  });
});
