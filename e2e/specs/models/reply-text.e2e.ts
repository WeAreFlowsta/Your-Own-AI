// A long reply is easy to read, in the dark theme and the light one: every
// heading level is drawn as a heading, a list hangs its numbers in the
// margin, words in code marks are a label, an address is a link in the
// person's highlight, and lines stop near 72 characters. The reply is a
// recorded one, opened the way a conversation is opened, so it is drawn by
// the app's own code. A screenshot of each theme is kept.
import { invoke, shot, waitForChat } from "./_helpers";

const REPLY = [
  "#### Section 1: What is public",
  "",
  "1. **Flowsta Vault** (`https://github.com/WeAreFlowsta/flowsta-vault-app` and `https://flowsta.com/vault/`): the identity app (`v1.8.0` stable, `v2.0.0-beta.1`) for keys, per-device certificates, signing, agreements, and teams, written out at enough length that the line has to wrap at least once.",
  "2. **Flowsta Rust SDK** (`https://github.com/WeAreFlowsta/flowsta-rust-sdk`): crates (`flowsta-agreements`, `flowsta-teams`, `flowsta-certificates`, `flowsta-vault-client`, `flowsta-cli`) for agreements and team membership certificates.",
  "3. **Demo video** (the intro video on `yourownai.net`).",
  "",
  "#### Section 2: Track and focus",
  "",
  "- **Track:** Track II: Independent Fellow (senior level, independent project).",
  "- **Primary issue area:** public infrastructure and maintenance.",
  "",
  "A plain paragraph follows, long enough to run past the width a line of reading should have, so that where it stops can be measured: the quick brown fox jumps over the lazy dog, and then does it again for good measure.",
  "",
  "| Field | Recommended |",
  "|---|---|",
  "| **Title** | Concrete and tied to community ownership. |",
  "| **Summary** | What it does, for whom, and why now. |",
].join("\n");

type Writer = { key: string; name: string };
const writers = () =>
  browser.execute(async () => {
    const t = (window as any).__TAURI__;
    const path = await t.core.invoke("profile_store_path", { name: "ai-data.json" });
    const store = await t.store.load(path);
    const ais = ((await store.get("custom-ais")) || []) as { agentPubKey?: string; name: string }[];
    return ais.filter((a) => a.agentPubKey).map((a) => ({ key: a.agentPubKey!, name: a.name }));
  }) as Promise<Writer[]>;

type Read = {
  h4Weight: number; h4Size: number; bodySize: number;
  listPosition: string; listLeft: number; headingLeft: number; itemTextLeft: number;
  codeBack: string; codeSize: number;
  links: number; linkHref: string; linkColor: string; highlight: string; linkFont: string; bodyFont: string;
  paraChars: number; replyColor: string; headingColor: string; rowLine: string;
  ownSize: number; ownWeight: number; ownSpacing: string;
};

const read = () =>
  browser.execute((): Read => {
    const root = [...document.querySelectorAll('[data-testid="chat-message"][data-role="assistant"] .markdown-content')].pop() as HTMLElement;
    const cs = (e: Element) => getComputedStyle(e);
    const h4 = root.querySelector("h4") as HTMLElement;
    const ol = root.querySelector("ol") as HTMLElement;
    const li = ol.querySelector("li") as HTMLElement;
    const code = root.querySelector("li code") as HTMLElement | null;
    const a = root.querySelector("a") as HTMLAnchorElement | null;
    const p = [...root.querySelectorAll(":scope > p")].pop() as HTMLElement;
    const strong = li.querySelector("strong") as HTMLElement;
    const own = document.querySelector('[data-testid="chat-message"][data-role="user"] .chat-bubble-border') as HTMLElement;
    const probe = document.createElement("span");
    probe.style.color = "var(--text-link)";
    document.body.appendChild(probe);
    const highlight = cs(probe).color;
    probe.remove();
    // How many "0" characters wide the paragraph is, in its own font.
    const zero = document.createElement("span");
    zero.textContent = "0".repeat(50);
    zero.style.cssText = "position:absolute;visibility:hidden;white-space:nowrap";
    p.appendChild(zero);
    const ch = zero.getBoundingClientRect().width / 50;
    zero.remove();
    return {
      h4Weight: Number(cs(h4).fontWeight), h4Size: parseFloat(cs(h4).fontSize), bodySize: parseFloat(cs(p).fontSize),
      listPosition: cs(ol).listStylePosition,
      listLeft: Math.round(ol.getBoundingClientRect().left), headingLeft: Math.round(h4.getBoundingClientRect().left),
      itemTextLeft: Math.round(strong.getBoundingClientRect().left),
      codeBack: code ? cs(code).backgroundColor : "", codeSize: code ? parseFloat(cs(code).fontSize) : 0,
      links: root.querySelectorAll("a").length, linkHref: a?.getAttribute("href") ?? "", linkColor: a ? cs(a).color : "",
      highlight, linkFont: a ? cs(a).fontFamily : "", bodyFont: cs(p).fontFamily,
      paraChars: Math.round(p.getBoundingClientRect().width / ch), replyColor: cs(p).color, headingColor: cs(h4).color,
      rowLine: cs(root.querySelector("tr") as HTMLElement).borderBottomColor,
      ownSize: parseFloat(cs(own).fontSize), ownWeight: Number(cs(own).fontWeight), ownSpacing: cs(own).letterSpacing,
    };
  });

