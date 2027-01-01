import test from "node:test";
import assert from "node:assert/strict";
import { checkChosen, checkShown, withChoice } from "../src/utils/projectSetup.ts";

const setup = (o) => ({ id: "git:1", name: "p", git: false, choices: {}, level: null, check_found: null, check_agreed: false, ...o });

test("a folder of documents has no check row; a code project has one filled in", () => {
  assert.equal(checkShown(setup({})).applies, false);
  assert.deepEqual(checkShown(setup({ check_found: "npm run check", check_agreed: true })), { applies: true, on: true, command: "npm run check" });
  assert.deepEqual(checkShown(setup({ git: true })), { applies: true, on: false, command: "" });
});

test("the person's own command stands in for the one found, and off stays off", () => {
  const s = setup({ check_found: "npm run check", choices: { check: { on: false, command: "npm test" } } });
  assert.deepEqual(checkShown(s), { applies: true, on: false, command: "npm test" });
});

test("only a command of the person's own is kept", () => {
  const s = setup({ check_found: "npm run check" });
  assert.deepEqual(checkChosen(s, true, " npm test "), { on: true, command: "npm test" });
  assert.deepEqual(checkChosen(s, true, "npm run check"), { on: true });
  assert.deepEqual(checkChosen(s, true, ""), { on: true }, "emptied: back to what is found");
});

test("the check found is off until the person said yes on this computer", () => {
  const found = { check_found: "npm run check" };
  assert.deepEqual(checkShown(setup(found)), { applies: true, on: false, command: "npm run check" });
  assert.equal(checkShown(setup({ ...found, choices: { check: { on: true } } })).on, false, "turned on on another device");
  assert.equal(checkShown(setup({ ...found, choices: { check: { on: true, command: "npm test" } } })).on, true, "their own");
  assert.equal(checkShown(setup({ git: true, choices: { check: { on: true } } })).on, true, "nothing found: the line to write one in");
  assert.equal(checkShown(setup({ ...found, check_agreed: true, choices: { check: { on: false } } })).on, false);
});

test("turning the found check on shows it on at once; a command of their own is no yes to the found one", () => {
  const s = setup({ check_found: "npm run check" });
  const on = withChoice(s, "check", checkChosen(s, true, "npm run check"));
  assert.deepEqual(checkShown(on), { applies: true, on: true, command: "npm run check" });
  assert.equal(withChoice(s, "check", { on: true, command: "npm test" }).check_agreed, false);
  assert.equal(withChoice(s, "ask", { push: true }).check_agreed, false);
});
