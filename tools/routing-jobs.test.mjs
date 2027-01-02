// Settings > Routing, "Where each job runs": how a choice is kept and
// what each line says (src/utils/routingJobs.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { JOBS, carriedOver, changedJobs, choiceOf, chosenLine, recommendedLine, writesFor } from "../src/utils/routingJobs.ts";

const job = (id) => JOBS.find((j) => j.id === id);
const rec = (slot) => ({ everyday: "GPT-6 Luna", hard_general: "GPT-6.3 Astra", fresh: "Grok 4.7 Search", agent: "GPT-6.3 Astra" })[slot];

test("a place wins over an online pick, and nothing set is Recommended", () => {
  assert.equal(choiceOf(null, null), "");
  assert.equal(choiceOf("", "online:gpt-6.3-astra"), "online:gpt-6.3-astra");
  assert.equal(choiceOf("server", "online:gpt-6.3-astra"), "server");
  assert.equal(choiceOf("somewhere", null), "");
});

test("this computer or the server is kept as the job's place, and the online pick is left", () => {
  assert.deepEqual(writesFor(job("hard"), "server"), { routingPlaceHard: "server" });
  assert.deepEqual(writesFor(job("lead"), "device"), { routingPlaceLead: "device" });
});

test("an online model clears the place and is kept as the pick", () => {
  assert.deepEqual(writesFor(job("hard"), "online:mistral-large-4"), { routingPlaceHard: "", routingOnlineHard: "online:mistral-large-4" });
});

test("Recommended clears both", () => {
  assert.deepEqual(writesFor(job("everyday"), ""), { routingPlaceEveryday: "", routingOnlineEveryday: "" });
  assert.deepEqual(writesFor(job("reading"), ""), { routingPlaceReading: "" });
  assert.deepEqual(writesFor(job("fresh"), ""), { routingOnlineFresh: "" });
});

test("a helper can be put on the lead's model", () => {
  assert.deepEqual(writesFor(job("hands"), "lead"), { routingPlaceHands: "lead" });
});

test("the two switches from before the list are carried into it once", () => {
  assert.deepEqual(carriedOver({ thrifty: "1", helpers: "0", lead: null, reading: null, hands: null }), {
    routingPlaceLead: "device",
    routingProjectThrifty: "0",
    routingPlaceReading: "lead",
    routingPlaceHands: "lead",
    routingProjectDeviceSubagents: "1",
  });
  // A job already chosen for is left as the person set it.
  assert.deepEqual(carriedOver({ thrifty: "1", helpers: "0", lead: "server", reading: "device", hands: null }), {
    routingProjectThrifty: "0",
    routingPlaceHands: "lead",
    routingProjectDeviceSubagents: "1",
  });
  // The defaults carry nothing.
  assert.deepEqual(carriedOver({ thrifty: null, helpers: "1", lead: null, reading: null, hands: null }), {});
});

test("the closed list counts the jobs the person set, among those shown", () => {
  assert.equal(changedJobs({ everyday: "", hard: "server", plan: "online:x" }, ["everyday", "hard"]), 1);
  assert.equal(changedJobs({}, ["everyday", "hard"]), 0);
});

test("the line under Recommended follows the dial and the plan", () => {
  const v = { entitled: true, dial: "balanced", rec, server: false };
  assert.equal(recommendedLine("everyday", v), "GPT-6 Luna online, or your own hardware when it is as good");
  assert.equal(recommendedLine("everyday", { ...v, dial: "frontier" }), "GPT-6 Luna online, or your own hardware when it is better");
  assert.equal(recommendedLine("everyday", { ...v, dial: "hard" }), "Your own hardware");
  assert.equal(recommendedLine("hard", v), "GPT-6.3 Astra, online");
  assert.equal(recommendedLine("hard", { ...v, dial: "local" }), "Your own hardware");
  assert.equal(recommendedLine("everyday", { ...v, entitled: false }), "The best model here for each question");
  assert.equal(recommendedLine("lead", { ...v, entitled: false, server: true }), "The stronger of this computer and your server");
});

test("reviewing changes can be put on this computer, the server or an online model", () => {
  assert.deepEqual(writesFor(job("review"), "device"), { routingPlaceReview: "device" });
  assert.deepEqual(writesFor(job("review"), "online:x"), { routingPlaceReview: "", routingOnlineReview: "online:x" });
  assert.match(recommendedLine("review", { entitled: false, dial: "balanced", rec, server: false }), /else the same one afresh/);
  // A plan changes nothing: a check stays here until an online model is chosen for it.
  assert.equal(recommendedLine("review", { entitled: true, dial: "frontier", rec, server: false }), recommendedLine("review", { entitled: false, dial: "balanced", rec, server: false }));
  assert.match(chosenLine(job("review"), "online:x"), /sent/);
});

test("the line under a choice says what happens when the server stops", () => {
  assert.equal(chosenLine(job("hands"), "server"), "If the server stops answering, the lead takes over");
  assert.equal(chosenLine(job("lead"), "server"), "If the server stops answering, this computer leads when it can");
  assert.equal(chosenLine(job("hard"), "server"), "If the server stops answering, this computer answers");
  assert.equal(chosenLine(job("hard"), "device"), "Free and private");
});
