// Who is recommended what. Every recommendation in the app comes from one
// order (rankPicks in src/data/recommended-models.ts): where a model runs,
// then the app's own grade for the job. This check runs that order over the
// real catalog and the real grades (scripts/catalog-grades.json, written by a
// Rust test) for a set of example computers, and holds the first model each
// one is given to the table below. A catalog or grade change that moves a
// first pick fails the build until the table is changed on purpose.
//
// The fit here is a plain stand-in for the app's grader (which reads the real
// machine): on the card when the file plus 1.5 GB fits its memory, a split
// model with a card, else the processor when minRAM fits; a file measured on
// the reference 4 GB card counts as running on a card.
// `node scripts/check-model-picks.mjs --print` shows every pick.
import { readFileSync } from 'node:fs';
import { modelFamilies, rankPicks, picksFor, isMoeVariant, getModality, MEASURED_SPEED, agentCompanionPick, doesAgentWork, projectDoorPick } from '../src/data/recommended-models.ts';

const grades = JSON.parse(readFileSync(new URL('./catalog-grades.json', import.meta.url), 'utf8'));
const MACHINES = [
  { name: '8 GB, no card', ram: 8, vram: 0 },
  { name: '16 GB, no card', ram: 16, vram: 0 },
  { name: '16 GB, 4 GB card', ram: 16, vram: 4 },
  { name: '16 GB, 8 GB card', ram: 16, vram: 8 },
  { name: '32 GB, 16 GB card', ram: 32, vram: 16 },
  { name: '64 GB, 24 GB card', ram: 64, vram: 24 },
];
// The first model a new person is given, per example computer.
const FIRST = {
  '8 GB, no card': 'gemma-4',
  '16 GB, no card': 'gemma-4',
  '16 GB, 4 GB card': 'gemma-4',
  '16 GB, 8 GB card': 'gemma-4',
  '32 GB, 16 GB card': 'qwen-3.6',
  '64 GB, 24 GB card': 'qwen-3.8',
};

// What the welcome step says about agent work, per example computer (given
// room on the drive): 'same' = the first model does it, a family id = that
// model is offered beside the first, 'none' = nothing is said.
const AGENT = {
  '8 GB, no card': 'none',
  '16 GB, no card': 'none',
  '16 GB, 4 GB card': 'none',
  '16 GB, 8 GB card': 'ornith-1',
  '32 GB, 16 GB card': 'same',
  '64 GB, 24 GB card': 'same',
};

// The model offered for download at a project's door, per example
// computer, when only the first model is installed ('none' = the line says
// no offline model that runs projects fits).
const DOOR = {
  '8 GB, no card': 'none',
  '16 GB, no card': 'none',
  '16 GB, 4 GB card': 'none',
  '16 GB, 8 GB card': 'ornith-1',
  '32 GB, 16 GB card': 'ornith-1',
  '64 GB, 24 GB card': 'ornith-1',
};

function modesFor(m) {
  const modes = {};
  for (const f of modelFamilies) for (const v of f.variants) {
    // A file measured on the reference 4 GB card runs on any card that size or larger.
    const mode = m.vram > 0 && (v.size + 1.5 <= m.vram || (m.vram >= 4 && MEASURED_SPEED[v.filename]?.gpu)) ? 'gpu'
      : m.vram > 0 && isMoeVariant(v) && v.minRAM <= m.ram ? 'moe-split'
      : v.minRAM <= m.ram ? 'cpu' : 'too-big';
    // Room for a project: wholly on the card with the larger window counted
    // (the app's grader adds 0.25 GB to its own stand-in).
    const project = mode === 'gpu' && v.size + 1.75 <= m.vram;
    modes[v.filename] = { mode, fit: 'green', grades: grades[v.filename], project };
  }
  return modes;
}
const general = (p) => !p.variant.filename.toLowerCase().includes('medgemma');
const best = (match, modes, grade, opts) => rankPicks(picksFor(modelFamilies.filter(match), modes).filter(general), modes, grade, opts)[0];
const show = (p, modes, grade) => p ? `${p.family.id} ${p.variant.parameterCount} (${p.variant.size} GB, ${modes[p.variant.filename].mode}, grade ${modes[p.variant.filename].grades?.[grade]})` : 'none';

const print = process.argv.includes('--print');
const wrong = [];
for (const f of modelFamilies) for (const v of f.variants) if (!grades[v.filename]) wrong.push(`${v.filename} has no grade: run UPDATE_CATALOG_GRADES=1 cargo test --lib catalog_grades_file`);
for (const m of MACHINES) {
  const modes = modesFor(m);
  const first = best((f) => f.recommended, modes, 'overall', { firstLaunch: true });
  if (print) {
    console.log(`\n${m.name}`);
    console.log(`  first model:   ${show(first, modes, 'overall')}`);
    console.log(`  everyday chat: ${show(best((f) => f.capabilities.includes('chat'), modes, 'overall'), modes, 'overall')}`);
    console.log(`  agent work:    ${show(best((f) => f.capabilities.includes('agentic'), modes, 'agent'), modes, 'agent')}`);
    console.log(`  images:        ${show(best((f) => getModality(f).in.includes('vision'), modes, 'vision'), modes, 'vision')}`);
  }
  if (first?.family.id !== FIRST[m.name]) wrong.push(`${m.name}: the first model is ${first?.family.id ?? 'none'}, the table says ${FIRST[m.name]}`);
  const beside = first && !doesAgentWork(first.variant, modes) ? agentCompanionPick(first.family.id, modes) : null;
  const agent = first && doesAgentWork(first.variant, modes) ? 'same' : beside ? beside.family.id : 'none';
  if (print) console.log(`  at the start, for agent work: ${agent === 'same' ? 'the first model does it' : beside ? show(beside, modes, 'agent') : 'nothing offered'}`);
  // At a project's door with only the first model installed and it cannot
  // run the project: the model the line offers to download.
  const door = projectDoorPick(modes, new Set(first ? [first.variant.filename] : []));
  if (print) console.log(`  at a project's door:          ${door ? show(door, modes, 'agent') : 'no model to offer'}`);
  if ((door?.family.id ?? 'none') !== DOOR[m.name]) wrong.push(`${m.name}: at a project's door the offer is ${door?.family.id ?? 'none'}, the table says ${DOOR[m.name]}`);
  if (agent !== AGENT[m.name]) wrong.push(`${m.name}: at the start, agent work is ${agent}, the table says ${AGENT[m.name]}`);
}
if (wrong.length) { console.error('check-model-picks:\n  ' + wrong.join('\n  ')); process.exit(1); }
if (!print) console.log(`check-model-picks: ${MACHINES.length} example computers get the first model, the agent model and the offer at a project door the table names`);
