// Flow 1: a fresh profile launches to the
// welcome screen and the hardware check names a model. The smallest proof
// that the window, the webview, the front end and the Rust side all came
// up - the test every release must pass first.
import { resolve } from "node:path";
import { SHOTS } from "../../wdio.conf";

const shot = (name: string) => browser.saveScreenshot(resolve(SHOTS, `${name}.png`));

// The step's main button is wholly inside the window as it opened: nothing
// to scroll for before the next press.
const inView = (testId: string) =>
  browser.execute((id) => {
    const b = document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null;
    if (!b) return { found: false, ok: false, bottom: 0, height: window.innerHeight };
    const r = b.getBoundingClientRect();
    const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    return { found: true, ok: r.top >= 0 && r.bottom <= window.innerHeight && !!hit && b.contains(hit), bottom: Math.round(r.bottom), height: window.innerHeight };
  }, testId);

// Nothing of the step is outside the window as it opened: the page has no
// more height than the window, and every piece of text ends above the bar.
const nothingToScroll = (buttonId: string) =>
  browser.execute((id) => {
    const bar = (document.querySelector(`[data-testid="${id}"]`) as HTMLElement).closest(".fixed") as HTMLElement;
    const top = bar.getBoundingClientRect().top;
    const main = document.querySelector("main") as HTMLElement;
    const low = [...main.querySelectorAll("section > *, section p, section label, section h1, section h2")]
      .filter((e) => !bar.contains(e) && (e as HTMLElement).offsetParent !== null)
      .map((e) => Math.round((e as HTMLElement).getBoundingClientRect().bottom));
    const lowest = Math.max(0, ...low);
    return { ok: lowest <= top && document.documentElement.scrollHeight <= window.innerHeight, lowest, barTop: Math.round(top), page: document.documentElement.scrollHeight, window: window.innerHeight };
  }, buttonId);

describe("launch", () => {
  it("a fresh profile lands on the welcome screen", async () => {
    const title = await $('[data-testid="welcome-title"]');
    await title.waitForDisplayed({ timeout: 60_000 });
    await shot("01-welcome");
    expect((await title.getText()).length).toBeGreaterThan(0);
  });

  it("the hardware check recommends a model and offers the download", async () => {
    const rec = await $('[data-testid="welcome-recommended"]');
    // The Rust side measures the machine first ("One moment..") - wait for
    // the real label, which proves an invoke round trip.
    await browser.waitUntil(async () => (await rec.getAttribute("data-pending")) === "0", {
      timeout: 60_000,
      timeoutMsg: "the recommendation never resolved",
    });
    const label = await rec.getText();
    expect(label.length).toBeGreaterThan(0);
    expect(label).not.toContain("One moment");
    const download = await $('[data-testid="welcome-download"]');
    await expect(download).toBeEnabled();
    await shot("02-recommendation");
    // The download itself is never started here: that is a multi-GB fetch
    // and the person's choice, never a test's.
  });
});

