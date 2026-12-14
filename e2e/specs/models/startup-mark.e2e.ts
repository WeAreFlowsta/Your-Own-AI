// The startup screen ("Loading your AIs...") uses the app's own mark, the
// one shown while an AI is created, in the person's theme and highlight:
// not a spinner in a fixed color. The screen is gone once the app has
// loaded, so it is put back on the page to be read, in the dark theme and
// in the light one, each after a real reload with that theme chosen.
import { shot, waitForChat } from "./_helpers";

type Read = {
  kind: string | null;
  stroke: string;
  dot: string;
  round: string;
  text: string;
  back: string;
  highlight: string;
  secondary: string;
  helpText: string;
};

/** Put the startup screen back and read what it is drawn in. */
const read = (withHelp: boolean) =>
  browser.execute((help: boolean): Read => {
    const ov = document.getElementById("app-loading") as HTMLElement;
    ov.style.display = "flex";
    ov.style.opacity = "1";
    (document.getElementById("app-loading-help") as HTMLElement).style.display = help ? "block" : "none";
    // What the theme's own colors come to, read from a probe on the page.
    const probe = document.createElement("span");
    document.body.appendChild(probe);
    const colorOf = (v: string) => {
      probe.style.color = `var(${v})`;
      return getComputedStyle(probe).color;
    };
    const mark = ov.querySelector('[data-testid="thinking-mark"]') as SVGElement | null;
    const ring = ov.querySelector(".thinking-mark-ring-2") as SVGElement;
    const out = {
      kind: mark?.getAttribute("data-kind") ?? null,
      stroke: getComputedStyle(ring).stroke,
      dot: getComputedStyle(ov.querySelector(".thinking-mark-dot") as SVGElement).fill,
      round: getComputedStyle(ring).animationName,
      text: getComputedStyle(document.getElementById("app-loading-text") as HTMLElement).color,
      back: getComputedStyle(ov).backgroundColor,
      highlight: colorOf("--highlight-solid"),
      secondary: colorOf("--text-secondary"),
      helpText: getComputedStyle(document.querySelector("#app-loading-help > div") as HTMLElement).color,
    };
    probe.remove();
    return out;
  }, withHelp);

const hide = () =>
  browser.execute(() => {
    const ov = document.getElementById("app-loading") as HTMLElement;
    ov.style.display = "none";
    (document.getElementById("app-loading-help") as HTMLElement).style.display = "none";
  });

async function openWith(theme: "dark" | "light", highlight: string | null) {
  await browser.execute((t: string, h: string | null) => {
    localStorage.setItem("theme", t);
    if (h) localStorage.setItem("highlight", h);
    else localStorage.removeItem("highlight");
  }, theme, highlight);
  await browser.refresh();
  await waitForChat();
}

describe("the startup screen", () => {
  let before: { theme: string | null; highlight: string | null };
  const seen: Record<string, Read> = {};

  it("is drawn with the app's own mark in the dark theme's colors", async () => {
    await waitForChat();
    before = await browser.execute(() => ({ theme: localStorage.getItem("theme"), highlight: localStorage.getItem("highlight") }));
    await openWith("dark", null);
    const r = (seen.dark = await read(false));
    console.log(`e2e: startup mark | dark: ${JSON.stringify(r)}`);
    expect(r.kind).toBe("loading");
    expect(r.round).toBe("thinking-mark-round");
    expect(r.stroke).toBe(r.highlight);
    expect(r.dot).toBe(r.highlight);
    expect(r.text).toBe(r.secondary);
    expect(r.back).toBe("rgb(0, 0, 0)");
    await shot("startup-mark-1-dark");
    await read(true);
    await shot("startup-mark-2-dark-slow");
    await hide();
  });

  it("follows the light theme, and the highlight the person chose", async () => {
    await openWith("light", null);
    const r = (seen.light = await read(false));
    console.log(`e2e: startup mark | light: ${JSON.stringify(r)}`);
    expect(r.kind).toBe("loading");
    expect(r.stroke).toBe(r.highlight);
    expect(r.dot).toBe(r.highlight);
    expect(r.text).toBe(r.secondary);
    expect(r.back).toBe("rgb(255, 255, 255)");
    // Not the dark theme's colors carried over.
    expect(r.stroke).not.toBe(seen.dark.stroke);
    const help = await read(true);
    expect(help.helpText).toBe(help.secondary);
    await shot("startup-mark-3-light-slow");
    await read(false);
    await shot("startup-mark-4-light");
    await hide();

    await openWith("light", "blue-purple");
    const h = await read(false);
    console.log(`e2e: startup mark | light, another highlight: ${JSON.stringify(h)}`);
    expect(h.stroke).toBe(h.highlight);
    expect(h.stroke).not.toBe(r.stroke);
    await shot("startup-mark-5-light-highlight");
    await hide();
  });

  after(async () => {
    if (!before) return;
    await browser.execute((b: { theme: string | null; highlight: string | null }) => {
      for (const k of ["theme", "highlight"] as const) {
        if (b[k] === null) localStorage.removeItem(k);
        else localStorage.setItem(k, b[k] as string);
      }
    }, before);
  });
});
