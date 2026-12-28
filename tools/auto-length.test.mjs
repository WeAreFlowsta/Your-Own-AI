// Auto response length: the size a question gets from its own words.
import test from "node:test";
import assert from "node:assert/strict";
import { autoSize, autoSizeAsk, detailedQuickAsk, lengthAsk, getDispositionPrompt } from "../src/utils/responseLengthPrompts.ts";
import { lengthSetting, responseLengthOptions, getResponseLengthName } from "../src/data/response-lengths.ts";

const size = (q, want) => assert.equal(autoSize(q), want, q);

test("small talk and a quick fact are brief", () => {
  for (const q of ["hey, how's it going?", "thanks!", "good morning", "what's the capital of Australia?", "who wrote Pride and Prejudice?", "when did the Berlin Wall fall?", "how many moons does Mars have?", "is a tomato a fruit?", "which planet is the largest?"]) size(q, "brief");
});

test("how and why get a few paragraphs", () => {
  for (const q of ["why is the sky blue?", "how is cheese made?", "what causes the tides?", "why do cats purr", "should I learn Rust or Go first?", "what should I make for dinner with chicken and rice?"]) size(q, "medium");
});

test("explain, compare, advise and teach get a full answer", () => {
  for (const q of ["explain how vaccines train the immune system", "what's the difference between a Roth and a traditional IRA?", "compare heat pumps with gas boilers", "how do heat pumps work?", "tell me about the history of the bicycle", "what are the pros and cons of renting?", "how do I get better at public speaking?", "walk me through setting up a budget"]) size(q, "full");
});

test("a length asked for in the message is left to the message", () => {
  for (const q of ["briefly, why is the sky blue?", "explain quantum tunnelling in two sentences", "give me a detailed answer: who wrote Hamlet?", "why is the sky blue? in 50 words", "tl;dr how do heat pumps work"]) size(q, null);
});

test("what the rules do not know gets no size", () => {
  for (const q of ["", "   ", "the ferry timetable for Tuesday", "¿por qué el cielo es azul?", "warum ist der Himmel blau?", "write a haiku about rain"]) size(q, null);
  size(`${"word ".repeat(61)}why?`, null);
});

test("a word inside another word is not a rule", () => {
  size("showcase the whyte museum", null);
  size("the vsync setting", null);
});

test("the line beside the question", () => {
  assert.equal(autoSizeAsk("the ferry timetable for Tuesday"), "");
  assert.match(autoSizeAsk("who wrote Hamlet?"), /^\n\n\(Length for this one: short\./);
  assert.match(autoSizeAsk("why is the sky blue?"), /a few short paragraphs/);
  assert.match(autoSizeAsk("compare tea and coffee"), /a fuller answer/);
});

test("stored values: the old default and Balanced are Auto, a chosen Short is Short", () => {
  assert.equal(lengthSetting("conversational"), "balanced");
  assert.equal(lengthSetting("balanced"), "balanced");
  assert.equal(lengthSetting(undefined), "balanced");
  assert.equal(lengthSetting("brief"), "balanced");
  assert.equal(lengthSetting("short"), "short");
  assert.equal(lengthSetting("thorough"), "thorough");
  assert.deepEqual(responseLengthOptions.map((o) => o.name), ["Auto", "Short", "Detailed"]);
  assert.equal(getResponseLengthName("conversational"), "Auto");
  assert.equal(getResponseLengthName("short"), "Short");
});

test("Auto's instructions are the same for every question, and Auto and Short close on no question of their own", () => {
  assert.equal(getDispositionPrompt("balanced"), getDispositionPrompt("conversational"));
  for (const id of ["balanced", "short"]) assert.match(getDispositionPrompt(id), /Do not end a reply with a question of your own/);
  assert.doesNotMatch(getDispositionPrompt("balanced") + getDispositionPrompt("short"), /conversational/i);
});

test("Detailed says a quick question is quick, and nothing for any other", () => {
  assert.match(detailedQuickAsk("what's the capital of Australia?"), /quick question/);
  assert.equal(detailedQuickAsk("how do heat pumps work?"), "");
  assert.equal(detailedQuickAsk("give me a detailed answer: who wrote Hamlet?"), "");
  assert.equal(lengthAsk("thorough", "who wrote Hamlet?"), detailedQuickAsk("who wrote Hamlet?"));
  assert.equal(lengthAsk("balanced", "why is the sky blue?"), autoSizeAsk("why is the sky blue?"));
  assert.equal(lengthAsk("short", "who wrote Hamlet?"), "");
  assert.equal(lengthAsk("more-detail", "who wrote Hamlet?"), "");
});
