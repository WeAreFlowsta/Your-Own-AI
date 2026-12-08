// One identity on two devices, live (the design notes §5.4):
// device A renames an AI and backs up; its Vault copies the manifest to
// the identity's second Vault; device B signs in fresh there and shows the
// renamed AI with its own agent. Phase c: BOTH devices online at once (A
// unattended on the default ports, B driven on shifted ports - YOAI_PORT_OFFSET)
// on the staging rendezvous: A's conversation, a read-only copy in phase b,
// ARRIVES in B's own records and the composer opens. Three launches, one
// phase each (DEVICES_PHASE), each against its own TEST Vault
// (YOAI_VAULT_PORT) - never the installed one. Run: e2e/devices-live.sh
import { shot, waitForChat, invoke, ask, waitForReplyDone, lastReply } from "../models/_helpers";

const MESSAGE = "Devices test: name one colour and nothing else.";
const MESSAGE_C = "Devices test two: name one animal and nothing else.";

const PHASE = process.env.DEVICES_PHASE ?? "";
const NAME = process.env.DEVICES_NAME ?? "Synced AI";
const RULE = `Always answer in one short sentence (devices ${process.env.DEVICES_NAME ?? ""})`.trim();
const AI_NOTE = `The office opens at nine (devices ${process.env.DEVICES_NAME ?? ""})`.trim();

/** This device's AI list from its store: name, agent, founding key. */
async function aiList() {
  return browser.execute(async (path: string) => {
    const t = (window as any).__TAURI__.core;
    const rid = await t.invoke("plugin:store|load", { path, autoSave: false });
    const got = await t.invoke("plugin:store|get", { rid, key: "custom-ais" });
    const list = Array.isArray(got) ? got[0] : got;
    return (Array.isArray(list) ? list : []).map((a: any) => ({ name: a.name, agent: a.agentPubKey ?? "", founding: a.foundingKey ?? a.agentPubKey ?? "" }));
  }, await invoke<string>("profile_store_path", { name: "ai-data.json" })) as Promise<{ name: string; agent: string; founding: string }[]>;
}

const WORK_NAMES = ["Assistant", "Coder", "Analyst"];

/** As the wizard's Work set does to a fresh install's three starters: new
 *  names, one personality, an edit stamped now. Only while they are still
 *  this device's own untouched starters (their keys settled, nothing taken
 *  from another device yet); returns the names written, or why not. */
async function setWorkNamesOnFreshStarters(): Promise<string[] | string> {
  const path = await invoke<string>("profile_store_path", { name: "ai-data.json" });
  for (let i = 0; i < 40; i++) {
    const out = await browser.execute(async (p: string, names: string[]) => {
      const t = (window as any).__TAURI__;
      const store = await t.store.load(p);
      const ais = ((await store.get("custom-ais")) || []) as any[];
      const starters = ais.filter((a) => a.seedSlot).sort((a, b) => a.seedSlot - b.seedSlot);
      if (starters.length !== 3) return "waiting: three starters";
      if (starters.some((a) => !a.agentPubKey || a.id !== a.agentPubKey)) return "waiting: their keys";
      if (starters.some((a) => a.foundingKey && a.foundingKey !== a.agentPubKey)) return "too late: already the identity's AIs";
      starters.forEach((a, n) => {
        a.name = names[n];
        a.baseArchetypeId = "reeves";
        a.updatedAt = Date.now();
      });
      await store.set("custom-ais", ais);
      await store.save();
      return starters.map((a) => a.name);
    }, path, WORK_NAMES);
    if (Array.isArray(out) || out.startsWith("too late")) return out;
    await new Promise((r) => setTimeout(r, 1_000));
  }
  return "the starters never settled";
}

// One memory on both devices: A keeps a thing and says it is right; B has
// it, Recently on B says the change was made on another device, and B's
// undo of it reaches A.
const KEPT = `The bakery's flour comes on Tuesdays (devices ${process.env.DEVICES_NAME ?? ""})`.trim();
type ItemSeen = { id: string; text: string; item: { state: string; confirmed?: { how: string } | null } };
const keptItem = async () => ((await invoke<ItemSeen[]>("memory_items").catch(() => [])) as ItemSeen[]).find((i) => i.text === KEPT);

/** A run where one device is on a release from before memory items
 *  existed (DEVICES_NO_MEMORY=1, set by the scripts that drive an earlier
 *  release): the steps about one memory on both devices are passed over. */
