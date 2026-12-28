// Two things from a real project run that went wrong on a Google model
// (12-14), seen again here on screen:
//
// 1. A PDF read in a project. The helper's read gives a scanned PDF back as
//    page pictures inside a tool reply, which Google's endpoint refused, so
//    the conversation could never recover. The proxy now sends such
//    pictures on in a form every provider takes: the AI answers from the
//    PDF.
// 2. A request the provider refuses stops at once. The helper used to try
//    15 times, then 15 more ("Retrying (4/15) - The model's provider
//    refused the request"). The app passes on that the refusal is final,
//    and the turn ends with what to do.
//
// Runs with `node e2e/run.mjs online --spec <this file>`: the staging
// proxy, the e2e test identity, a project made for the run, an AI set to
// Gemini 4 Neon. The PDF is the made-up scanned letter of
// e2e/fixtures/reader (it holds the figures 186.50 and 40.00).
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { resolve } from "node:path";
import { invoke, waitForChat, ask, lastReply, resetAiModels, shot } from "../models/_helpers";
import { APP_LOG, PROFILE, haveIdentity, setAiModel, signInAsTestIdentity } from "./_online";

const HELPER = resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const FOLDER = resolve(PROFILE, `pdf-project-${Date.now().toString(36)}`);
const MODEL = process.env.YOAI_E2E_PDF_MODEL ?? "gemini-4-neon";
const LETTER = resolve(import.meta.dirname ?? ".", "../../fixtures/reader/1-letter.pdf");

const logSince = (from: number) =>
  readFileSync(APP_LOG, "utf8").split("\n").filter((line) => {
    const m = /^\[(\d{4}-\d\d-\d\d)\]\[(\d\d:\d\d:\d\d)\]/.exec(line);
    return !!m && Date.parse(`${m[1]}T${m[2]}Z`) >= from - 1000;
  });

describe("a project on a Google model", () => {
  let ready = false;

  before(async function () {
    this.timeout(300_000);
    if (!haveIdentity() || !existsSync(HELPER)) {
      console.log(`e2e: skipping - identity ${haveIdentity()}, Build helper ${existsSync(HELPER)}`);
      return;
    }
    await waitForChat();
    const session = await signInAsTestIdentity();
    expect(session.tier).toBe("pro");
    const key = (await browser.execute(async () => {
      const T = (window as any).__TAURI__;
      const store = await T.store.load(await T.core.invoke("profile_store_path", { name: "ai-data.json" }));
      return ((((await store.get("custom-ais")) || []) as { agentPubKey?: string }[]).find((x) => x.agentPubKey)?.agentPubKey ?? "") as string;
    })) as string;
    await setAiModel(key, `online:${MODEL}`);
    mkdirSync(FOLDER, { recursive: true });
    writeFileSync(resolve(FOLDER, "README.md"), "# A made-up project\n\nThe letter is in letter.pdf.\n");
    copyFileSync(LETTER, resolve(FOLDER, "letter.pdf"));
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
    await browser.url("tauri://localhost/chat/");
    await (await $('[data-testid="chat-input"]')).waitForDisplayed({ timeout: 60_000 });
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(async () => {
      const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
      return s.running && !!s.sessionId;
    }, { timeout: 120_000, interval: 1_000, timeoutMsg: "the agent session never came up" });
    await invoke("set_agent_permission_mode", { mode: "all" }).catch(() => {});
    ready = true;
  });

  after(async () => {
    await invoke("e2e_set_online_failure", { mode: null }).catch(() => {});
    if (!ready) return;
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await resetAiModels();
  });

  it("answers from a scanned PDF it read in the project", async function () {
    if (!ready) this.skip();
    this.timeout(600_000);
    const from = Date.now();
    await ask("Read the file letter.pdf in this project. It is a scanned letter. Reply with only the two money amounts that appear in it.");
    const retried: string[] = [];
    await browser.waitUntil(async () => {
      const t = await browser.execute(() => /Retrying \(\d+\/\d+\)[^\n]*/.exec(document.body.innerText)?.[0] ?? "");
      if (t && !retried.includes(t)) retried.push(t);
      return (await lastReply())?.state === "done";
    }, { timeout: 480_000, interval: 2000, timeoutMsg: "the turn never ended" });
    const said = (await lastReply())?.text ?? "";
    const refusals = logSince(from).filter((l) => /provider_rejected|refused the request/.test(l)).length;
    console.log(`e2e: pdf | retried: ${JSON.stringify(retried)} | refusals in the log: ${refusals} | the reply ends: ${JSON.stringify(said.replace(/\s+/g, " ").slice(-160))}`);
    await shot("project-pdf-read");
    expect(retried).toEqual([]);
    expect(refusals).toBe(0);
    expect(said).toContain("186.50");
    expect(said).toContain("40.00");
  });

  it("stops at once when the provider refuses the request", async function () {
    if (!ready) this.skip();
    this.timeout(300_000);
    await invoke("e2e_set_online_failure", { mode: `rejected@${MODEL}` });
    const from = Date.now();
    await ask("Reply with the single word ready.");
    const retried: string[] = [];
    await browser.waitUntil(async () => {
      const t = await browser.execute(() => /Retrying \(\d+\/\d+\)[^\n]*/.exec(document.body.innerText)?.[0] ?? "");
      if (t && !retried.includes(t)) retried.push(t);
      return (await lastReply())?.state === "done";
    }, { timeout: 60_000, interval: 500, timeoutMsg: "a refused request did not end the turn within a minute" });
    const secs = Math.round((Date.now() - from) / 1000);
    await invoke("e2e_set_online_failure", { mode: null });
    const tries = logSince(from).filter((l) => /\[inference\].*(502|provider_rejected|refused)/.test(l)).length;
    const page = await browser.execute(() => ((Array.from(document.querySelectorAll('[data-testid="chat-message"][data-role="assistant"]')).pop() as HTMLElement | undefined)?.innerText ?? "").replace(/\s+/g, " ").trim());
    console.log(`e2e: refusal | ended in ${secs} s | retried: ${JSON.stringify(retried)} | refused calls in the log: ${tries} | the turn reads: ${JSON.stringify(page.slice(0, 300))}`);
    await shot("project-refused-stops");
    expect(retried).toEqual([]);
    expect(page).toContain("The model's provider refused this request. Try rephrasing it, or pick another model.");
    expect(page).not.toContain("502");
  });
});
