// WebdriverIO against the REAL app (see e2e/README.md).
// `npm run e2e` builds the app with the `e2e` cargo feature (the embedded
// WebDriver server, never in a release build), wipes the scratch profile,
// and runs every spec in e2e/specs. Screenshots land in e2e/shots.
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { SevereServiceError } from "webdriverio";

const here = resolve(import.meta.dirname ?? ".");
export const SHOTS = resolve(here, "shots");
const WIN = process.platform === "win32";
/** A page of the app: WebView2 serves it from http://tauri.localhost, WebKit from tauri://localhost. */
export const appUrl = (path: string) => (WIN ? "http://tauri.localhost" : "tauri://localhost") + path;
// YOAI_E2E_HOME moves it (launch-app.sh reads the same variable): on Windows
// WebView2 and the keystore fail in a profile path near 260 characters.
const PROFILE = resolve(process.env.YOAI_E2E_HOME || resolve(here, "profile"));
// YOAI_E2E_KEEP=1: the profile is kept between runs (a video shoot's AIs, conversations and memory); without it
// every run starts empty. Point YOAI_E2E_HOME at the shoot's own folder when keeping.
const KEEP = !!process.env.YOAI_E2E_KEEP;
/**
 * Linux and macOS start the app through launch-app.sh. Windows starts the
 * binary itself: Node will not spawn a .cmd without a shell (EINVAL), so
 * the isolated profile is the environment the service passes to the app.
 * Its real path, links resolved: the app finds its resources beside it, and
 * Windows loads nothing from a path over 260 characters (a target folder
 * linked to a short one keeps them under).
 */
const appExe = resolve(here, "..", "src-tauri", "target", "debug", "app.exe");
const launcher = WIN ? (existsSync(appExe) ? realpathSync.native(appExe) : appExe) : resolve(here, "launch-app.sh");
const windowsAppEnv: Record<string, string> = WIN
  ? {
      USERPROFILE: PROFILE,
      APPDATA: resolve(PROFILE, "AppData", "Roaming"),
      LOCALAPPDATA: resolve(PROFILE, "AppData", "Local"),
      // a test launch never downloads a model (launch-app.sh sets the same)
      YOAI_BLOCK_MODEL_DOWNLOADS: "1",
      ...(process.env.YOAI_E2E_CPU_ONLY ? { FLOWSTA_CPU_ONLY: "1" } : {}),
      // YOAI_E2E_ONLINE: the staging proxy and an unanswered Vault port (see launch-app.sh)
      ...(process.env.YOAI_E2E_ONLINE
        ? {
            YOAI_PROXY_URL: process.env.YOAI_PROXY_URL || "https://yoai-model-proxy-staging-386500392150.us-central1.run.app",
            YOAI_VAULT_PORT: process.env.YOAI_VAULT_PORT || "27990",
          }
        : {}),
    }
  : {};

/**
 * Each spec file is its own session, and the service ends the app between
 * them - but not the app's sidecars (the engine, the embedding server, the
 * conductor). An orphaned engine kept 2.3 GB of a 4 GB card between two
 * sessions and the next spec's model had no room. Kill, by pid, every
 * process whose program lives in src-tauri/bin and whose parent is not a
 * live test app (the desktop's session manager adopts orphans, so a parent
 * of 1 is not the test). On Windows an orphan also keeps the app's
 * inherited sockets, the WebDriver port among them, so the next session's
 * app cannot open it.
 */
