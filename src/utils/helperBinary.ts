/** Where the agent lives: the recorded install path (written when the
 *  download completes, self-healed from the installer's record), with a
 *  repo-local fallback in DEV BUILDS ONLY so development never needs the
 *  download flow. Production has no fallback - no path recorded means not
 *  installed, and the install surfaces take over. */
const DEV_BINARY_FALLBACK = import.meta.env.DEV
  ? "/home/solar/Documents/Flowsta/Projects/FlowstaAuth/your-own-ai-build/target/release/your-own-ai-build"
  : "";

export function resolveBinaryPath(): string {
  try {
    return localStorage.getItem("build-binary-path") || DEV_BINARY_FALLBACK;
  } catch {
    return DEV_BINARY_FALLBACK;
  }
}
