// A personality's line on answering a greeting ("To "how are you" ...") is
// given only when the person's message is a greeting. This holds the pieces
// of that to each other:
//  - every bundled personality has the line where the rule can find it, and
//    with the line taken out no "how are you" is left in its text;
//  - the app's rule (src/utils/personaGreeting.ts) and the endpoint's
//    (src-tauri/src/persona_greeting.rs) know the same greetings.
import { readFileSync } from "node:fs";

const fail = (m) => {
  console.error(`check-greeting-line: ${m}`);
  process.exitCode = 1;
};

const ts = readFileSync("src/utils/personaGreeting.ts", "utf8");
const rs = readFileSync("src-tauri/src/persona_greeting.rs", "utf8");
const lineSource = ts.match(/export const GREETING_LINE = \/(.+)\/gi;/);
if (!lineSource) fail("GREETING_LINE was not found in personaGreeting.ts");
const GREETING_LINE = new RegExp(lineSource ? lineSource[1] : "$^", "gi");

// Every bundled personality.
const archetypes = readFileSync("src/data/bundled-archetypes.ts", "utf8");
const templates = [...archetypes.matchAll(/"systemPromptTemplate":\s*("(?:[^"\\]|\\.)*")/g)].map((m) => JSON.parse(m[1]));
if (templates.length === 0) fail("no personality templates were read");
templates.forEach((text, i) => {
  const lines = text.match(GREETING_LINE) ?? [];
  if (lines.length !== 1) fail(`personality ${i + 1} has ${lines.length} greeting lines (wanted 1)`);
  const without = text.replace(GREETING_LINE, "");
  if (/how are you/i.test(without)) fail(`personality ${i + 1} still mentions "how are you" with its greeting line taken out`);
});

// The same greetings on both sides.
const words = (source, name, open, close) => {
  const at = source.indexOf(name);
  if (at < 0) return null;
  const body = source.slice(source.indexOf(open, at) + 1, source.indexOf(close, at));
  return [...body.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
};
const tsList = (name) => (ts.match(new RegExp(`const ${name} = "([^"]+)";`))?.[1] ?? "").split("|").filter(Boolean).sort();
for (const name of ["OPENERS", "ASKS"]) {
  const a = tsList(name);
  const b = (words(rs, `const ${name}:`, "= [", "];") ?? []).sort();
  if (a.length === 0 || JSON.stringify(a) !== JSON.stringify(b)) fail(`${name} differ between the app and the endpoint: ${JSON.stringify(a)} | ${JSON.stringify(b)}`);
}

if (!process.exitCode) console.log(`greeting line: ok (${templates.length} personalities)`);