function reapSidecars() {
  if (WIN) return reapWindowsSidecars();
  try {
    const bin = resolve(here, "..", "src-tauri", "bin") + "/";
    // The CUDA engine runs from the scratch profile's engines folder
    // (YOAI_E2E_WITH_CUDA links it in): its servers are the test's too.
    const profileBin = PROFILE + "/";
    const appBin = resolve(here, "..", "src-tauri", "target", "debug", "your-own-ai");
    const rows = execFileSync("ps", ["-eo", "pid=,ppid=,args="], { encoding: "utf8" }).split("\n");
    const parsed = rows.map((r) => r.trim().match(/^(\d+)\s+(\d+)\s+(.*)$/)).filter(Boolean) as RegExpMatchArray[];
    const liveApps = new Set(parsed.filter((m) => m[3] === appBin || m[3].startsWith(appBin + " ")).map((m) => m[1]));
    for (const m of parsed) {
      const [, pid, ppid, args] = m;
      // The program is what follows the profile path up to its first space:
      // the path itself has spaces ("Your Own AI App"), so splitting the whole
      // line at its first space never saw the program and left servers running.
      const from = args.startsWith(bin) ? bin : args.startsWith(profileBin) && /llama-server|holochain|lair-keystore/.test(args.slice(profileBin.length).split(" ")[0]) ? profileBin : null;
      if (from && !liveApps.has(ppid)) {
        try { process.kill(Number(pid), "SIGTERM"); console.log(`e2e: reaped orphaned sidecar ${pid}: ${args.slice(from.length, from.length + 60)}`); } catch { /* gone */ }
      }
    }
  } catch (e) {
    console.warn("e2e: sidecar reap skipped:", (e as Error).message);
  }
}

/**
 * Windows: every process started from this checkout's src-tauri (links
 * resolved: a debug build runs its sidecars from the source folder) or from
 * the scratch profile (the linked CUDA engine) whose parent is not a live
 * test app. The installed app's own processes live elsewhere and are left.
 * At the end of a run (endOfRun) nothing of the run is live: the service
 * ends the last test app only after onComplete, so it is ended here, and
 * every sidecar with it.
 */
function reapWindowsSidecars(endOfRun = false) {
  try {
    const out = execFileSync("powershell.exe", ["-NoProfile", "-Command",
      "Get-CimInstance Win32_Process | Where-Object ExecutablePath | Select-Object ProcessId,ParentProcessId,ExecutablePath | ConvertTo-Json -Compress"], { encoding: "utf8" });
    const rows = ([] as { ProcessId: number; ParentProcessId: number; ExecutablePath: string }[]).concat(JSON.parse(out || "[]"));
    const real = (p: string) => { try { return realpathSync.native(p).toLowerCase(); } catch { return p.toLowerCase(); } };
    const src = real(resolve(here, "..", "src-tauri")) + "\\";
    const profile = PROFILE.toLowerCase() + "\\";
    const app = real(launcher);
    const apps = rows.filter((r) => real(r.ExecutablePath) === app).map((r) => r.ProcessId);
    if (endOfRun) for (const pid of apps) { try { process.kill(pid); } catch { /* gone */ } }
    const liveApps = new Set(endOfRun ? [] : apps);
    for (const r of rows) {
      const p = r.ExecutablePath.toLowerCase();
      const ours = real(r.ExecutablePath).startsWith(src) || p.startsWith(profile);
      if (ours && real(r.ExecutablePath) !== app && !liveApps.has(r.ParentProcessId)) {
        try { process.kill(r.ProcessId); console.log(`e2e: reaped orphaned sidecar ${r.ProcessId}: ${r.ExecutablePath.split("\\").pop()}`); } catch { /* gone */ }
      }
    }
  } catch (e) {
    console.warn("e2e: sidecar reap skipped:", (e as Error).message);
  }
}

/**
 * The window must be ACTIVE on the desktop, or the compositor withholds
 * frame callbacks: WebKit then produces no frames, requestAnimationFrame
 * and IntersectionObserver never fire, and Qwik's visible tasks (the chat
 * page's first-run check among them) never run. The app's own set_focus is
 * refused by focus-stealing prevention; xdotool's activation is honored.
 * The window can take a while to map on a cold debug build, so poll for it
 * rather than `search --sync` with one long wait. Linux desktop only.
 */
