// The row under the composer while a project is open: a ring that shows
// how full the session's context is, what the AI may do without asking,
// and how much of its work to show. It is there only inside a project's
// conversation, never on the start page; the ring fills from the project
// program's own count; the choices are the ones in the header's project
// menu; and the end of the conversation stays in view when Simple and
// Detailed are switched. Needs the Build helper on this machine (skipped
// otherwise) and a model.
import { homedir } from "node:os";
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, waitForChat, ask, lastReply, resetAiModels, waitForReplyDone } from "./_helpers";

const RUN = Date.now().toString(36);
const FOLDER = resolve(import.meta.dirname ?? ".", `../../profile/project-controls-${RUN}`);
const HELPER = process.env.YOAI_E2E_HELPER || resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");

type Context = { used: number; total: number; percent: number; compacts_at: number; compactions: number };
const ROW = '[data-testid="project-controls"]';
const ring = () =>
  browser.execute(() => {
    const r = document.querySelector('[data-testid="context-ring"]') as HTMLElement | null;
    return r ? { level: r.dataset.level ?? "", percent: r.dataset.percent ?? "", text: r.innerText.trim() } : null;
  });
const press = (testid: string) =>
  browser.execute((id: string) => (document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null)?.click(), testid);
/** Where the end of the last reply's own content is, above the bottom of the list. */
const endAbove = () =>
  browser.execute(() => {
    const list = document.querySelector("[data-chat-list]") as HTMLElement | null;
    const all = document.querySelectorAll('[data-testid="chat-message"]');
    const end = (all[all.length - 1] as HTMLElement | undefined)?.querySelector("[data-reply-end]") as HTMLElement | null;
    return list && end ? Math.round(list.getBoundingClientRect().bottom - end.getBoundingClientRect().bottom) : null;
  });
/** A small model may ask to run something: declined, as a person who wants the answer would. */
const untilDone = async (timeout: number) => {
  await browser.waitUntil(async () => {
    const deny = await $('[data-testid="permission-deny"]');
    if (await deny.isExisting().catch(() => false)) await deny.click().catch(() => {});
    return (await lastReply())?.state === "done";
  }, { timeout, interval: 1500, timeoutMsg: "the project turn never finished" });
};