describe("a download in flight on the wizard", () => {
  it("shows in the wizard's own pill and never covers its buttons", async () => {
    // Pretend the first model is downloading (the marker the wizard restores
    // on mount) and feed it a progress event the way the engine would -
    // nothing is downloaded.
    await browser.execute(() => {
      localStorage.setItem("firstModelDownloading", JSON.stringify({ filename: "e2e-fake-model.gguf", label: "Test model" }));
    });
    await browser.url("tauri://localhost/welcome/");
    const title = await $('[data-testid="welcome-title"]');
    await title.waitForDisplayed({ timeout: 60_000 });
    // Again and again, as a download does: the page may not be listening yet for the first one.
    const progress = () => browser.execute(async () => {
      const t = (window as any).__TAURI__;
      await t.event.emit("model-download-progress", { filename: "e2e-fake-model.gguf", downloaded: 1_100_000_000, total: 2_600_000_000, percent: 42 });
    });
    const pill = await $('[data-testid="welcome-progress"]');
    await pill.waitForDisplayed({ timeout: 10_000 });
    await browser.waitUntil(async () => { await progress(); return (await pill.getText()).includes("42%"); }, { timeout: 20_000, timeoutMsg: "the wizard pill never showed the progress" });
    // The app's own startup loader ("Setting up AI agents...") can sit over
    // the wizard for ~10 s after this reload: the three AIs the earlier
    // tests created have no agent keys yet, and the loading gate holds
    // until they do (10-21, 10-22: the check below hit that overlay twice).
    // It clears on its own; wait for it, then look at what covers the button.
    await browser.waitUntil(async () => !(await $("#app-loading").isDisplayed()), {
      timeout: 120_000,
      timeoutMsg: "the startup loader never cleared off the wizard",
    });
    await shot("03-wizard-download-in-flight");
    // The activity tray must not be on this page at all.
    expect(await $('[data-testid="activity-tray"]').isExisting()).toBe(false);
    // And the primary button is the thing under its own centre.
    const covered = await browser.execute(() => {
      const b = document.querySelector('[data-testid="welcome-download"]') as HTMLElement;
      const r = b.getBoundingClientRect();
      const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      return { onTop: !!hit && b.contains(hit), hit: hit ? (hit as HTMLElement).tagName + "." + (hit as HTMLElement).className.toString().slice(0, 40) : null };
    });
    console.log(`e2e: under the Download button's centre: ${JSON.stringify(covered)}`);
    expect(covered.onTop).toBe(true);
  });

  it("step 1 says the model is downloading and continues without restarting it", async () => {
    // Back on step 1 mid-download (the walkthrough's Back, Back): the card
    // says so, the button is Continue, and pressing it starts nothing, so
    // the in-flight marker survives and nothing reports a failure.
    const state = await $('[data-testid="welcome-model-state"]');
    await state.waitForExist({ timeout: 60_000 }); // appears once the hardware check has picked a model
    await browser.waitUntil(async () => (await state.getText()).includes("Downloading"), { timeout: 10_000, timeoutMsg: "step 1 never said the model was downloading" });
    expect(await state.getText()).toContain("42%");
    const button = await $('[data-testid="welcome-download"]');
    expect(await button.getText()).toContain("Continue");
    await shot("03b-step1-mid-download");
    await button.click();
    await browser.waitUntil(async () => (await $$('[data-testid="welcome-ai-card"]')).length === 3, { timeout: 60_000, timeoutMsg: "Continue never reached step 2" });
    expect(await browser.execute(() => localStorage.getItem("firstModelDownloading"))).not.toBeNull();
    expect(await $("p*=Download failed").isExisting()).toBe(false);
    // Back twice lands on step 1 again, still downloading, still Continue.
    await (await $("button=Back")).click();
    await browser.waitUntil(async () => (await $('[data-testid="welcome-download"]').getText()).includes("Continue"), { timeout: 10_000, timeoutMsg: "Back did not return to a step 1 that knows about the download" });
    await browser.execute(() => localStorage.removeItem("firstModelDownloading"));
    await browser.url("tauri://localhost/welcome/");
    await (await $('[data-testid="welcome-title"]')).waitForDisplayed({ timeout: 60_000 });
  });
});