function activateWindow() {
  if (process.platform !== "linux" || !process.env.DISPLAY) return;
  const deadline = Date.now() + 60_000;
  while (Date.now() < deadline) {
    try {
      const ids = execFileSync("xdotool", ["search", "--onlyvisible", "--name", "^Your Own AI$"], { encoding: "utf8", timeout: 5_000 }).trim().split("\n").filter(Boolean);
      if (ids.length) {
        execFileSync("xdotool", ["windowactivate", "--sync", ids[ids.length - 1]], { timeout: 10_000, stdio: "ignore" });
        return;
      }
    } catch { /* not mapped yet, or search found nothing (exit 1) */ }
    execFileSync("sleep", ["1"]);
  }
  console.warn("e2e: could not activate the app window (xdotool found no visible 'Your Own AI' window in 60 s)");
}

/**
 * A locked or blanked screen gives the app no frames either (the same stall
 * as an inactive window, found 2026-10-02: GNOME locked after its 5-minute
 * idle delay mid-run and every later step hung). Refuse to start on a locked
 * screen, and hold off the idle lock for as long as the run lasts. GNOME
 * only; elsewhere both are no-ops.
 */
let idleInhibitor: ChildProcess | null = null;

function screenLocked(): boolean {
  if (process.platform !== "linux") return false;
  try {
    const out = execFileSync("gdbus", ["call", "--session", "--dest", "org.gnome.ScreenSaver", "--object-path", "/org/gnome/ScreenSaver", "--method", "org.gnome.ScreenSaver.GetActive"], { encoding: "utf8", timeout: 5_000 });
    return out.includes("true");
  } catch {
    return false;
  }
}

function holdIdleLock() {
  if (process.platform !== "linux") return;
  try {
    idleInhibitor = spawn("gnome-session-inhibit", ["--inhibit", "idle", "--reason", "Your Own AI UI tests", "sleep", "infinity"], { stdio: "ignore" });
    idleInhibitor.on("error", () => { idleInhibitor = null; });
  } catch { /* not GNOME */ }
}

/**
 * Windows: what launch-app.sh does per launch on Linux, done once per run
 * (the app is started directly, with no script around it). The scratch profile reads the person's
 * real models folder (their own settings' modelsDir, else the default) and,
 * with YOAI_E2E_WITH_CUDA, links their installed engines folder (a
 * junction: no admin rights needed). Nothing is downloaded or written there.
 */
function seedWindowsProfile() {
  if (process.platform !== "win32" || !process.env.APPDATA) return;
  const realData = resolve(process.env.APPDATA, "com.solar.yourowai");
  const testData = resolve(PROFILE, "AppData", "Roaming", "com.solar.yourowai");
  mkdirSync(testData, { recursive: true });
  mkdirSync(resolve(PROFILE, "AppData", "Local"), { recursive: true });
  if (process.env.YOAI_E2E_WITH_MODELS) {
    let models = process.env.YOAI_E2E_MODELS_DIR ?? "";
    if (!models) {
      try { models = JSON.parse(readFileSync(resolve(realData, "settings.json"), "utf8")).modelsDir ?? ""; } catch { /* no settings */ }
    }
    // A kept profile (YOAI_E2E_KEEP) keeps its own settings: only the models folder is set in them.
    const file = resolve(testData, "settings.json");
    let settings: Record<string, unknown> = {};
    if (KEEP) try { settings = JSON.parse(readFileSync(file, "utf8")); } catch { /* none yet */ }
    writeFileSync(file, JSON.stringify({ ...settings, modelsDir: models || resolve(realData, "models") }));
  }
  if (process.env.YOAI_E2E_WITH_CUDA) {
    const engines = process.env.YOAI_E2E_ENGINES_DIR ?? resolve(realData, "engines");
    if (existsSync(resolve(testData, "engines"))) { /* a kept profile is already linked */ }
    else if (existsSync(engines)) symlinkSync(engines, resolve(testData, "engines"), "junction");
    else console.warn(`e2e: no engines folder at ${engines} - the bundled engine runs (install CUDA in the app first)`);
  }
}

const CAPTURE = !!process.env.YOAI_CAPTURE;