describe("a long reply is easy to read", () => {
  let w: Writer;
  let hash = "";
  let themeBefore: string | null = null;
  const seen: Record<string, Read> = {};

  const openIn = async (theme: "dark" | "light") => {
    // The theme as the app's layout applies it (its two class names), and
    // the conversation opened the way the project's menu opens one.
    await browser.execute((t: string, target: { hash: string; agentKey: string; title: string }) => {
      for (const el of [document.documentElement, document.body]) {
        el.classList.remove("theme-light", "theme-dark");
        el.classList.add(`theme-${t}`);
      }
      if (!document.querySelector('[data-testid="chat-message"][data-role="assistant"] .markdown-content h4')) {
        window.dispatchEvent(new CustomEvent("yoai-resume-conversation", { detail: target }));
      }
    }, theme, { hash, agentKey: w.key, title: "A long reply" });
    await browser.waitUntil(
      () => browser.execute(() => !!document.querySelector('[data-testid="chat-message"][data-role="assistant"] .markdown-content h4')),
      { timeout: 120_000, timeoutMsg: "the recorded reply never showed" },
    );
    await browser.pause(800);
    await browser.execute(() => document.querySelector('[data-testid="chat-message"][data-role="user"]')?.scrollIntoView({ block: "start" }));
    await browser.pause(400);
    await shot(`reply-text-${theme}`);
    seen[theme] = await read();
    console.log(`e2e: ${theme}: ${JSON.stringify(seen[theme])}`);
  };

  it("a recorded reply opens in the dark theme and the light one", async function () {
    this.timeout(600_000);
    await waitForChat();
    themeBefore = await browser.execute(() => localStorage.getItem("theme"));
    w = (await writers())[0];
    hash = await invoke<string>("start_conversation", { agentKey: w.key, aiName: w.name, model: "e2e", title: "A long reply", source: null });
    const entry = (role: string, content: string, sequence: number) =>
      invoke("record_transcript_entry", { agentKey: w.key, conversationHash: hash, role, content, sequence, model: "e2e", thinking: null, tokens: null, provenance: null, agentLog: null, folderPath: null });
    await entry("user", "Can you set out what is public, as a long structured answer please?", 0);
    await entry("assistant", REPLY, 1);
    await openIn("dark");
    await openIn("light");
  });

  for (const theme of ["dark", "light"] as const) {
    it(`${theme}: headings, lists, code words, links and line length`, () => {
      const r = seen[theme];
      // A level-4 heading is a heading.
      expect(r.h4Weight).toBeGreaterThanOrEqual(600);
      // The list's numbers hang in the margin: the words of an item start
      // to the right of the list's own left edge, which is the heading's.
      expect(r.listPosition).toBe("outside");
      expect(Math.abs(r.listLeft - r.headingLeft)).toBeLessThanOrEqual(1);
      expect(r.itemTextLeft).toBeGreaterThan(r.listLeft + 10);
      // Words in code marks: a label on a ground of its own, a little smaller.
      expect(r.codeBack).not.toBe("rgba(0, 0, 0, 0)");
      expect(r.codeSize).toBeLessThan(r.bodySize);
      // Addresses are links, in the person's highlight and the text's font.
      expect(r.links).toBeGreaterThanOrEqual(4);
      expect(r.linkHref.startsWith("https://")).toBe(true);
      expect(r.linkColor).toBe(r.highlight);
      expect(r.linkFont).toBe(r.bodyFont);
      // A line of reading stops near 72 characters.
      expect(r.paraChars).toBeLessThanOrEqual(74);
      expect(r.paraChars).toBeGreaterThanOrEqual(55);
      // The person's own message: the reply's size, regular weight, no added spacing.
      expect(r.ownSize).toBe(r.bodySize);
      expect(r.ownWeight).toBe(400);
      expect(["normal", "0px"]).toContain(r.ownSpacing);
    });
  }

  it("dark: the body is softer than the headings; light: unchanged", () => {
    expect(seen.dark.replyColor).toBe("rgb(228, 228, 231)");
    expect(seen.dark.headingColor).toBe("rgb(255, 255, 255)");
    expect(seen.light.replyColor).toBe("rgb(31, 41, 55)");
    expect(seen.dark.rowLine).toBe("rgb(63, 63, 70)");
    expect(seen.light.rowLine).toBe("rgb(209, 213, 219)");
  });

  after(async () => {
    await browser.execute((t: string | null) => {
      const shown = t === "light" ? "light" : "dark";
      for (const el of [document.documentElement, document.body]) {
        el.classList.remove("theme-light", "theme-dark");
        el.classList.add(`theme-${shown}`);
      }
    }, themeBefore);
  });
});