describe("a model for agent work beside the first", () => {
  const AGENT = { filename: "e2e-fake-agent-model.gguf", label: "Test agent model" };
  const open = async () => {
    // Both markers: the queued model is only fetched once the first has
    // landed, so with the first "in flight" nothing is started here.
    await browser.execute((a) => {
      localStorage.setItem("firstModelDownloading", JSON.stringify({ filename: "e2e-fake-model.gguf", label: "Test model" }));
      localStorage.setItem("agentModelQueued", JSON.stringify(a));
    }, AGENT);
    await browser.url("tauri://localhost/welcome/");
    await (await $('[data-testid="welcome-title"]')).waitForDisplayed({ timeout: 60_000 });
    await (await $('[data-testid="welcome-agent-card"]')).waitForDisplayed({ timeout: 60_000 });
  };

  it("what this computer is offered at the start", async () => {
    // Which case this machine is in depends on its card and drive; the
    // report says which, and the words on screen must match it.
    const rec = await $('[data-testid="welcome-recommended"]');
    await browser.waitUntil(async () => (await rec.getAttribute("data-pending")) === "0", { timeout: 60_000, timeoutMsg: "the recommendation never resolved" });
    const second = await $('[data-testid="welcome-agent-card"]').isExisting();
    const same = await $('[data-testid="welcome-agent-same"]').isExisting();
    const title = await (await $('[data-testid="welcome-title"]')).getText();
    const button = await (await $('[data-testid="welcome-download"]')).getText();
    console.log(`e2e: at the start, agent work: ${second ? `second model ${await (await $('[data-testid="welcome-agent-model"]')).getText()}` : same ? "the first model does it" : "nothing offered"}; button "${button}"`);
    expect(second && same).toBe(false);
    expect(title.includes("first models")).toBe(second);
    expect(button.includes("Download both")).toBe(second);
    if (second) {
      const box = await $('[data-testid="welcome-agent-take"]');
      expect(await box.isSelected()).toBe(true);
      await box.click();
      await browser.waitUntil(async () => !(await (await $('[data-testid="welcome-download"]')).getText()).includes("both"), { timeout: 10_000, timeoutMsg: "unticking did not change the button" });
      await box.click();
    }
    // One model or two, the button is in view without scrolling, and so is
    // everything a person reads before pressing it.
    await browser.execute(() => window.scrollTo(0, 0));
    // (The app's own start-up notices pass over the page for a moment.)
    await browser.waitUntil(async () => (await inView("welcome-download")).ok, { timeout: 30_000, timeoutMsg: "step 1's button is not in view without scrolling" });
    const fit = await inView("welcome-download");
    const cards = await browser.execute(() => {
      const els = [...document.querySelectorAll('[data-testid="welcome-recommended"], [data-testid="welcome-agent-take"]')] as HTMLElement[];
      const bar = (document.querySelector('[data-testid="welcome-download"]') as HTMLElement).getBoundingClientRect().top;
      return els.every((e) => e.getBoundingClientRect().bottom <= bar);
    });
    console.log(`e2e: step 1 button in view: ${JSON.stringify(fit)}; cards above it: ${cards}`);
    expect(fit.ok).toBe(true);
    expect(cards).toBe(true);
    const whole1 = await nothingToScroll("welcome-download");
    console.log(`e2e: step 1 nothing to scroll: ${JSON.stringify(whole1)}`);
    expect(whole1.ok).toBe(true);
    await shot("03c-agent-offer");
  });

  it("queued behind the first model, it says so and can still be dropped", async () => {
    await open();
    expect(await (await $('[data-testid="welcome-agent-model"]')).getText()).toBe(AGENT.label);
    expect(await (await $('[data-testid="welcome-agent-state"]')).getText()).toBe("Downloads next");
    expect(await (await $('[data-testid="welcome-title"]')).getText()).toContain("first models");
    const box = await $('[data-testid="welcome-agent-take"]');
    expect(await box.isSelected()).toBe(true);
    await shot("03d-agent-queued");
    await box.click();
    await browser.waitUntil(async () => (await browser.execute(() => localStorage.getItem("agentModelQueued"))) === null, { timeout: 10_000, timeoutMsg: "unticking left the second download queued" });
    // The first model's own download is untouched.
    expect(await browser.execute(() => localStorage.getItem("firstModelDownloading"))).not.toBeNull();
  });

  it("shows its own progress once it is downloading", async () => {
    await open();
    await browser.execute(async (a) => {
      const t = (window as any).__TAURI__;
      await t.event.emit("model-download-progress", { filename: a.filename, downloaded: 400_000_000, total: 5_600_000_000, percent: 7 });
    }, AGENT);
    const state = await $('[data-testid="welcome-agent-state"]');
    await browser.waitUntil(async () => (await state.getText()).includes("7%"), { timeout: 10_000, timeoutMsg: "the second card never showed its progress" });
    // Under way, it is no longer a box to untick.
    expect(await $('[data-testid="welcome-agent-take"]').isExisting()).toBe(false);
    await shot("03e-agent-downloading");
    await browser.execute(() => {
      localStorage.removeItem("firstModelDownloading");
      localStorage.removeItem("agentModelQueued");
    });
    await browser.url("tauri://localhost/welcome/");
    await (await $('[data-testid="welcome-title"]')).waitForDisplayed({ timeout: 60_000 });
  });
});