describe("the controls under a project's composer", () => {
  let haveHelper = false;

  before(async function () {
    this.timeout(900_000);
    await waitForChat();
    haveHelper = await invoke<boolean>("path_is_file", { path: HELPER }).catch(() => false);
    if (!haveHelper) return;
    mkdirSync(FOLDER, { recursive: true });
    writeFileSync(resolve(FOLDER, "README.md"), "# A made-up project\n\nThe ferry leaves the harbor at dawn.\n");
    await browser.execute((p: string) => {
      localStorage.setItem("build-binary-path", p);
      localStorage.removeItem("project-auto-compact");
    }, HELPER);
    // The agent serves on the AI's own model when the AI is pinned to a file.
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
    await browser.execute(() => {
      localStorage.removeItem("build-binary-path");
      localStorage.removeItem("project-auto-compact");
    }).catch(() => {});
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await resetAiModels();
  });

  it("is not on the start page, also with a project open", async function () {
    if (!haveHelper) this.skip();
    this.timeout(300_000);
    expect(await (await $(ROW)).isExisting()).toBe(false);
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(async () => {
      const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
      return s.running && !!s.sessionId;
    }, { timeout: 120_000, timeoutMsg: "the project session never came up" });
    await (await $('[data-testid="project-pill"]')).waitForDisplayed({ timeout: 30_000 });
    // The project is open and nothing has been asked: still the start page.
    expect(await (await $(ROW)).isExisting()).toBe(false);
    // The project program itself says how full its context is.
    const c = await invoke<Context | null>("agent_context_info");
    console.log(`e2e: project controls | the session's context before any turn: ${JSON.stringify(c)}`);
    expect(c).not.toBeNull();
    expect(c!.total).toBeGreaterThan(0);
    expect(c!.compacts_at).toBe(85);
  });

  it("shows under the composer once the project's conversation is on the page, the ring filled from the session's count", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_200_000);
    await invoke("stop_utility_server").catch(() => {});
    await ask("Without using any tools, reply with the one word: ready");
    await (await $(ROW)).waitForDisplayed({ timeout: 60_000, timeoutMsg: "the controls never showed under the composer" });
    // Under the composer: below the box the person types in.
    const below = await browser.execute((row: string) => {
      const r = (document.querySelector(row) as HTMLElement).getBoundingClientRect();
      const input = (document.querySelector('[data-testid="chat-input"]') as HTMLElement).getBoundingClientRect();
      return { rowTop: Math.round(r.top), inputBottom: Math.round(input.bottom), height: Math.round(r.height) };
    }, ROW);
    console.log(`e2e: project controls | the row: ${JSON.stringify(below)}`);
    expect(below.rowTop).toBeGreaterThanOrEqual(below.inputBottom - 2);
    expect(below.height).toBeLessThan(48);
    // While it works, "is working" is said once: in the reply's action
    // bar, not again at the top of the working area.
    const working = await browser.execute(() => {
      const all = document.querySelectorAll('[data-testid="chat-message"]');
      const last = all[all.length - 1] as HTMLElement | undefined;
      return last && last.dataset.state !== "done" ? (last.innerText.match(/is working/g) ?? []).length : null;
    });
    console.log(`e2e: project controls | "is working" on the reply while it works: ${working}`);
    if (working !== null) expect(working).toBeLessThanOrEqual(1);
    // The mark beside it is the app's own: a dot and its rings, no bigger
    // than the one it took the place of.
    const mark = await browser.execute(() => {
      // Two are drawn, one for a narrow window and one for a wide one: the
      // one on the page is the one with a size.
      const m = ([...document.querySelectorAll('[data-testid="thinking-mark"]')] as SVGElement[]).find((x) => x.getBoundingClientRect().width > 0);
      if (!m) return null;
      const box = m.getBoundingClientRect();
      return { kind: m.dataset.kind ?? "", width: Math.round(box.width), height: Math.round(box.height), circles: m.querySelectorAll("circle").length };
    });
    console.log(`e2e: project controls | the mark beside the status: ${JSON.stringify(mark)}`);
    if (working !== null) {
      expect(mark).not.toBeNull();
      expect(["thinking", "writing", "loading"]).toContain(mark!.kind);
      expect(mark!.circles).toBe(3);
      expect(mark!.width).toBeGreaterThanOrEqual(14);
      expect(mark!.width).toBeLessThanOrEqual(18);
      expect(mark!.height).toBe(mark!.width);
    }
    await untilDone(900_000);
    // Finished: what the work came to is in the action bar, on the left.
    const summary = await $('[data-testid="turn-summary"]');
    await summary.waitForDisplayed({ timeout: 30_000, timeoutMsg: "the action bar never showed what the turn came to" });
    const came = (await summary.getText()).replace(/\s+/g, " ").trim();
    console.log(`e2e: project controls | the action bar reads: ${came}`);
    expect(came).toMatch(/^(No steps|Answered from its documents|\d+ step|.+)( · .+)?/);
    expect(came).toMatch(/tokens|step|No steps|Answered/);
    const c = await invoke<Context | null>("agent_context_info");
    expect(c).not.toBeNull();
    expect(c!.used).toBeGreaterThan(0);
    await browser.waitUntil(async () => (await ring())?.percent === String(c!.percent), { timeout: 30_000, timeoutMsg: `the ring never showed ${c!.percent}%: ${JSON.stringify(await ring())}` });
    const shown = await ring();
    console.log(`e2e: project controls | after one turn: ${JSON.stringify(c)}; the ring: ${JSON.stringify(shown)}`);
    expect(shown!.text).toContain(`${c!.percent}%`);
    expect(shown!.level).toBe(c!.percent >= 90 ? "full" : c!.percent >= 75 ? "close" : "room");
    // The header's project menu no longer needs opening for the view: the
    // working box carries no Simple and Detailed switch of its own.
    expect(await browser.execute(() => document.querySelectorAll('[aria-label="How much to show"]').length)).toBe(1);
  });

  it("opens the context's panel: how full, when it compacts, the choice and Compact now", async function () {
    if (!haveHelper) this.skip();
    this.timeout(300_000);
    await press("context-ring");
    const panel = await $('[data-testid="context-panel"]');
    await panel.waitForDisplayed({ timeout: 10_000 });
    const said = (await panel.getText()).replace(/\s+/g, " ").trim();
    console.log(`e2e: project controls | the panel reads: ${said}`);
    expect(said).toMatch(/Context \d+% full: [\d,]+ of [\d,]+ tokens/);
    expect(said).toContain("Compacts by itself at 85%");
    expect(said).toContain("Compact now");
    // Turned off: kept for the next time the project is opened, and said so.
    await press("context-auto");
    await browser.waitUntil(async () => (await browser.execute(() => localStorage.getItem("project-auto-compact"))) === "off", { timeout: 10_000 });
    const off = (await panel.getText()).replace(/\s+/g, " ").trim();
    expect(off).toContain("It is not compacted by itself");
    expect(off).toContain("the next time this project is opened");
    await press("context-auto");
    await browser.waitUntil(async () => (await browser.execute(() => localStorage.getItem("project-auto-compact"))) === null, { timeout: 10_000 });
    // Anywhere else on the page closes it.
    await browser.execute(() => (document.querySelector('[data-testid="project-controls"] > button[aria-label="Close"]') as HTMLElement | null)?.click());
    await panel.waitForExist({ reverse: true, timeout: 10_000 });
  });

  it("changes the permissions from under the composer, the same ones as the header's", async function () {
    if (!haveHelper) this.skip();
    this.timeout(300_000);
    const mode = () => browser.execute(() => (document.querySelector('[data-testid="project-permissions"]') as HTMLElement | null)?.dataset.mode ?? "");
    expect(await mode()).toBe("ask");
    await press("project-permissions");
    await (await $('[data-testid="project-permissions-panel"]')).waitForDisplayed({ timeout: 10_000 });
    await press("project-permission-auto");
    await browser.waitUntil(async () => (await mode()) === "auto", { timeout: 20_000, timeoutMsg: "the choice did not change" });
    expect((await (await $('[data-testid="project-permissions-panel"]')).getText())).toContain("Ordinary work in this folder runs without asking");
    // The header shows the same choice.
    await browser.waitUntil(async () => ((await (await $('[data-testid="project-pill"]')).getText()) || "").toLowerCase().includes("auto"), { timeout: 20_000, timeoutMsg: "the header did not show Auto" });
    await press("project-permission-ask");
    await browser.waitUntil(async () => (await mode()) === "ask", { timeout: 20_000 });
    await browser.execute(() => (document.querySelector('[data-testid="project-controls"] > button[aria-label="Close"]') as HTMLElement | null)?.click());
  });

  it("switches Simple and Detailed with the end of the conversation kept in view", async function () {
    if (!haveHelper) this.skip();
    this.timeout(300_000);
    const pressed = (id: string) => browser.execute((t: string) => (document.querySelector(`[data-testid="${t}"]`) as HTMLElement | null)?.getAttribute("aria-pressed"), id);
    for (const [to, other] of [["simple", "detailed"], ["detailed", "simple"], ["simple", "detailed"]] as const) {
      await press(`project-view-${to}`);
      await browser.waitUntil(async () => (await pressed(`project-view-${to}`)) === "true", { timeout: 10_000, timeoutMsg: `${to} was not chosen` });
      expect(await pressed(`project-view-${other}`)).toBe("false");
      expect(await browser.execute(() => localStorage.getItem("agent-view-project"))).toBe(to);
      await browser.pause(1200);
      const above = await endAbove();
      console.log(`e2e: project controls | ${to}: the end of the reply is ${above} px above the bottom`);
      // In view: not below the bottom of the list.
      expect(above).not.toBeNull();
      expect(above as number).toBeGreaterThanOrEqual(0);
    }
    await press("project-view-detailed");
  });

  it("draws a new turn as Simple from its first paint when Simple is the choice, never Detailed for a moment", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_200_000);
    await press("project-view-simple");
    await browser.waitUntil(async () => (await browser.execute(() => localStorage.getItem("agent-view-project"))) === "simple", { timeout: 10_000, timeoutMsg: "Simple was not chosen" });
    await browser.pause(800);
    // Every change to the page is read before it is painted: a box that is
    // Detailed at any moment is counted, however briefly.
    await browser.execute(() => {
      const w = window as any;
      w.__viewSeen = { simple: 0, detailed: 0 };
      w.__viewWatch = new MutationObserver(() => {
        w.__viewSeen.simple += document.querySelectorAll('[data-agent-view="simple"]').length;
        w.__viewSeen.detailed += document.querySelectorAll('[data-agent-view="detailed"]').length;
      });
      w.__viewWatch.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-agent-view"] });
    });
    const boxesBefore = await browser.execute(() => document.querySelectorAll("[data-agent-view]").length);
    await ask("Without using any tools, reply with the one word: steady");
    await browser.waitUntil(async () => (await browser.execute(() => document.querySelectorAll("[data-agent-view]").length)) > boxesBefore, { timeout: 600_000, timeoutMsg: "the new turn's box never showed" });
    await waitForReplyDone();
    await browser.pause(1500);
    const seen = await browser.execute(() => {
      const w = window as any;
      w.__viewWatch.disconnect();
      return w.__viewSeen as { simple: number; detailed: number };
    });
    console.log(`e2e: project controls | boxes seen while the turn was drawn: ${JSON.stringify(seen)}`);
    expect(seen.simple).toBeGreaterThan(0);
    expect(seen.detailed).toBe(0);
    await press("project-view-detailed");
  });

  it("compacts now when asked, as a turn of its own", async function () {
    if (!haveHelper) this.skip();
    this.timeout(1_500_000);
    const before = await invoke<Context | null>("agent_context_info");
    const messages = await browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length);
    await press("context-ring");
    await (await $('[data-testid="context-panel"]')).waitForDisplayed({ timeout: 10_000 });
    await press("context-compact-now");
    await browser.waitUntil(async () => (await browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length)) > messages, { timeout: 60_000, timeoutMsg: "asking for a compact started nothing" });
    await untilDone(1_200_000);
    await browser.pause(2000);
    const after = await invoke<Context | null>("agent_context_info");
    const reply = await lastReply();
    console.log(`e2e: project controls | compact now | before ${JSON.stringify(before)} | after ${JSON.stringify(after)} | the reply: ${JSON.stringify((reply?.text ?? "").slice(0, 200))}`);
    expect(after).not.toBeNull();
    // The session counts it as a compaction.
    expect(after!.compactions).toBe((before?.compactions ?? 0) + 1);
  });
});
