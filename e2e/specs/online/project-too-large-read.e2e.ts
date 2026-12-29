// A read the tool turns away for size is not a failed step. The helper's
// read tool answers "exceeds maximum allowed tokens" and tells the AI how
// much fits; the AI reads a part and carries on. The step's row says "too
// large to read at once" in muted text: no red "Failed", no "Try again"
// (found in a real run 12-15, where 3 of 48 steps showed as failures).
//
// A real project turn on an online model (staging), asked to read a large
// file in one call. A model that reads it in parts from the start gives
// nothing to look at: the check is then skipped and says so.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { resolve } from "node:path";
import { invoke, waitForChat, ask, lastReply, resetAiModels, shot } from "../models/_helpers";
import { PROFILE, haveIdentity, setAiModel, setRoutingPrefs, signInAsTestIdentity } from "./_online";

const HELPER = resolve(homedir(), ".local/share/com.solar.yourowai/build/your-own-ai-build");
const FOLDER = resolve(PROFILE, `large-read-project-${Date.now().toString(36)}`);
const LAST = "zephyrstone";

describe("a read too large for one call", () => {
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
    await setAiModel(key, "auto:online-offline");
    await setRoutingPrefs({ routingOnlineAgent: "online:gpt-6-luna", routingOnlineShare: "frontier", routingProjectThrifty: "0" });
    mkdirSync(FOLDER, { recursive: true });
    // About 1.6 MB of long lines, each different, the word asked for last.
    // The lines are long on purpose: a read gives up to 1,000 lines, and
    // it is the size of those lines that the tool turns away.
    const lines: string[] = [];
    for (let i = 0; i < 2_400; i++) {
      const parts: string[] = [];
      for (let j = 0; j < 10; j++) parts.push(`shelf ${(i + j) % 97} held ${((i + j) * 7919) % 1000} units on day ${(i * 3 + j) % 365} of the year`);
      lines.push(`Entry ${i}: ${parts.join("; ")}.`);
    }
    // One line, as a minified data file is: a read of it cannot be cut
    // down by lines.
    const whole = lines.join(" | ");
    lines.length = 0;
    lines.push(whole);
    lines.push(`The closing word of this ledger is ${LAST}.`);
    writeFileSync(resolve(FOLDER, "ledger.txt"), lines.join("\n") + "\n");
    await browser.execute((p: string) => localStorage.setItem("build-binary-path", p), HELPER);
    await browser.url("tauri://localhost/chat/");
    await (await $('[data-testid="chat-input"]')).waitForDisplayed({ timeout: 60_000 });
    ready = true;
  });

  after(async () => {
    if (!ready) return;
    await browser.execute(async () => { await (window as any).__yoaiCloseFolder?.(); }).catch(() => {});
    await invoke("stop_build_agent").catch(() => {});
    await browser.execute(() => localStorage.removeItem("build-binary-path")).catch(() => {});
    await setRoutingPrefs({ routingOnlineAgent: null, routingOnlineShare: null, routingProjectThrifty: null });
    await resetAiModels();
  });

  it("shows as too large to read at once, never as a failed step", async function () {
    if (!ready) this.skip();
    this.timeout(600_000);
    await browser.waitUntil(async () => browser.execute(() => typeof (window as any).__yoaiOpenFolder === "function"), { timeout: 30_000 });
    await browser.execute((p: string) => (window as any).__yoaiOpenFolder(p), FOLDER);
    await browser.waitUntil(async () => {
      const s = await invoke<{ running: boolean; sessionId: string | null }>("build_agent_status");
      return s.running && !!s.sessionId;
    }, { timeout: 120_000, interval: 1_000, timeoutMsg: "the agent session never came up" });
    await invoke("set_agent_permission_mode", { mode: "all" }).catch(() => {});
    await ask("Read the whole file ledger.txt with one read call first, with no offset and no limit. If that is turned away, read the end of the file. Then reply with only the closing word of the ledger.");
    await browser.waitUntil(async () => (await lastReply())?.state === "done", { timeout: 480_000, interval: 3000, timeoutMsg: "the turn never ended" });
    await browser.pause(1500);
    const seen = await browser.execute(() => ({
      tooLarge: document.querySelectorAll('[data-testid="step-too-large"]').length,
      failedRows: Array.from(document.querySelectorAll<HTMLElement>(".text-red-500")).map((e) => e.innerText.trim()).filter((t) => /^Failed/.test(t)).length,
      tryAgain: Array.from(document.querySelectorAll("button")).filter((b) => /^Try again$/i.test((b.textContent ?? "").trim())).length,
    }));
    const said = ((await lastReply())?.text ?? "").toLowerCase();
    console.log(`e2e: large read | ${JSON.stringify(seen)} | the reply: ${JSON.stringify(said.slice(0, 120))}`);
    await shot("project-too-large-read");
    if (seen.tooLarge === 0) {
      console.log("e2e: large read | the model read the file in parts from the start: nothing was turned away, nothing to check");
      this.skip();
    }
    expect(seen.failedRows).toBe(0);
    expect(seen.tryAgain).toBe(0);
    expect(said).toContain(LAST);
  });
});
