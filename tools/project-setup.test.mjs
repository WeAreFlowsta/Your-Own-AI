import test from "node:test";
import assert from "node:assert/strict";
import { checkChosen, checkShown } from "../src/utils/projectSetup.ts";

const setup = (o) => ({ id: "git:1", name: "p", git: false, choices: {}, level: null, check_found: null, ...o });

test("a folder of documents has no check row; a code project has one filled in", () => {
  assert.equal(checkShown(setup({})).applies, false);
  assert.deepEqual(checkShown(setup({ check_found: "npm run check" })), { applies: true, on: true, command: "npm run check" });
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
