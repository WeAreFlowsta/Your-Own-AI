// A sign-in that ran out is renewed through the Vault, with nothing to
// click. The app is linked to a test Vault that is open on the same
// identity (e2e/locked-live.sh sets that up); it signs in through the
// Vault, then its stored sign-in is made to run out: the access token past
// its time, the refresh token one the proxy refuses. The next call that
// needs the sign-in gets a fresh one from the Vault and the app stays
// signed in. (With no Vault to ask, the device signs out:
// online/sign-in-ended.e2e.ts.)
//
//   LOCKED_SPEC=e2e/specs/locked/renew.e2e.ts LOCKED_LOGS=~/.cache/yoai-renew-live e2e/locked-live.sh
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { invoke, invokeLong, waitForChat } from "../models/_helpers";

const PROFILE = process.env.YOAI_E2E_HOME ?? resolve(import.meta.dirname ?? ".", "../../profile");
const LOG = resolve(PROFILE, ".local/share/com.solar.yourowai/logs/Your Own AI.log");
type Session = { signed_in: boolean; agent_pub_key: string | null };

const authStore = (fn: string, args: unknown[] = []) =>
  browser.execute(async (f: string, a: unknown[]) => {
    const T = (window as any).__TAURI__;
    const store = await T.store.load(await T.core.invoke("profile_store_path", { name: "flowsta-auth.json" }));
    const out = await store[f](...a);
    if (f === "set") await store.save();
    return out ?? null;
  }, fn, args);

describe("a sign-in that ran out, with the Vault open", () => {
  it("is renewed through the Vault and the app stays signed in", async function () {
    this.timeout(600_000);
    await waitForChat();
    const first = await invokeLong<Session>("flowsta_sign_in", {}, 180_000);
    console.log(`e2e: renew | signed in through the Vault: ${first.signed_in}`);
    expect(first.signed_in).toBe(true);
    const before = (await authStore("get", ["refresh_token"])) as string;
    expect(typeof before).toBe("string");

    await authStore("set", ["refresh_token", "ended.by.test"]);
    await authStore("set", ["expires_at", 0]);
    // The plan's usage is one of the calls that need the sign-in (the
    // models list is public, and the app's own session read comes on its
    // own timer: neither is waited for).
    const usage = await invokeLong("flowsta_usage", {}, 180_000).then(() => "answered", (e) => `said: ${String(e).slice(0, 120)}`);
    console.log(`e2e: renew | the usage call ${usage}`);
    let after = "";
    await browser.waitUntil(async () => {
      after = ((await authStore("get", ["refresh_token"])) as string | null) ?? "";
      return !!after && after !== "ended.by.test";
    }, { timeout: 120_000, interval: 2_000, timeoutMsg: "no fresh sign-in arrived" });
    const session = await invoke<Session>("flowsta_session");
    const log = readFileSync(LOG, "utf8");
    const renewed = log.includes("[flowsta] sign-in ran out - renewing through the Vault");
    const signedOut = /sign-in refresh refused \([^)]*\) - signing this device out/.test(log);
    console.log(`e2e: renew | renewed through the Vault: ${renewed} | signed out: ${signedOut} | signed in after: ${session.signed_in} | a new refresh token: ${after !== before}`);
    expect(renewed).toBe(true);
    expect(signedOut).toBe(false);
    expect(session.signed_in).toBe(true);
    expect(session.agent_pub_key).toBe(first.agent_pub_key);
    expect(Number(await authStore("get", ["expires_at"]))).toBeGreaterThan(Date.now() / 1000);
  });
});
