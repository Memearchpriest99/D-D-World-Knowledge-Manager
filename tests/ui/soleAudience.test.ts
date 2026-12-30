// Pins what the delete confirmation says about the facts that only the Node knows (ADR 0034, known-by ticket 08): they
// will be known to nobody, and the DM is told how many. Pure: no React, no invoke.
import { test } from "node:test";
import assert from "node:assert/strict";
import { soleKnowerText } from "../../src/soleAudience.ts";

test("the delete confirmation says how many facts will be known to nobody", () => {
  assert.equal(soleKnowerText(1), "1 fact that only this Node knows will be known to nobody.");
  assert.equal(soleKnowerText(2), "2 facts that only this Node knows will be known to nobody.");
  assert.equal(soleKnowerText(14), "14 facts that only this Node knows will be known to nobody.");
});

test("it says nothing when there are none", () => {
  assert.equal(soleKnowerText(0), "");
});