const NO_MEMORY = process.env.DEVICES_NO_MEMORY === "1";

async function keepAndConfirm(): Promise<void> {
  if (NO_MEMORY) return console.log("e2e: memory steps passed over: a device here is on a release without memory items");
  await browser.waitUntil(async () => invoke<unknown[]>("memory_items").then(() => true, () => false), { timeout: 600_000, interval: 5_000, timeoutMsg: "memory did not answer within ten minutes" });
  const kept = await invoke<{ item: ItemSeen }>("memory_keep", {
    input: { text: KEPT, itemType: "detail", ptr: { c: 1_700_000_100_000_000, s: 1, t: 1_700_000_100_000_000, a: 0, b: 0 }, asOf: 1_700_000_100_000, kind: "exchange", why: "pressed" },
  });
  await invoke("memory_item_change", { id: kept.item.id, edit: { do: "confirm" } });
}

/** On B: the item A kept is here and still confirmed; Recently says where
 *  the changes were made; Undo, pressed here, takes the confirmation back. */
async function memoryFromTheOtherDevice(): Promise<void> {
  if (NO_MEMORY) return;
  await browser.waitUntil(async () => !!(await keptItem()), { timeout: 300_000, interval: 5_000, timeoutMsg: "what A kept never showed on B" });
  expect((await keptItem())!.item.confirmed?.how).toBe("pressed");
  await browser.waitUntil(async () => (await invoke<{ device?: string | null }[]>("memory_changes")).some((c) => !!c.device), { timeout: 120_000, interval: 5_000, timeoutMsg: "B's list of changes never held one made on A" });
  await browser.url("tauri://localhost/your-memory/#recently");
  await browser.waitUntil(async () => (await $$('[data-testid="recently-row"][data-what="confirmed"]')).length > 0, { timeout: 60_000, timeoutMsg: "Recently on B did not list A's confirmation" });
  const row = await $('[data-testid="recently-row"][data-what="confirmed"]');
  const said = (await row.getText()).split(/\s+/).join(" ");
  console.log(`e2e: Recently on B: ${said}`);
  expect(said).toContain("on another of your devices");
  // No board names which device tidies.
  expect((await bodyText()).toLowerCase()).not.toMatch(/tidies memory|this computer does not/);
  await shot("devices-b-recently");
  await (await row.$('[data-testid="recently-undo"]')).click();
  await browser.waitUntil(async () => (await keptItem())?.item.confirmed?.how !== "pressed", { timeout: 60_000, timeoutMsg: "Undo on B did not take A's confirmation back" });
  console.log("e2e: B undid the confirmation made on A");
}

/** On A, with B online: B's undo arrives. */
async function undoArrivesBack(): Promise<void> {
  if (NO_MEMORY) return;
  const started = Date.now();
  await browser.waitUntil(async () => {
    await invoke("list_memory_rows", { agentKey: null, scope: "memory" }).catch(() => undefined);
    const item = await keptItem();
    return !!item && item.item.confirmed?.how !== "pressed";
  }, { timeout: 360_000, interval: 10_000, timeoutMsg: "B's undo never reached A (the item is still confirmed after 6 min)" });
  console.log(`e2e: B's undo on A after ${Math.round((Date.now() - started) / 1000)} s`);
}

const escrow = () => invoke<{ state: string }>("vault_escrow_sync");
const bodyText = () => browser.execute(() => document.body.innerText);

async function yourAis() {
  await browser.url("tauri://localhost/your-ais/");
  await browser.waitUntil(async () => (await $$('button[title^="Edit AI"]')).length > 0, { timeout: 60_000, timeoutMsg: "the Your AIs page never listed an AI" });
}