describe("step 2: meet your AIs", () => {
  it("shows the three AIs to edit after Download and continue", async () => {
    // Downloads are switched off for test launches (YOAI_BLOCK_MODEL_DOWNLOADS
    // in launch-app.sh), so the click moves to step 2 and fetches nothing.
    const download = await $('[data-testid="welcome-download"]');
    await download.waitForEnabled({ timeout: 60_000 });
    await download.click();
    await browser.waitUntil(async () => (await $$('[data-testid="welcome-ai-card"]')).length === 3, {
      timeout: 60_000,
      timeoutMsg: "the three AI cards never appeared on step 2",
    });
    await browser.execute(() => window.scrollTo(0, 0));
    // (The button is held for a moment while the set is applied.)
    await browser.waitUntil(async () => (await inView("welcome-next")).ok, { timeout: 15_000, timeoutMsg: "step 2's button is not in view without scrolling" });
    // The three AIs are in view whole: picture, name and personality.
    const names2 = await browser.execute(() => {
      const bar = (document.querySelector('[data-testid="welcome-next"]') as HTMLElement).getBoundingClientRect().top;
      return [...document.querySelectorAll('[data-testid="welcome-ai-card"]')].every((i) => (i as HTMLElement).getBoundingClientRect().bottom <= bar);
    });
    console.log(`e2e: step 2 AI cards whole above the button: ${names2}`);
    expect(names2).toBe(true);
    const whole2 = await nothingToScroll("welcome-next");
    console.log(`e2e: step 2 nothing to scroll: ${JSON.stringify(whole2)}`);
    expect(whole2.ok).toBe(true);
    // With a Vault running, one more line sits under the AIs ("Used Your
    // Own AI before? ..."): there is room for it too, in the window and in
    // the page's height (a walkthrough found a small scroll here).
    if (!(await $('[data-testid="welcome-bring-ais"]').isExisting())) {
      const LINE = 16 + 20; // its top margin and one line of small text
      expect(whole2.lowest + LINE).toBeLessThanOrEqual(whole2.barTop - 8);
      const pad = await browser.execute(() => parseFloat(getComputedStyle(document.querySelector("main") as HTMLElement).paddingBottom));
      expect(whole2.lowest + LINE + pad).toBeLessThanOrEqual(whole2.window);
    }
    await shot("04-meet-your-ais");
    const names = await browser.execute(() =>
      [...document.querySelectorAll('[data-testid="welcome-ai-card"] input')].map((i) => (i as HTMLInputElement).value),
    );
    expect(names.length).toBe(3);
    for (const n of names) expect(n.length).toBeGreaterThan(0);
  });

  it("asks nothing about memory", async () => {
    // No switch, no box to answer, and no paragraph to read before going on.
    expect(await $('[data-testid="memory-download"]').isExisting()).toBe(false);
    expect(await $('[data-testid="welcome-memory-sentence"]').isExisting()).toBe(false);
  });

  it("shows the Work set first, applied by itself, and swaps the AIs on pick", async () => {
    const cards = () =>
      browser.execute(() =>
        [...document.querySelectorAll('[data-testid="welcome-ai-card"]')].map((c) => ({
          id: c.getAttribute("data-ai-id") ?? "",
          name: (c.querySelector("input") as HTMLInputElement).value,
          src: (c.querySelector("img") as HTMLImageElement).src,
        })),
      );
    // Capture the app's console for the report: a lost edit warns there.
    await browser.execute(() => {
      const w = window as any;
      w.__e2eLog = [];
      for (const k of ["warn", "error"] as const) {
        const orig = console[k];
        console[k] = (...a: unknown[]) => { w.__e2eLog.push(`${k}: ${a.map(String).join(" ")}`); orig(...a); };
      }
    });
    const choices = await $$('[data-testid="welcome-preset-option"]');
    expect(choices.length).toBe(2);
    // A set's button cannot be pressed while the set before it is still
    // being applied (the names land first, the pictures a moment later):
    // press as a person can, once the button takes a press.
    const pick = async (i: number) => {
      await choices[i].waitForEnabled({ timeout: 30_000, timeoutMsg: "the set buttons never took a press again" });
      await choices[i].click();
    };
    // Work is the first card, and nobody pressed it: a fresh install's
    // three starters become the Work set by themselves.
    expect(await choices[0].getAttribute("data-preset")).toBe("work");
    expect(await choices[1].getAttribute("data-preset")).toBe("personal");
    let work = await cards();
    try {
      await browser.waitUntil(
        async () => {
          work = await cards();
          return work.map((c) => c.name).join() === "Assistant,Coder,Analyst" && (await choices[0].getAttribute("aria-pressed")) === "true";
        },
        { timeout: 60_000, timeoutMsg: "the Work set was not applied by itself" },
      );
    } finally {
      console.log("[preset] by itself", JSON.stringify(work.map((c) => [c.id.slice(0, 8), c.name, c.src.slice(0, 40)])));
    }
    expect(await choices[1].getAttribute("aria-pressed")).toBe("false");
    // The line for someone who already uses Your Own AI elsewhere shows
    // only when a Vault is running on this computer (none on a CI runner;
    // a developer's own may be). It is read, never pressed: pressing it
    // would ask that Vault to sign this test profile in.
    const vaultHere = await browser.execute(async () => {
      try { return !!(await (window as any).__TAURI__.core.invoke("flowsta_vault_status")).installed; } catch { return false; }
    });
    const line = await $('[data-testid="welcome-bring-ais"]');
    console.log(`[preset] a Vault is running here: ${vaultHere}; the line is shown: ${await line.isExisting()}`);
    expect(await line.isExisting()).toBe(vaultHere);
    if (vaultHere) expect(await line.getText()).toContain("Used Your Own AI before?");
    await shot("04b-work-set");
    // Personal: every card keeps its AI, gets its character's name and face.
    await pick(1);
    let personal = work;
    try {
      await browser.waitUntil(
        async () => {
          personal = await cards();
          return personal.every((c, i) => c.id === work[i].id && c.name !== work[i].name && c.src !== work[i].src);
        },
        { timeout: 30_000, timeoutMsg: "picking Personal never swapped the three AIs" },
      );
    } finally {
      const log = await browser.execute(() => (window as any).__e2eLog as string[]);
      console.log("[preset] personal", JSON.stringify(personal.map((c) => [c.id.slice(0, 8), c.name])));
      console.log("[preset] app console:", JSON.stringify(log));
    }
    expect(personal.map((c) => c.name)).toEqual(["Veebo", "Teresa", "Reeves"]);
    expect(await choices[1].getAttribute("aria-pressed")).toBe("true");
    // Work again, by its card this time, then back to Personal so the
    // personality spec sees the characters.
    await pick(0);
    await browser.waitUntil(async () => (await cards()).map((c) => c.name).join() === "Assistant,Coder,Analyst", {
      timeout: 30_000,
      timeoutMsg: "picking Work never brought the Work set back",
    });
    await pick(1);
    await browser.waitUntil(
      async () => (await cards()).every((c, i) => c.id === personal[i].id && c.name === personal[i].name),
      { timeout: 30_000, timeoutMsg: "picking Personal again never restored the three AIs" },
    );
  });
});

