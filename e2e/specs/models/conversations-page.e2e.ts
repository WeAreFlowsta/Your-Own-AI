// Conversations, on the built app: the drawer finds a conversation by its
// title and leads to the page that lists every conversation; the page
// finds by title and by the words inside, narrows by where a conversation
// came from, and deletes what is selected; a row opens the record of that
// one conversation, and the record leads back to the list.
import { waitForChat, ask, waitForReplyDone, invoke, shot } from "./_helpers";

type Writer = { key: string; name: string };
const writers = () =>
  browser.execute(async () => {
    const t = (window as any).__TAURI__;
    const path = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
    const store = await t.store.load(path);
    const ais = ((await store.get("custom-ais")) || []) as { agentPubKey?: string; name: string }[];
    return ais.filter((a) => a.agentPubKey).map((a) => ({ key: a.agentPubKey!, name: a.name }));
  }) as Promise<Writer[]>;

const press = async (sel: string) => {
  const el = await $(sel);
  await el.waitForExist({ timeout: 30_000 });
  await browser.execute((e) => (e as HTMLElement).click(), el);
};
const count = (sel: string) => browser.execute((s) => document.querySelectorAll(s).length, sel) as Promise<number>;
const textOf = async (sel: string) => (await browser.execute((s) => (document.querySelector(s) as HTMLElement | null)?.innerText ?? "", sel)) as string;
const at = (path: string) => browser.waitUntil(async () => (await browser.execute(() => location.pathname)) === path, { timeout: 30_000, timeoutMsg: `${path} did not open` });
/** Type into a plain input the way a person does: its value, then the input event. */
async function type(sel: string, text: string) {
  const el = await $(sel);
  await el.waitForExist({ timeout: 30_000 });
  await browser.execute((e, t) => {
    const i = e as HTMLInputElement;
    i.focus();
    i.value = t;
    i.dispatchEvent(new InputEvent("input", { bubbles: true }));
  }, el, text);
}

const MARK = Date.now().toString(36);
const TITLE = `Kettle ${MARK}`;
const WORD = `zanzibar${MARK}`;
const ROW = '[data-testid="conversations-row"]';

describe("conversations", () => {
  let w: Writer;

  it("the drawer finds by title and leads to the page with every conversation", async function () {
    this.timeout(900_000);
    await waitForChat();
    w = (await writers())[0];
    const start = (title: string, source: string | null) => invoke("start_conversation", { agentKey: w.key, aiName: w.name, model: "e2e", title, source });
    for (const n of [1, 2, 3]) await start(`${TITLE} test ${n}`, null);
    await start(`${TITLE} imported`, "import:claude");
    await start(`${TITLE} from a program`, "notes-app");
    // One real exchange, with a word that is only inside it.
    await ask(`The codeword is ${WORD}. Reply with one short sentence.`);
    await waitForReplyDone();

    await browser.execute((e) => (e as HTMLElement).click(), await $('button[title^="Conversations"]'));
    await type('[data-testid="conversations-drawer-find"]', TITLE);
    // The drawer lists conversations to pick back up: not another program's.
    await browser.waitUntil(async () => (await count('[data-testid="conversation-item"]')) === 4, { timeout: 60_000, timeoutMsg: "the drawer did not narrow to the four titles" });
    await shot("conversations-drawer-find");
    await press('[data-testid="conversations-all"]');
    await at("/conversations/");
    // What was typed came along, and the page lists every record: five.
    await browser.waitUntil(async () => (await count(ROW)) === 5, { timeout: 120_000, timeoutMsg: `the page did not list the five titles (${await count(ROW)})` });
    expect(await browser.execute(() => (document.querySelector('[data-testid="conversations-find"]') as HTMLInputElement).value)).toBe(TITLE);
    expect(await textOf('[data-testid="conversations-shown"]')).toMatch(/^Select all 5 shown of \d+$/);
    await shot("conversations-page");
  });

  it("narrows by where a conversation came from", async () => {
    await press('[data-testid="conversations-source-api"]');
    await browser.waitUntil(async () => (await count(ROW)) === 1, { timeout: 30_000, timeoutMsg: "API did not narrow to one" });
    expect(await textOf(ROW)).toContain("from a program");
    await press('[data-testid="conversations-source-imported"]');
    await browser.waitUntil(async () => (await textOf(ROW)).includes("imported") && (await count(ROW)) === 1, { timeout: 30_000, timeoutMsg: "Imported did not narrow to one" });
    await press('[data-testid="conversations-source-app"]');
    await browser.waitUntil(async () => (await count(ROW)) === 3, { timeout: 30_000, timeoutMsg: "In the app did not narrow to three" });
    await press('[data-testid="conversations-source-all"]');
  });

  it("finds by the words inside, opens that conversation's record alone, and the record leads back", async function () {
    this.timeout(600_000);
    await type('[data-testid="conversations-find"]', WORD);
    // The words are read for search as turns are recorded; allow it time.
    await browser.waitUntil(async () => (await textOf('[data-testid="conversations-line"]')).toLowerCase().includes(WORD), { timeout: 300_000, interval: 2_000, timeoutMsg: "no row showed the line that matched" });
    expect(await count(ROW)).toBe(1);
    await shot("conversations-words-inside");
    await press(`${ROW} [data-testid="conversations-open"]`);
    await at("/memory/");
    await (await $('[data-testid="record-conversation"][data-open="1"] [data-testid="record-entry"]')).waitForExist({ timeout: 120_000 });
    expect(await count('[data-testid="record-conversation"]')).toBe(1);
    expect(await count('[data-testid="conversations-find"]')).toBe(0);
    await shot("record-one-conversation");
    await press('[data-testid="record-all-conversations"]');
    await at("/conversations/");
    await browser.waitUntil(async () => (await count(ROW)) === 1, { timeout: 120_000, timeoutMsg: "the list did not come back as it was left" });
  });

  it("deletes what is selected, and only that", async function () {
    this.timeout(600_000);
    const before = (await invoke<unknown[]>("get_conversations_cached", { agentKey: w.key })).length;
    await type('[data-testid="conversations-find"]', `${TITLE} test`);
    await browser.waitUntil(async () => (await count(ROW)) === 3, { timeout: 60_000, timeoutMsg: "the three test titles were not listed" });
    await press('[data-testid="conversations-select-all"]');
    await press('[data-testid="conversations-delete-selected"]');
    await (await $('[data-testid="conversations-delete-confirm"]')).waitForDisplayed({ timeout: 30_000 });
    expect(await textOf('[data-testid="conversations-delete-confirm"]')).toContain("Delete 3 conversations?");
    await press('[data-testid="conversations-delete-confirm"] [data-testid="confirm-ok"]');
    await browser.waitUntil(async () => (await count(ROW)) === 0, { timeout: 300_000, timeoutMsg: "the selected conversations were not deleted" });
    expect((await invoke<unknown[]>("get_conversations_cached", { agentKey: w.key })).length).toBe(before - 3);
    // The others are still there.
    await type('[data-testid="conversations-find"]', TITLE);
    await browser.waitUntil(async () => (await count(ROW)) === 2, { timeout: 60_000, timeoutMsg: "the two that were not selected are not listed" });
  });
});
