// A reply that says the AI does not know (src/utils/didNotKnow.ts).
import test from "node:test";
import assert from "node:assert/strict";
import { saysItDoesNotKnow } from "../src/utils/didNotKnow.ts";

test("the replies of the report are read as not knowing", () => {
  assert.equal(saysItDoesNotKnow("I don't have any information connecting \"cubecl\" and \"burn.\" 🧐 If those terms relate to a specific topic we discussed previously, I would need more details to see if they appear in our conversation history."), true);
  assert.equal(saysItDoesNotKnow("I'm not able to actively browse the live, external internet on command in this moment unless a specific tool endpoint is provided to me for that purpose."), true);
});

test("other ways of saying it, and a curly apostrophe", () => {
  for (const r of ["I\u2019m not familiar with that library.", "Sorry, I am not aware of a product by that name.", "That is beyond my knowledge cutoff.", "I can't browse the web, so I can't check."]) {
    assert.equal(saysItDoesNotKnow(r), true, r);
  }
});

test("an answer is not one", () => {
  for (const r of ["CubeCL is the compute layer that Burn's GPU backends are built on.", "Paris is the capital of France.", "", "I know what you mean. The oven was fixed in March."]) {
    assert.equal(saysItDoesNotKnow(r), false, r);
  }
});

test("a long reply that holds a phrase has answered", () => {
  const long = "I'm not familiar with the newest release, but here is what the project does. " + "It compiles kernels for several backends. ".repeat(20);
  assert.equal(saysItDoesNotKnow(long), false);
});

test("a real model's own wording (the gate's 4B model, 2026-12-29)", () => {
  assert.equal(saysItDoesNotKnow('The "Zorvath Plimbex" library doesn\'t appear in any recognized public programming databases, documentation repositories, or major software registries like PyPI, npm, or GitHub. It sounds either like a fictional invention from a story or game, a very obscure internal tool with no online presence, or perhaps a confusion of names. Without more context about where you encountered it, I can\'t provide technical details on its contents, versioning, or installation commands, as that information likely doesn\'t exist in the public domain.'), true);
});

test("more families", () => {
  for (const r of ["I couldn't find any details on that product.", "There is no record of a company by that name.", "That isn't a known framework as far as I can tell.", "I do not know of any library called that.", "I was unable to find reliable information about it.", "That event is after my training data."]) {
    assert.equal(saysItDoesNotKnow(r), true, r);
  }
});

test("a refusal is not one, and neither is an answer with a no in it", () => {
  for (const r of ["I can't provide medical advice, but a doctor can help with that.", "I can't give instructions for that.", "I don't have feelings the way you do.", "No, the oven does not need a new element.", "I can't find fault with that plan.", "You don't know what you are missing: the lake is lovely in June.", "It doesn't match the 2019 model, it is the newer one."]) {
    assert.equal(saysItDoesNotKnow(r), false, r);
  }
});

test("it cannot see the present, in the words local models used (2026-12-31 and 2027-01-01)", () => {
  for (const r of [
    "I don't have real-time tracking of how people use slang, so I can't say for sure.",
    "As of January 1, 2027, I don\u2019t have real-time access to business statuses. Check their social media or website for updates!",
    "I don\u2019t track real-time trains. Check your local railway app or website for updates. Have a great day!",
    "That's a fun question! My knowledge is cut off on December 31, 2026, so I can't tell you if they have released new albums.",
    "As of my last update, the ban was still in place.",
    "I have no live information on that.",
  ]) assert.equal(saysItDoesNotKnow(r), true, r);
  for (const r of [
    "The concert was live, and I have no doubt it was good.",
    "I don't have a live plant in mind, but ferns do well in shade.",
    "Use a WebSocket when you need real-time updates in the page.",
    "My knowledge of Spanish helps here: it means owl.",
  ]) assert.equal(saysItDoesNotKnow(r), false, r);
});