describe("step 2: changing a personality", () => {
  it("offers the personalities, each with a real description", async () => {
    const change = await $('[data-testid="welcome-personality-change"]');
    await change.waitForDisplayed({ timeout: 30_000 });
    await change.click();
    await browser.waitUntil(async () => (await $$('[data-testid="welcome-personality-option"]')).length >= 6, {
      timeout: 15_000,
      timeoutMsg: "the personality picker never showed its choices",
    });
    await shot("05-personality-picker");
    const options = await browser.execute(() =>
      [...document.querySelectorAll('[data-testid="welcome-personality-option"]')].map((b) => (b as HTMLElement).innerText.replace(/\s+/g, " ").trim()),
    );
    expect(options.length % 2).toBe(0); // a full grid, no hole
    for (const text of options) {
      expect(text.length).toBeGreaterThan(20);
      expect(text.toLowerCase()).not.toContain("no description");
    }
    // Picking one changes the card's personality line.
    const second = (await $$('[data-testid="welcome-personality-option"]'))[1];
    const label = (await second.$("span").getText()).trim();
    await second.click();
    await browser.waitUntil(async () => (await change.getText()).includes(label), { timeout: 15_000, timeoutMsg: `the card never showed personality ${label}` });
    await shot("06-personality-changed");
  });
});

describe("step 3: ready", () => {
  it("the last press is in view, like the ones before it", async () => {
    await browser.execute(() => window.scrollTo(0, 0));
    const next = await $('[data-testid="welcome-next"]');
    await next.waitForEnabled({ timeout: 30_000 });
    await next.click();
    await (await $('[data-testid="welcome-finish"]')).waitForDisplayed({ timeout: 30_000 });
    await browser.waitUntil(async () => (await inView("welcome-finish")).ok, { timeout: 15_000, timeoutMsg: "step 3's button is not in view without scrolling" });
    const whole3 = await nothingToScroll("welcome-finish");
    console.log(`e2e: step 3 nothing to scroll: ${JSON.stringify(whole3)}`);
    expect(whole3.ok).toBe(true);
    await shot("07-ready");
  });
});
