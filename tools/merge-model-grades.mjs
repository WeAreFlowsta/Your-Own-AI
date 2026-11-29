#!/usr/bin/env node
// Adds the results of a matrix grading run to the data the app ships
// (src-tauri/src/local_model_results.json). A report holds one line per
// graded model that begins "figure: " and carries {"kind":"model-grade"}:
// the file, its hash, how many of the harder questions were right, and
// the memory check's result. A line that carries {"kind":"memory_reply"}
// holds how the model answered from memory where it ran: kept under
// "answers", one per place, the latest report's. The places are a
// graphics card, the processor, and an Apple Silicon Mac's own graphics
// ("apple": a report from such a Mac that says "card" means this).
// A line that carries {"kind":"project_tasks"} holds how it did on the
// project tasks: kept under "project".
//
//   node tools/merge-model-grades.mjs <report.txt> [more reports]   what would change
//   node tools/merge-model-grades.mjs --write <report.txt> ...      change the data file
//   node tools/merge-model-grades.mjs --replace --write ...         let a report replace a result that differs
//
// A result belongs to a model file. Two reports of the same file should
// agree; where they do not, the difference is printed and the result in
// the data file stays unless --replace is given. Two files can share a
// name (a maker puts a new file up under the old one): the questions and
// the memory check are kept for each by its hash, in an entry of its own.
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const DATA = join(dirname(fileURLToPath(import.meta.url)), "..", "src-tauri", "src", "local_model_results.json");
const args = process.argv.slice(2);
const write = args.includes("--write");
const replace = args.includes("--replace");
const reports = args.filter((a) => !a.startsWith("--"));
if (reports.length === 0) {
  console.error("usage: node tools/merge-model-grades.mjs [--write] [--replace] <report.txt> ...");
  process.exit(2);
}

/** The grades a report holds, as the data file keeps them. */
export function gradesIn(text) {
  const out = [];
  // An Apple Silicon Mac's graphics are a place of their own.
  let appleSilicon = false;
  for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
    const at = line.indexOf("figure: {");
    if (at < 0) continue;
    let f;
    try {
      f = JSON.parse(line.slice(at + "figure: ".length));
    } catch {
      continue;
    }
    if (f.kind === "machine") {
      appleSilicon = f.os === "macos" && f.arch === "aarch64";
      continue;
    }
    if (f.kind === "memory_reply" && typeof f.model === "string" && !f.too_slow && f.asked > 0 && ["card", "apple", "processor"].includes(f.place)) {
      const place = f.place === "card" && appleSilicon ? "apple" : f.place;
      out.push({
        file: f.model,
        answers: [{ set: f.set, place, asked: f.asked, right: f.right ?? 0, bad: (f.stale ?? 0) + (f.wrong ?? 0) + (f.answered_anyway ?? 0), missed: f.missed ?? 0, refused: f.plain_refused ?? 0 }],
      });
      continue;
    }
    if (f.kind === "project_tasks" && typeof f.model === "string" && f.of > 0) {
      out.push({ file: f.model, project: { right: f.right ?? 0, of: f.of, forced: f.forced ?? 0, forced_of: f.forced_of ?? 3 } });
      continue;
    }
    if (f.kind !== "model-grade" || typeof f.file !== "string") continue;
    const entry = { file: f.file };
    if (typeof f.sha256 === "string" && f.sha256.length === 64) entry.sha256 = f.sha256;
    const q = f.questions;
    // Only a full pass of the set is a result: a run that was stopped is not.
    if (q && q.of > 0 && q.asked === q.of) entry.questions = { set: q.set, right: q.right, of: q.of };
    const m = f.memory;
    if (m && entry.sha256) entry.memory = { set: m.set, may_keep: !!m.may_keep, may_close: !!m.may_close, may_tidy: !!m.may_tidy, judge_right: m.judge_right ?? 0 };
    if (entry.questions || entry.memory) out.push(entry);
  }
  return out;
}

