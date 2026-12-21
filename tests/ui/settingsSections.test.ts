// Pins the settings dialog's sections for a World screen and the start screen, and how a Label filter request
// moves the Node list's Label filter (ticket 02).
import { test } from "node:test";
import assert from "node:assert/strict";
import { labelFilterAfter, settingsSections } from "../../src/settingsSections.ts";

test("a World screen offers every settings section, in dialog order", () => {
  assert.deepEqual(settingsSections(true), ["tiers", "ai", "diagnostics", "licences", "labels", "calendar", "summaries", "shortcuts"]);
});

test("the start screen offers only AI and GPU, Diagnostics and Licences", () => {
  assert.deepEqual(settingsSections(false), ["ai", "diagnostics", "licences"]);
});

test("a Label filter request sets the filter, whatever it was", () => {
  assert.equal(labelFilterAfter(null, { labelId: 4 }), 4);
  assert.equal(labelFilterAfter(7, { labelId: 4 }), 4);
  assert.equal(labelFilterAfter(4, { labelId: null }), null);
});

test("a deleted Label clears the filter only when it was the filter", () => {
  assert.equal(labelFilterAfter(4, { labelId: null, ifLabelId: 4 }), null);
  assert.equal(labelFilterAfter(7, { labelId: null, ifLabelId: 4 }), 7);
  assert.equal(labelFilterAfter(null, { labelId: null, ifLabelId: 4 }), null);
});
