// A sign-in the proxy no longer accepts ends cleanly: the refused refresh
// token is posted once and dropped, the app reads signed out, and the chat's
// "Sign in" button lands on a page that has a sign-in button.
//
// Before 2026-12-15 the refused token stayed in the store and every session
// read, models-list tick and chat posted it again; the app still read signed
// in, so the chat's Sign in button led to a page with nothing to press.
//
// Not covered here: the renewal through the Vault (the run has no Vault
// holding this app's connection), so this is the path where it cannot renew.
import { invoke, waitForChat, ask, shot, resetAiModels } from "../models/_helpers";
import { haveIdentity, setAiModel, signInAsTestIdentity, ONLINE_MODEL } from "./_online";

const authStore = (fn: string, args: unknown[] = []) =>
  browser.execute(async (f: string, a: unknown[]) => {
    const T = (window as any).__TAURI__;
    const store = await T.store.load(await T.core.invoke("profile_store_path", { name: "flowsta-auth.json" }));
    const out = await store[f](...a);
    if (f === "set") await store.save();
    return out ?? null;
  }, fn, args);

describe("a sign-in that has ended", () => {
  let ready = false;

  before(async function () {
    this.timeout(300_000);
    if (!haveIdentity()) return;
    await waitForChat();
    const session = await signInAsTestIdentity();
    expect(session.signed_in).toBe(true);
    const key = (await browser.execute(async () => {
      const T = (window as any).__TAURI__;
      const store = await T.store.load(await T.core.invoke("profile_store_path", { name: "ai-data.json" }));
      return (((await store.get("custom-ais")) || []) as { agentPubKey?: string }[]).find((a) => a.agentPubKey)?.agentPubKey ?? "";
    })) as string;
    await setAiModel(key, `online:${ONLINE_MODEL}`);
    await invoke("stop_llama_server").catch(() => {});
    await invoke("stop_utility_server").catch(() => {});
    await browser.url("tauri://localhost/chat/");
    await (await $('[data-testid="chat-input"]')).waitForDisplayed({ timeout: 60_000 });
    ready = true;
  });

  after(async () => {
    await resetAiModels();
  });

  it("is dropped at the first refusal and the chat guides to a working sign-in", async function () {
    if (!ready) this.skip();
    this.timeout(180_000);
    // The stored sign-in runs out: the access token is past its time and
    // the proxy will refuse the refresh token.
    await authStore("set", ["refresh_token", "ended.by.test"]);
    await authStore("set", ["expires_at", 0]);

    await ask("Reply with the single word: ok");
    const card = await $('//p[contains(., "Sign in to use online models")]');
    await card.waitForDisplayed({ timeout: 60_000, timeoutMsg: "the chat never offered a sign-in" });
    await shot("sign-in-ended-chat");

    // The refused token is gone, so nothing can post it again.
    expect(await authStore("get", ["refresh_token"])).toBe(null);
    expect(await authStore("get", ["access_token"])).toBe(null);
    const session = await invoke<{ signed_in: boolean }>("flowsta_session");
    expect(session.signed_in).toBe(false);
    expect(await invoke("flowsta_usage")).toBe(null);

    // The card's button lands where a person can sign in.
    const button = await $('//p[contains(., "Sign in to use online models")]/following-sibling::*[.//text()[contains(., "Sign in")] or contains(., "Sign in")][last()]');
    await button.click();
    await browser.waitUntil(async () => (await browser.getUrl()).includes("/online-models"), { timeout: 20_000, timeoutMsg: "Sign in did not open the online models page" });
    // Which guide depends on the Vault: open, it offers the sign-in button;
    // closed (this run has none), it offers to open the Vault first.
    const guide = await $('//*[contains(text(), "Sign in to turn on online models") or contains(text(), "Open Flowsta Vault to sign in")]');
    await guide.waitForDisplayed({ timeout: 30_000, timeoutMsg: "the online models page shows no sign-in guide" });
    const way = await $('//button[@aria-label="Sign in with Flowsta" or contains(., "Open Flowsta Vault")]');
    expect(await way.isDisplayed()).toBe(true);
    await shot("sign-in-ended-online-models");
  });
});
