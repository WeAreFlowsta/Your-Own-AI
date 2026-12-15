// A coded failure from the online service is said in plain words, never
// shown as raw JSON: here the reply that was all thinking and no answer,
// as the service sends it in a stream and as a whole answer.
import test from "node:test";
import assert from "node:assert/strict";
import { providerErrorCode, providerErrorText, FALLBACK_CODES } from "../src/utils/onlineErrors.ts";

const body = '{"error":{"message":"The model used its whole allowance thinking and wrote no answer.","code":"provider_empty_reply","retryable":false,"provider":"google"}}';

test("a reply that was all thinking is said plainly", () => {
  assert.equal(providerErrorCode(body), "provider_empty_reply");
  assert.match(providerErrorText(`Error: ${body}`), /wrote no answer/);
  // The same text when the JSON arrives escaped inside another string.
  assert.equal(providerErrorCode(JSON.stringify(body)), "provider_empty_reply");
});

test("it does not move the turn to another model by itself", () => {
  assert.equal(FALLBACK_CODES.has("provider_empty_reply"), false);
});

test("an error that is not a coded one is left alone", () => {
  assert.equal(providerErrorText("connection reset"), null);
});
