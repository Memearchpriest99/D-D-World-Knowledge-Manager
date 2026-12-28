// Pins the "View as" pure rules (ADR 0028, ticket 02): what a query asks for, when ghosting applies, and the hidden count.
import { test } from "node:test";
import assert from "node:assert/strict";
import { asOfParam, type AsOfPreference } from "../../src/asOf.ts";
import {
  answerForView,
  audienceParam,
  DM_EVERYTHING,
  ghostingActive,
  hiddenChipLabel,
  hiddenCount,
  viewActive,
  viewKey,
  viewerKey,
} from "../../src/viewAs.ts";

const JUNE_1 = { year: 1000, month: 6, day: 1 };

// What a canvas query asks the engine for: the date and the Audience, each only when hiding.
function viewQuery(date: typeof JUNE_1 | null, view: number | null, preference: AsOfPreference) {
  return { asOf: asOfParam(date, preference), audience: audienceParam(view, preference) };
}

test("the default view is DM (everything) and asks the engine for nothing", () => {
  assert.equal(DM_EVERYTHING, null);
  assert.deepEqual(viewQuery(null, DM_EVERYTHING, "hidden"), { asOf: null, audience: null });
  assert.equal(viewActive(null, DM_EVERYTHING), false);
});

test("hiding sends the Audience and the date to the engine, so the query leaves them out", () => {
  assert.equal(audienceParam(7, "hidden"), 7);
  assert.deepEqual(viewQuery(JUNE_1, 7, "hidden"), { asOf: JUNE_1, audience: 7 });
  assert.equal(ghostingActive(JUNE_1, 7, "hidden"), false);
});

test("ghosting asks for everything, so the canvas can fade what the engine names as hidden", () => {
  assert.equal(audienceParam(7, "ghosted"), null);
  assert.deepEqual(viewQuery(JUNE_1, 7, "ghosted"), { asOf: null, audience: null });
  assert.equal(ghostingActive(null, 7, "ghosted"), true);
  assert.equal(ghostingActive(JUNE_1, DM_EVERYTHING, "ghosted"), true);
});

test("with DM (everything) and no date, ghosting has nothing to fade", () => {
  assert.equal(ghostingActive(null, DM_EVERYTHING, "ghosted"), false);
  assert.equal(ghostingActive(null, DM_EVERYTHING, "hidden"), false);
});

test("a date alone is a view on, with or without an Audience", () => {
  assert.equal(viewActive(JUNE_1, DM_EVERYTHING), true);
  assert.deepEqual(viewQuery(JUNE_1, DM_EVERYTHING, "hidden"), { asOf: JUNE_1, audience: null });
});

test("the hidden count is the Nodes and Edges the view leaves out, and zero when there is no set", () => {
  assert.equal(hiddenCount(null), 0);
  assert.equal(hiddenCount({ nodeIds: [3, 4], edgeIds: [9] }), 3);
  assert.equal(hiddenCount({ nodeIds: [], edgeIds: [] }), 0);
});

test("the N hidden chip shows only while a view is on, and counts what the engine left out", () => {
  assert.equal(hiddenChipLabel(null, DM_EVERYTHING, null), null);
  assert.equal(hiddenChipLabel(null, 7, { nodeIds: [1], edgeIds: [2, 3] }), "3 hidden");
  assert.equal(hiddenChipLabel(JUNE_1, DM_EVERYTHING, { nodeIds: [], edgeIds: [] }), "0 hidden");
});

test("the view key changes with the date, the Audience and the preference", () => {
  const base = viewKey(JUNE_1, 7, "hidden");
  assert.notEqual(base, viewKey(JUNE_1, 8, "hidden"));
  assert.notEqual(base, viewKey(JUNE_1, 7, "ghosted"));
  assert.notEqual(base, viewKey(null, 7, "hidden"));
  assert.equal(viewKey(null, DM_EVERYTHING, "hidden"), viewKey(null, null, "hidden"));
});

test("an answer is drawn only for the View it was asked for, so an old View never stays on screen", () => {
  const before = viewerKey(4, "hidden");
  const after = viewerKey(5, "hidden");
  const answer = { view: before, data: ["Silas"] };
  assert.deepEqual(answerForView(answer, before), ["Silas"]);
  assert.equal(answerForView(answer, after), null, "a new View draws nothing until its own answer arrives");
  assert.equal(answerForView(null, before), null);
});

test("the viewer changes with the Audience, and with the preference only while there is one", () => {
  assert.notEqual(viewerKey(7, "hidden"), viewerKey(8, "hidden"));
  assert.notEqual(viewerKey(7, "hidden"), viewerKey(DM_EVERYTHING, "hidden"));
  assert.notEqual(viewerKey(7, "ghosted"), viewerKey(7, "hidden"), "a ghosted answer holds what hiding leaves out");
  assert.equal(viewerKey(DM_EVERYTHING, "ghosted"), viewerKey(DM_EVERYTHING, "hidden"));
});