describe(`devices, phase ${PHASE}`, () => {
  it(PHASE === "a" ? "A: renames an AI through the form and backs up" : PHASE === "d" ? "D: with B online, B's reply arrives in A's conversation" : PHASE === "c" ? "C: with A online too, A's conversation arrives in B's own records and the composer opens" : "B: signs in fresh and shows A's edit with its own agent", async () => {
    if (PHASE === "a") {
      await waitForChat();
      const st = await escrow();
      console.log(`e2e: escrow ${JSON.stringify(st)}`);
      expect(st.state).toBe("synced");
      await yourAis();
      const before = await bodyText();
      await (await $$('button[title^="Edit AI"]'))[0].click();
      const nameInput = await $('input[placeholder="E.g., Marketing Guru Bot"]');
      await nameInput.waitForDisplayed({ timeout: 15_000 });
      const oldName = await nameInput.getValue();
      await browser.execute((t: string) => {
        const el = document.querySelector('input[placeholder="E.g., Marketing Guru Bot"]') as HTMLInputElement;
        el.focus();
        el.value = t;
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
      }, NAME);
      await shot("devices-a-edit");
      await (await $("button[type=submit]")).click();
      await browser.waitUntil(async () => (await bodyText()).includes(NAME), { timeout: 30_000, timeoutMsg: "the renamed AI never showed on Your AIs" });
      console.log(`e2e: renamed ${JSON.stringify(oldName)} -> ${JSON.stringify(NAME)} (page had ${before.includes(oldName) ? "" : "NOT "}listed it)`);
      await shot("devices-a-renamed");
      // A standing rule, kept here: a person-scope memory row. The live read
      // puts it in this device's rows cache, which rides the manifest, so the
      // other device has it while this one is off (the memory design §10).
      // The person's own records open a little after the page does.
      await browser.waitUntil(async () => invoke("list_memory_rows", { agentKey: null, scope: "person" }).then(() => true, () => false), { timeout: 300_000, interval: 3_000, timeoutMsg: "the person's memory rows did not answer within five minutes" });
      await invoke("save_memory_row", { agentKey: null, row: {
        id: `devices-${Date.now().toString(36)}`, scope: "person", kind: "rule", text: RULE, structured: null,
        as_of: Date.now(), valid_to: null, saved_by: "person", provenance: "authored", pinned: true, topics: [], replaces: [], deleted: false, updated_at: Date.now(),
      } });
      const rowsA = await invoke<{ text: string }[]>("list_memory_rows", { agentKey: null, scope: "person" });
      expect(rowsA.some((r) => r.text === RULE)).toBe(true);
      // And a note the renamed AI knows: an ai-scope row by its founding key,
      // which is the same address on the other device.
      // A new profile gives its starters their agents one after another in
      // its first minute: the renamed one may not have its own yet.
      let renamedA: { name: string; agent: string; founding: string } | undefined;
      await browser.waitUntil(async () => { renamedA = (await aiList()).find((a) => a.name === NAME); return !!renamedA?.founding; },
        { timeout: 300_000, interval: 3_000, timeoutMsg: "the renamed AI was not given an agent within five minutes" });
      expect(renamedA?.founding).toBeTruthy();
      await invoke("save_memory_row", { agentKey: renamedA!.agent, row: {
        id: `devices-ai-${Date.now().toString(36)}`, scope: `ai:${renamedA!.founding}`, kind: "note", text: AI_NOTE, structured: null,
        as_of: Date.now(), valid_to: null, saved_by: "person", provenance: "authored", pinned: false, topics: [], replaces: [], deleted: false, updated_at: Date.now(),
      } });
      const aiRowsA = await invoke<{ text: string }[]>("list_memory_rows", { agentKey: renamedA!.agent, scope: `ai:${renamedA!.founding}` });
      expect(aiRowsA.some((r) => r.text === AI_NOTE)).toBe(true);
      // One conversation on this device, so the other device can show it
      // from the Vault's copy while this one is off (MULTI_DEVICE.md §3.3).
      await waitForChat();
      await ask(MESSAGE);
      await waitForReplyDone();
      await shot("devices-a-chat");
      await keepAndConfirm();
      // The manifest (with ai_configs) and the conversation go to this
      // device's Vault now.
      const backup = await invoke<Record<string, unknown>>("vault_backup_now");
      console.log(`e2e: backup ${JSON.stringify(backup).slice(0, 300)}`);
      // "Back up now" is the forced path: it writes the full record even
      // inside the manifest's ten-minute hold, and says so.
      expect(backup.manifest).toBe("written");
      expect(["written", "unchanged"]).toContain(backup.ais);
      expect(Number(backup.records)).toBeGreaterThan(0);
      // Every request the app makes to its Vault names the identity it
      // expects; the Vault refuses a request for another identity with 409
      // before doing anything. Checked on the test Vault directly, with a
      // real-shaped key that is not this identity's.
      const port = process.env.YOAI_VAULT_PORT;
      if (port) {
        const other = "uhCAkQ3K9mYt2PwzLx8vRb1Hq5nJc7dFe0aUoSgWiTyBpNrVmZkEf";
        const r = await fetch(`http://127.0.0.1:${port}/status?expected_identity=${other}`);
        const body = (await r.json()) as { error?: string };
        console.log(`e2e: /status for another identity -> ${r.status} ${JSON.stringify(body).slice(0, 120)}`);
        expect(r.status).toBe(409);
        expect(body.error).toBe("identity_mismatch");
        const ok = await fetch(`http://127.0.0.1:${port}/status`);
        expect(ok.status).toBe(200);
      }
    } else if (PHASE === "b") {
      // What the wizard does on a second computer before it has met the
      // identity's AIs: the three starters become the Work set (new names,
      // one personality, an edit stamped now). Done at once, ahead of the
      // first sync round (40 s after start). These starters have never been
      // talked to, so they must give way to A's AIs all the same, and the
      // Work names must never reach A (phase d reads A's list).
      // Only on a build that has the rule: an earlier release as device B
      // (a mixed run, the reattach run's 0.9.0 phases) keeps the wizard's
      // names over A's, which is the fault this covers, not a failure of it.
      // Such a build is known by a command it does not have.
      const hasTheRule = process.env.DEVICES_B_EARLIER !== "1" && (await invoke("ai_pairing").then(() => true, () => false));
      const workSet = hasTheRule ? await setWorkNamesOnFreshStarters() : null;
      console.log(`e2e: B's starters set to the Work set before the first sync: ${JSON.stringify(workSet)}${hasTheRule ? "" : " (an earlier release: not tried)"}`);
      if (hasTheRule) expect(workSet).toEqual(WORK_NAMES);
      await waitForChat();
      const st = await escrow();
      console.log(`e2e: escrow ${JSON.stringify(st)}`);
      // The round the app runs 40 s after start may already have merged
      // (it did, live): the totals say whether any round changed something.
      type Sync = { updated: number; added: number; total_updated: number; total_added: number; devices: { name: string | null; needs_update: boolean }[] };
      let sync: Sync | null = null;
      const changed = (s: Sync | null) => !!s && s.devices.length > 0 && s.total_updated + s.total_added > 0;
      for (let i = 0; i < 10 && !changed(sync); i++) {
        if (i) await new Promise((r) => setTimeout(r, 6000));
        try { sync = await invoke<Sync>("config_sync_now"); } catch (e) { console.log(`e2e: config_sync_now said ${String(e).slice(0, 200)}`); }
        console.log(`e2e: config sync ${JSON.stringify(sync)}`);
      }
      expect(sync?.devices.length).toBeGreaterThan(0);
      expect((sync?.total_updated ?? 0) + (sync?.total_added ?? 0)).toBeGreaterThan(0);
      // A on an earlier release (DEVICES_A_EARLIER): this device names it as
      // needing the update; on the same release, nobody does.
      expect(sync?.devices.some((d) => d.needs_update)).toBe(process.env.DEVICES_A_EARLIER === "1");
      await yourAis();
      await browser.waitUntil(async () => (await bodyText()).includes(NAME), { timeout: 60_000, timeoutMsg: `B never showed ${NAME}` });
      await shot("devices-b-your-ais");
      // Every AI here has this device's own agent (the fold keeps it; a new
      // one is provisioned by the context after the sync event).
      const ais = await browser.execute(async (path: string) => {
        const t = (window as any).__TAURI__.core;
        const rid = await t.invoke("plugin:store|load", { path, autoSave: false });
        const got = await t.invoke("plugin:store|get", { rid, key: "custom-ais" });
        const list = Array.isArray(got) ? got[0] : got;
        return (Array.isArray(list) ? list : []).map((a: any) => ({ name: a.name, agent: (a.agentPubKey ?? "").slice(0, 10), founding: (a.foundingKey ?? "").slice(0, 10), slot: a.seedSlot }));
      }, await invoke<string>("profile_store_path", { name: "ai-data.json" }));
      console.log(`e2e: B's AIs ${JSON.stringify(ais)}`);
      const renamed = ais.find((a: any) => a.name === NAME);
      expect(renamed).toBeDefined();
      // The wizard's Work set gave way in every slot: A's three AIs are
      // here under A's names, and nothing stands beside them.
      const namesOnB = ais.map((a: any) => a.name as string);
      if (hasTheRule) {
        for (const w of WORK_NAMES) expect(namesOnB).not.toContain(w);
        expect(ais.length).toBe(3);
        expect(ais.every((a: any) => a.founding !== a.agent)).toBe(true);
      }
      expect(renamed.agent.length).toBeGreaterThan(0);
      expect(renamed.founding).not.toBe(renamed.agent);
      // A's rule, with A off: folded from A's manifest copy into this
      // device's rows cache, listed on Your Memory, read by every turn.
      const cachedRules = await invoke<{ kind: string; text: string }[]>("list_memory_rows_cached", { scope: "person" });
      console.log(`e2e: B's cached rules ${JSON.stringify(cachedRules.filter((r) => r.kind === "rule").map((r) => r.text))}`);
      expect(cachedRules.some((r) => r.kind === "rule" && r.text === RULE)).toBe(true);
      // The AI's note too, under the same founding key on this device's AI.
      const renamedB = (await aiList()).find((a) => a.name === NAME);
      const aiCached = await invoke<{ kind: string; text: string }[]>("list_memory_rows_cached", { scope: `ai:${renamedB!.founding}` });
      console.log(`e2e: B's cached AI notes ${JSON.stringify(aiCached.map((r) => r.text))}`);
      expect(aiCached.some((r) => r.text === AI_NOTE)).toBe(true);
      await browser.url("tauri://localhost/your-memory/#rules");
      const ruleEl = await $(`[data-testid="memory-rule"]*=${RULE.slice(0, 30)}`);
      await ruleEl.waitForDisplayed({ timeout: 60_000 });
      await shot("devices-b-rule-from-a");
      // A's conversation, read-only from the Vault's copy: device A is off,
      // so its records cannot have arrived; the drawer lists the copy and the
      // chat opens it with the quiet line; a send is refused with the reason.
      await waitForChat();
      await (await $('button[title^="Conversations"]')).click();
      const copyItem = await $('[data-testid="conversation-item"][data-copy="1"]');
      await copyItem.waitForDisplayed({ timeout: 60_000 });
      const items = await browser.execute(() => [...document.querySelectorAll('[data-testid="conversation-item"]')].map((d) => `${d.getAttribute("data-copy")}:${(d as HTMLElement).innerText.replace(/\s+/g, " ").slice(0, 80)}`));
      console.log(`e2e: drawer ${JSON.stringify(items)}`);
      expect(await copyItem.getText()).toContain("from another of your devices");
      await shot("devices-b-drawer");
      await (await copyItem.$("button")).click();
      // The state lives in the composer: the reason where the person would
      // type, typing off, Send disabled. No line across the top.
      const reason = await $('[data-testid="chat-readonly-reason"]');
      await reason.waitForDisplayed({ timeout: 60_000 });
      console.log(`e2e: composer reads ${JSON.stringify(await reason.getText())}`);
      expect(await reason.getText()).toMatch(/^From \S/);
      expect(await reason.getText()).toContain("read-only until it arrives");
      expect(await (await $('[data-testid="chat-input"]')).getAttribute("contenteditable")).toBe("false");
      expect(await $('[data-testid="copied-from-line"]').isExisting()).toBe(false);
      await browser.waitUntil(async () => (await $$('[data-testid="chat-message"]')).length >= 2, { timeout: 30_000, timeoutMsg: "the copied conversation showed no messages" });
      const texts = await browser.execute(() => [...document.querySelectorAll('[data-testid="chat-message"]')].map((m) => (m as HTMLElement).innerText.slice(0, 60)));
      console.log(`e2e: copied messages ${JSON.stringify(texts)}`);
      expect(texts.some((t: string) => t.includes("Devices test"))).toBe(true);
      await shot("devices-b-copied-conversation");
      expect(await (await $('[data-testid="chat-send"]')).isEnabled()).toBe(false);
      expect(await (await $('[data-testid="chat-send"]')).getAttribute("title")).toContain("read-only until it arrives");
      await shot("devices-b-read-only-composer");

      // The same copy with this computer's Vault locked and its syncing
      // stopped: the Vault cannot hand the copy over, so the page says so
      // where the conversation would be, and opens it by itself once the
      // Vault is unlocked.
      const vaultPort = process.env.YOAI_VAULT_PORT;
      // The previous release (device B in reattach-live.sh) has neither the
      // message nor the command that reads the lock: the step is this build's.
      const readsLock = await invoke<string>("vault_lock_kind").then(() => true, () => false);
      if (!readsLock) console.log("e2e: this app does not read the Vault's lock kind (an earlier release): the locked-Vault step is skipped");
      if (vaultPort && readsLock) {
        const vaultPost = (path: string) => fetch(`http://127.0.0.1:${vaultPort}${path}`, { method: "POST", headers: { "content-type": "application/json", origin: "https://ourtest.flowsta.com" }, body: "{}" });
        await (await $('[data-testid="new-chat"]')).click();
        await (await $('button[title^="Conversations"]')).click();
        const again = await $('[data-testid="conversation-item"][data-copy="1"]');
        await again.waitForDisplayed({ timeout: 60_000 });
        expect((await vaultPost("/dev/lock")).status).toBe(200);
        await browser.waitUntil(async () => (await invoke<string>("vault_lock_kind")) === "stopped", { timeout: 60_000, interval: 2_000, timeoutMsg: "the Vault never read as locked with syncing stopped" });
        await (await again.$("button")).click();
        const waiting = await $('[data-testid="conversation-arriving"]');
        await waiting.waitForDisplayed({ timeout: 180_000, timeoutMsg: "with the Vault locked the page never said why the copy does not open" });
        const said = (await waiting.getText()).split(/\s+/).join(" ").trim();
        console.log(`e2e: the copy with the Vault locked reads: ${said}`);
        expect(said).toContain("Syncing is stopped on this computer");
        expect(said).toContain("Unlock Flowsta Vault to start it again. This conversation opens here by itself then.");
        await shot("devices-b-copy-vault-locked");
        expect((await vaultPost("/dev/unlock")).status).toBe(200);
        await browser.waitUntil(async () => (await $$('[data-testid="chat-message"]')).length >= 2, { timeout: 300_000, interval: 3_000, timeoutMsg: "the copy did not open by itself after the Vault was unlocked" });
        console.log("e2e: unlocked, the copy opened by itself");
        await shot("devices-b-copy-opened-after-unlock");
      }

      // Settings names the device it synced with - in the signed-in panel.
      // A test identity on the staging API cannot complete the proxy
      // sign-in (only the Vault link is real here), so the panel renders
      // signed out on this harness; the line is checked when it can be.
      const sess = await invoke<{ signed_in: boolean }>("flowsta_session");
      await browser.url("tauri://localhost/settings/");
      if (sess.signed_in) {
        const line = await $('[data-testid="flowsta-devices-line"]');
        await line.waitForDisplayed({ timeout: 60_000 });
        console.log(`e2e: settings line ${JSON.stringify(await line.getText())}`);
        expect(await line.getText()).toContain("Synced with");
      } else {
        console.log("e2e: no proxy session on a test identity - the Settings line needs the signed-in panel (checked by hand / the signed-in flow)");
      }
      await shot("devices-b-settings");
      await memoryFromTheOtherDevice();
    } else if (PHASE === "c") {
      // Both devices are up on the rendezvous: A (unattended, default ports)
      // holds the conversation's records; this is B on shifted ports. The
      // Vault's copy is read-only until the records arrive by gossip - here
      // they must, and the drawer item stops being a copy.
      const started = Date.now();
      await waitForChat();
      await (await $('button[title^="Conversations"]')).click();
      const drawer = () => browser.execute(() => [...document.querySelectorAll('[data-testid="conversation-item"]')].map((d) => ({ copy: d.getAttribute("data-copy"), text: (d as HTMLElement).innerText.slice(0, 80) })));
      await browser.waitUntil(async () => (await drawer()).some((d: { text: string }) => d.text.includes("Devices test")), { timeout: 60_000, timeoutMsg: "the drawer never listed A's conversation at all" });
      console.log(`e2e: drawer at start ${JSON.stringify(await drawer())}`);
      // Gossip between two conductors on one seed found peers in ~30 s in the
      // Rust live leg; allow the lane a few minutes here.
      // The copy on screen turns into B's own records with NO reopen (the
      // app re-reads while a copy is shown, every 20 s): the open drawer's
      // item flips within its first minute, or, when the records come later,
      // the copy is opened read-only and its composer opens by itself. Either
      // way the person never reopens anything (a drawer that read once,
      // before the devices met, would stay a copy).
      const ownInDrawer = (items: { copy: string | null; text: string }[]) => items.some((d) => d.text.includes("Devices test") && d.copy !== "1");
      // On the mixed run B is the earlier release (devices-live.sh sets
      // DEVICES_B_EARLIER): its drawer reads only when it opens, so there the
      // person reopens it on each look (the header button sits under the
      // drawer's backdrop, so it is clicked through the page).
      const inDrawer =
        process.env.DEVICES_B_EARLIER === "1"
          ? await browser.waitUntil(
              async () => {
                await browser.execute(() => {
                  const el = document.querySelector('[data-testid="conversations-open"]') as HTMLElement | null;
                  ((el && el.tagName === "BUTTON" ? el : el?.querySelector("button")) as HTMLElement | null)?.click();
                });
                await new Promise((r) => setTimeout(r, 2_000));
                return ownInDrawer(await drawer());
              },
              { timeout: 360_000, interval: 5_000, timeoutMsg: "A's conversation never arrived in B's own records on the earlier release (still only the Vault copy after 6 min of reopening)" },
            )
          : await browser
              .waitUntil(async () => ownInDrawer(await drawer()), { timeout: 60_000, interval: 5_000 })
              .then(() => true, () => false);
      if (inDrawer) {
        console.log(`e2e: arrived in the open drawer after ${Math.round((Date.now() - started) / 1000)} s: ${JSON.stringify(await drawer())}`);
        await shot("devices-c-arrived");
        // The arrived item: a conversation-item with the message's text that
        // is no longer a copy (clicked from the page - the driver's selector
        // language has no :not() with a text match).
        await browser.execute(() => {
          const items = [...document.querySelectorAll('[data-testid="conversation-item"]')] as HTMLElement[];
          const hit = items.find((d) => d.innerText.includes("Devices test") && d.getAttribute("data-copy") !== "1");
          (hit?.querySelector("button") as HTMLElement | null)?.click();
        });
      } else {
        await browser.execute(() => {
          const items = [...document.querySelectorAll('[data-testid="conversation-item"]')] as HTMLElement[];
          const hit = items.find((d) => d.innerText.includes("Devices test") && d.getAttribute("data-copy") === "1");
          (hit?.querySelector("button") as HTMLElement | null)?.click();
        });
        // Read-only with its reason, or already B's own: the record can
        // arrive while the copy is being fetched from the Vault (it did,
        // 2026-11-13: 15 s after the click), and then no reason ever shows.
        await browser.waitUntil(
          async () =>
            (await $('[data-testid="chat-readonly-reason"]').isDisplayed().catch(() => false)) ||
            ((await browser.execute(() => document.querySelectorAll('[data-testid="chat-message"]').length)) > 0 &&
              (await (await $('[data-testid="chat-input"]')).getAttribute("contenteditable")) !== "false"),
          { timeout: 120_000, interval: 1_000, timeoutMsg: "the copy opened neither read-only nor as B's own conversation" },
        );
        console.log("e2e: not in the drawer within a minute - the copy was opened; waiting for it to be B's own");
        await browser.waitUntil(
          async () =>
            !(await $('[data-testid="chat-readonly-reason"]').isExisting()) &&
            (await (await $('[data-testid="chat-input"]')).getAttribute("contenteditable")) !== "false",
          { timeout: 360_000, interval: 5_000, timeoutMsg: "the open copy never became B's own conversation (still read-only 6 min after it was opened, with no reopen)" },
        );
        console.log(`e2e: arrived in the open copy after ${Math.round((Date.now() - started) / 1000)} s`);
        await shot("devices-c-arrived");
      }
      await browser.waitUntil(async () => (await $$('[data-testid="chat-message"]')).length >= 2, { timeout: 60_000, timeoutMsg: "the arrived conversation showed no messages" });
      const texts = await browser.execute(() => [...document.querySelectorAll('[data-testid="chat-message"]')].map((m) => (m as HTMLElement).innerText.slice(0, 60)));
      console.log(`e2e: arrived messages ${JSON.stringify(texts)}`);
      expect(texts.some((t: string) => t.includes("Devices test"))).toBe(true);
      // The composer is open: no read-only reason, typing on, Send enabled.
      // The copy may be the conversation the app reopened at its start, with
      // the same messages on the page: the click on the arrived one takes a
      // moment to replace it, so the reason is given that moment to go.
      const clicked = Date.now();
      await browser.waitUntil(async () => !(await $('[data-testid="chat-readonly-reason"]').isExisting()), { timeout: 60_000, interval: 1_000, timeoutMsg: "the arrived conversation was opened from the drawer and its composer still read as a copy a minute later" });
      console.log(`e2e: the composer opened ${Math.round((Date.now() - clicked) / 1000)} s after the arrived messages showed`);
      expect(await $('[data-testid="chat-readonly-reason"]').isExisting()).toBe(false);
      expect(await (await $('[data-testid="chat-input"]')).getAttribute("contenteditable")).not.toBe("false");
      await shot("devices-c-composer-open");
      // And B continues the conversation in its own records. Wait for B's
      // NEW answer: the last answer on the page is A's, already done, so
      // waitForReplyDone alone returns at once (and B would be stopped
      // before the turn was recorded).
      const answers = () => browser.execute(() => document.querySelectorAll('[data-testid="chat-message"][data-role="assistant"]').length);
      const answersBefore = await answers();
      await ask(MESSAGE_C);
      await browser.waitUntil(async () => (await answers()) > answersBefore && (await lastReply())?.state === "done", { timeout: 300_000, interval: 2_000, timeoutMsg: "B's answer never finished" });
      const after = await browser.execute(() => [...document.querySelectorAll('[data-testid="chat-message"]')].map((m) => (m as HTMLElement).innerText.slice(0, 60)));
      expect(after.some((t: string) => t.includes("Devices test two"))).toBe(true);
      // ...and the turn read back from B's own records before this phase
      // stops B (phase d reads it on A).
      const aiB = (await aiList()).find((a) => a.name === NAME);
      expect(aiB).toBeDefined();
      await browser.waitUntil(async () => {
        const convs = await invoke<{ hash: string; source?: string | null }[]>("get_conversations", { agentKey: aiB!.agent, maxAgeSecs: null, caller: "e2e" });
        for (const c of convs.filter((x) => !x.source?.startsWith("copy:"))) {
          const entries = await invoke<unknown[]>("get_conversation_transcript", { agentKey: aiB!.agent, conversationHash: c.hash });
          if (JSON.stringify(entries).includes("Devices test two")) return true;
        }
        return false;
      }, { timeout: 120_000, interval: 3_000, timeoutMsg: "B's turn never reached B's own records" });
      await shot("devices-c-continued");
    } else if (PHASE === "d") {
      // B (unattended, default ports) continued the conversation in phase c,
      // in its own records; this is A on shifted ports. B's reply arrives in
      // A's conversation (on a mixed run, from a device on an earlier release).
      const started = Date.now();
      await waitForChat();
      // B's wizard had set its starters to the Work set before it met these
      // AIs (phase b), and B has been online with A since. A's AIs are A's:
      // its renamed one, none of the Work names, and none added beside them.
      const onA = (await aiList()).map((a) => a.name);
      console.log(`e2e: A's AIs after B joined: ${JSON.stringify(onA)}`);
      expect(onA).toContain(NAME);
      for (const w of WORK_NAMES) expect(onA).not.toContain(w);
      expect(onA.length).toBe(3);
      await (await $('button[title^="Conversations"]')).click();
      const listed = () => browser.execute(() => [...document.querySelectorAll('[data-testid="conversation-item"]')].some((d) => (d as HTMLElement).innerText.includes("Devices test")));
      await browser.waitUntil(listed, { timeout: 60_000, timeoutMsg: "A's drawer never listed the devices conversation" });
      const texts = () => browser.execute(() => [...document.querySelectorAll('[data-testid="chat-message"]')].map((m) => (m as HTMLElement).innerText.slice(0, 60)));
      // Opened again on each look: the open conversation reads its records
      // once. Opening it closes the drawer, so each look opens the drawer
      // again first (its header button sits under the drawer's backdrop, so
      // it is clicked through the page).
      await browser.waitUntil(async () => {
        await browser.execute(() => {
          const el = document.querySelector('[data-testid="conversations-open"]') as HTMLElement | null;
          ((el && el.tagName === "BUTTON" ? el : el?.querySelector("button")) as HTMLElement | null)?.click();
        });
        await new Promise((r) => setTimeout(r, 2_000));
        await browser.execute(() => {
          const items = [...document.querySelectorAll('[data-testid="conversation-item"]')] as HTMLElement[];
          const hit = items.find((d) => d.innerText.includes("Devices test") && d.getAttribute("data-copy") !== "1");
          (hit?.querySelector("button") as HTMLElement | null)?.click();
        });
        await new Promise((r) => setTimeout(r, 1_500));
        return (await texts()).some((t: string) => t.includes("Devices test two"));
      }, { timeout: 360_000, interval: 5_000, timeoutMsg: "B's reply never arrived in A's conversation (still missing after 6 min)" });
      console.log(`e2e: B's reply on A after ${Math.round((Date.now() - started) / 1000)} s: ${JSON.stringify(await texts())}`);
      await shot("devices-d-arrived");
      await undoArrivesBack();
    } else {
      throw new Error("set DEVICES_PHASE to a, b, c or d");
    }
  });
});
