// Pins how a write moves the World revision and how late revision reports are ignored.
import { test } from "node:test";
import assert from "node:assert/strict";
import { revisionAfterWrite } from "../../src/revision.ts";

test("a write moves the revision to the value the engine reports", () => {
  assert.equal(revisionAfterWrite(4, 5), 5);
});

test("a write whose revision cannot be read still moves the revision on, so every view reloads", () => {
  assert.equal(revisionAfterWrite(4, null), 5);
});

test("a late revision report never moves the revision backwards", () => {
  assert.equal(revisionAfterWrite(7, 6), 7);
});
