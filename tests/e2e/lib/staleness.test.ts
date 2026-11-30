import { test } from "node:test";
import assert from "node:assert/strict";
import { isStale } from "./staleness.ts";

test("a missing output is stale", () => {
  assert.equal(isStale(null, [1, 2]), true);
});

test("an output older than any input is stale, a newer output is not", () => {
  assert.equal(isStale(10, [5, 11]), true);
  assert.equal(isStale(10, [5, 9]), false);
  assert.equal(isStale(10, []), false);
});