const LONG_SPECS = /specs\/models\/queue\.e2e\.ts/;
// Set where the run is started; the workers that run the specs inherit it.
if (LONG_SPECS.test(process.argv.join(" "))) process.env.YOAI_E2E_LONG = "1";
export const config: WebdriverIO.Config = {
  runner: "local",
  // Spec sets by launch mode (e2e/run.mjs): fresh profile (the welcome
  // flow), the installed models (the chat flows), or the video captures.
  specs: [
    CAPTURE
      ? "./capture/**/*.capture.ts"
      : process.env.YOAI_E2E_ONLINE
        ? "./specs/online/**/*.e2e.ts"
        : process.env.YOAI_E2E_WITH_MODELS
          ? "./specs/models/**/*.e2e.ts"
          : "./specs/fresh/**/*.e2e.ts",
  ],
  maxInstances: 1,
  capabilities: [
    {
      browserName: "tauri",
      "tauri:options": { application: launcher },
    },
  ],
  services: [
    [
      "@wdio/tauri-service",
      {
        driverProvider: "embedded",
        appBinaryPath: launcher,
        captureBackendLogs: true,
        captureFrontendLogs: true,
        startTimeout: 90_000,
        env: windowsAppEnv,
      },
    ],
  ],
  framework: "mocha",
  // A cold model load plus a reply can take three minutes on a small card.
  // A capture take records whole flows, measurements included.
  // YOAI_E2E_LONG=1: a spec that runs a matrix leg (a load per model).
  // A spec's own this.timeout() does not reach this runner: the limit is set
  // here. LONG_SPECS (above) need more than five minutes by their nature
  // (queue: a reply of thousands of words, then a model switch).
  // YOAI_E2E_TIMEOUT_MS: a measuring run's own limit (reading a whole
  // history into an index takes hours).
  mochaOpts: { ui: "bdd", timeout: Number(process.env.YOAI_E2E_TIMEOUT_MS) || (CAPTURE || process.env.YOAI_E2E_LONG ? 2_400_000 : 300_000) },
  reporters: ["spec"],
  logLevel: "warn",
  waitforTimeout: 30_000,
  onPrepare() {
    if (screenLocked()) throw new SevereServiceError("e2e: the screen is locked - the app gets no frames while it is. Unlock it and run again.");
    holdIdleLock();
    reapSidecars();
    // YOAI_E2E_KEEP_PROFILE=1 starts from the scratch profile as the last
    // run left it (a long history already loaded and read).
    if (!KEEP && !process.env.YOAI_E2E_KEEP_PROFILE) rmSync(PROFILE, { recursive: true, force: true });
    rmSync(SHOTS, { recursive: true, force: true });
    mkdirSync(SHOTS, { recursive: true });
    seedWindowsProfile();
  },
  before: async function () {
    activateWindow();
    // The service otherwise checks window focus before every element
    // lookup through a page bridge this app does not carry: 5 s each, which
    // left 10 s of stillness before every move in a take. A switch to the
    // window it is on tells the service the window is chosen.
    await browser.switchToWindow(await browser.getWindowHandle());
  },
  beforeTest: async function () {
    // Something else on the desktop may have taken focus mid-run.
    activateWindow();
  },
  async onComplete() {
    idleInhibitor?.kill();
    // The last session's servers outlive it by a moment (afterSession can run before the
    // service has ended the last app): none stays behind.
    await new Promise((r) => setTimeout(r, 3_000));
    if (WIN) reapWindowsSidecars(true);
    else reapSidecars();
  },
  afterSession() {
    reapSidecars();
  },
  afterTest: async function (test, _context, { passed }) {
    if (CAPTURE) return; // a take's stills are its own
    // One picture of where it ended, pass or fail - the thing Claude reads.
    const name = `${test.parent} - ${test.title}`.replace(/[^a-z0-9]+/gi, "_").slice(0, 80);
    await browser.saveScreenshot(resolve(SHOTS, `${passed ? "ok" : "FAIL"}_${name}.png`));
  },
};
