// The free keyword gates in front of the report/code judge and the routing
// task: a word counts at the start of a word, never inside another one.
import { test } from "node:test";
import assert from "node:assert/strict";
import { CODE_KW, MATH_KW, REASONING_KW, hasKeyword, isNewPlainQuestion } from "../src/utils/routingKeywords.ts";

const ANY = [...CODE_KW, ...MATH_KW, ...REASONING_KW];

test("a plain question is not read as code by a word inside a word", () => {
  for (const q of [
    "In one sentence, what is the capital of France?",
    "How many digits are in a phone number?",
    "Can I trust this source?",
    "Is rapid weight loss safe?",
    "Who wrote Pride and Prejudice?",
    "Which planet is known as the red planet?",
  ]) {
    assert.equal(hasKeyword(q, CODE_KW), false, q);
  }
});

test("code words still count, plural and longer forms included", () => {
  for (const q of [
    "Is there an API for that?",
    "list the APIs we call",
    "there are bugs in my script",
    "help me with debugging",
    "push it to GitHub",
    "(python) why does this fail",
    "fix this: it throws an exception",
    "write it in C++",
  ]) {
    assert.equal(hasKeyword(q, CODE_KW), true, q);
  }
});

test("the math and reasoning lists keep their words", () => {
  assert.equal(hasKeyword("what is the probability of two sixes", MATH_KW), true);
  assert.equal(hasKeyword("compare the two plans step by step", REASONING_KW), true);
  assert.equal(hasKeyword("What colour is the sky on a clear day?", ANY), false);
});

test("after a report, a short question that leans on nothing is a new plain question", () => {
  for (const q of [
    "How many days are there in a leap year?",
    "What is the boiling point of water at sea level in Celsius?",
    "Who wrote Pride and Prejudice?",
    "What is 12 times 12?",
    "Which planet is known as the red planet?",
  ]) {
    assert.equal(isNewPlainQuestion(q), true, q);
  }
});

test("anything that could lean on the report still goes to the judge", () => {
  for (const q of [
    "Can you go deeper on the second section?",
    "What about the costs?",
    "Why is that?",
    "Could you make it shorter?",
    "expand that",
    "And for Germany?",
    "Is this still true in 2026?",
    "What does the third part mean for a small company with fewer than ten people and no office of its own, in plain words please?",
  ]) {
    assert.equal(isNewPlainQuestion(q), false, q);
  }
});
