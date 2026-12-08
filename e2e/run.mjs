// Runs WebdriverIO with a launch mode set, the same way on every platform
// (Windows' npm shell has no `VAR=1 cmd` syntax).
//   node e2e/run.mjs              fresh profile: the welcome flow
//   node e2e/run.mjs models       the machine's installed models: the chat flows
//   node e2e/run.mjs capture      screen captures for videos (see e2e/CAPTURE.md)
//   node e2e/run.mjs online       online models through the staging proxy (e2e/specs/online)
// Anything after the mode goes to wdio (e.g. --spec e2e/specs/models/chat.e2e.ts).
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const [mode = "fresh", ...rest] = process.argv.slice(2);
const env = { ...process.env };
// The servers the test app talks to, when this machine names any: a file
// beside this one, `test-urls.json` (kept out of the repository), with the
// same keys a dev build's `dev-urls.json` takes. Handed to the app as the
// environment it already reads, so the tests can be pointed at test servers
// while a dev build on the same machine is pointed somewhere else. Anything
// already set in the environment wins.
const URL_KEYS = { proxy_url: "YOAI_PROXY_URL", account_url: "YOAI_ACCOUNT_URL", auth_api: "YOAI_AUTH_API", login_url: "YOAI_LOGIN_URL", share_url: "YOAI_SHARE_URL" };
const urlsFile = fileURLToPath(new URL("./test-urls.json", import.meta.url));
if (existsSync(urlsFile)) {
  try {
    const urls = JSON.parse(readFileSync(urlsFile, "utf8"));
    for (const [key, name] of Object.entries(URL_KEYS)) {
      if (typeof urls[key] === "string" && urls[key] && !env[name]) env[name] = urls[key];
    }
  } catch (e) {
    console.error(`e2e: ${urlsFile} could not be read: ${e}`);
    process.exit(1);
  }
}
if (mode === "models" || mode === "capture" || mode === "online") env.YOAI_E2E_WITH_MODELS = "1";
// Online: the staging proxy and the e2e test identity (e2e/launch-app.sh).
if (mode === "online") {
  env.YOAI_E2E_ONLINE = "1";
  env.YOAI_E2E_WITH_CUDA ??= "1";
}
if (mode === "capture") {
  env.YOAI_CAPTURE = "1";
  // Videos run on the machine's real engine: the installed CUDA build when there is one.
  env.YOAI_E2E_WITH_CUDA ??= "1";
}
// The graphics driver keeps the programs it has compiled for the card in the
// person's cache folder, so it compiles them once per engine or driver. The
// scratch profile is emptied for every run, and an engine that starts on an
// empty cache spends its first reads compiling (15 s and more on a small
// card), which the app then takes for the model's reading speed. So the
// tests keep that one cache beside the profile, as a person's machine does.
// Anything already set in the environment wins.
if (process.platform === "linux") {
  const shaders = fileURLToPath(new URL("./shader-cache", import.meta.url));
  mkdirSync(shaders, { recursive: true });
  env.__GL_SHADER_DISK_CACHE_PATH ??= shaders;
  env.MESA_SHADER_CACHE_DIR ??= shaders;
}
const r = spawnSync("npx", ["wdio", "run", "e2e/wdio.conf.ts", ...rest], { stdio: "inherit", env, shell: process.platform === "win32" });
process.exit(r.status ?? 1);
