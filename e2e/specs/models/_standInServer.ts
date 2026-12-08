// A second engine on the test machine that stands in for a server of the
// person's own: a small model served under the name of a strong coding
// model, so Auto has grades for it. Decide-only specs use it; nothing here
// needs the stand-in to answer well.
import { spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ENGINE = path.resolve(HERE, "../../../src-tauri/bin/llama-server-x86_64-unknown-linux-gnu");
const SMALL = "Qwen3.8-2B-Q4_K_M.gguf";
export const SERVED_AS = "Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf";
export const SERVER_PORT = 18555;
export const SERVER_URL = `http://127.0.0.1:${SERVER_PORT}`;

let server: ChildProcess | undefined;

/** The small model's file: the spec's models folder, else the kept 2B set. */
function smallModel(): string {
  const places = [process.env.YOAI_E2E_SERVER_MODEL, process.env.YOAI_E2E_MODELS_DIR && path.join(process.env.YOAI_E2E_MODELS_DIR, SMALL), path.join(os.homedir(), ".cache/yoai-models-2b", SMALL)];
  const found = places.find((p) => p && fs.existsSync(p));
  if (!found) throw new Error(`the stand-in server needs ${SMALL}: set YOAI_E2E_SERVER_MODEL to the file`);
  return found;
}

/** Ended by its own id, at once: a call into an app that has already
 *  closed can wait forever, and once left the engine running. */
export function stopStandInServer() {
  if (server?.pid && server.exitCode === null) process.kill(server.pid, "SIGKILL");
  server = undefined;
}

export async function startStandInServer() {
  process.once("exit", stopStandInServer);
  server = spawn(ENGINE, ["-m", smallModel(), "--alias", SERVED_AS, "--port", String(SERVER_PORT), "--host", "127.0.0.1", "-c", "8192", "-ngl", "0"], { stdio: "ignore" });
  const until = Date.now() + 180_000;
  for (;;) {
    const ok = await fetch(`${SERVER_URL}/health`).then((r) => r.ok).catch(() => false);
    if (ok) return;
    if (Date.now() > until) {
      stopStandInServer();
      throw new Error("the stand-in server did not come up within 3 minutes");
    }
    await new Promise((r) => setTimeout(r, 1_000));
  }
}