const same = (a, b) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);
const data = JSON.parse(readFileSync(DATA, "utf8"));
// By name: the entry answers and project results go to (the first under
// the name). By name and hash: each file's own entry.
const byFile = new Map();
const byHash = new Map();
const hashKey = (file, sha) => `${file.toLowerCase()} ${sha.toLowerCase()}`;
for (const r of data.results) {
  if (!byFile.has(r.file.toLowerCase())) byFile.set(r.file.toLowerCase(), r);
  if (r.sha256) byHash.set(hashKey(r.file, r.sha256), r);
}
const all = [...data.results];
let added = 0;
let changed = 0;
let differs = 0;
for (const path of reports) {
  for (const g of gradesIn(readFileSync(path, "utf8"))) {
    let have = (g.sha256 && byHash.get(hashKey(g.file, g.sha256))) || byFile.get(g.file.toLowerCase());
    if (g.answers) {
      // By the file's name and the place it ran; the latest report's stands.
      const entry = have ?? { file: g.file };
      if (!have) {
        byFile.set(g.file.toLowerCase(), entry);
        all.push(entry);
      }
      for (const a of g.answers) {
        const was = (entry.answers ?? []).find((x) => x.place === a.place);
        if (same(was, a)) continue;
        entry.answers = [...(entry.answers ?? []).filter((x) => x.place !== a.place), a].sort((x, y) => x.place.localeCompare(y.place));
        changed += 1;
        console.log(`answers from memory for ${g.file} on ${{ card: "a graphics card", apple: "an Apple Silicon Mac", processor: "the processor" }[a.place] ?? a.place}: right ${a.right}, bad ${a.bad}, missed ${a.missed} of ${a.asked}${was ? " (replaces an earlier result)" : ""}`);
      }
      continue;
    }
    if (g.project) {
      // By the file's name; the latest report's stands.
      const entry = have ?? { file: g.file };
      if (!have) {
        byFile.set(g.file.toLowerCase(), entry);
        all.push(entry);
      }
      if (!same(entry.project, g.project)) {
        console.log(`project tasks for ${g.file}: ${g.project.right} of ${g.project.of} right tool, ${g.project.forced} of ${g.project.forced_of} required calls${entry.project ? " (replaces an earlier result)" : ""}`);
        entry.project = g.project;
        changed += 1;
      }
      continue;
    }
    if (!have) {
      byFile.set(g.file.toLowerCase(), g);
      if (g.sha256) byHash.set(hashKey(g.file, g.sha256), g);
      all.push(g);
      added += 1;
      console.log(`new: ${g.file}: ${g.questions ? `${g.questions.right} of ${g.questions.of}` : "no questions"}; memory ${g.memory ? `keep ${g.memory.may_keep}, close ${g.memory.may_close}, replace ${g.memory.may_tidy}` : "not checked"}`);
      continue;
    }
    // Another file under the same name is another model: never merged into
    // it, kept in an entry of its own.
    if (have.sha256 && g.sha256 && have.sha256 !== g.sha256) {
      byHash.set(hashKey(g.file, g.sha256), g);
      all.push(g);
      added += 1;
      console.log(`ANOTHER FILE under the name ${g.file} (the data file has ${have.sha256.slice(0, 12)}, the report ${g.sha256.slice(0, 12)}): kept by its own hash: ${g.questions ? `${g.questions.right} of ${g.questions.of}` : "no questions"}; memory ${g.memory ? `keep ${g.memory.may_keep}, close ${g.memory.may_close}, replace ${g.memory.may_tidy}` : "not checked"}`);
      continue;
    }
    for (const part of ["questions", "memory"]) {
      if (!g[part]) continue;
      if (!have[part]) {
        have[part] = g[part];
        if (g.sha256) have.sha256 = g.sha256;
        changed += 1;
        console.log(`added ${part} for ${g.file}`);
      } else if (!same(have[part], g[part])) {
        differs += 1;
        console.log(`DIFFERS: ${g.file} ${part}: the data file has ${JSON.stringify(have[part])}, the report ${JSON.stringify(g[part])}${replace ? " (replaced)" : " (kept; --replace takes the report's)"}`);
        if (replace) {
          have[part] = g[part];
          changed += 1;
        }
      }
    }
  }
}
data.results = all.sort((a, b) => a.file.toLowerCase().localeCompare(b.file.toLowerCase()) || (a.sha256 ?? "").localeCompare(b.sha256 ?? ""));
console.log(`${added} new, ${changed} changed, ${differs} that differ; ${data.results.length} models in all`);
if (write) {
  writeFileSync(DATA, JSON.stringify(data, null, 1) + "\n");
  console.log("the data file is written");
} else {
  console.log("nothing written (give --write)");
}
