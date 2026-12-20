// Pins the Needs detail list and the assistant's provisional note (ADR 0030): the list shows exactly the Nodes it is
// given, in order, with plain words when there are none; the note names every provisional Node and says nothing
// when there are none.
import { test } from "node:test";
import assert from "node:assert/strict";
import { needsDetailView, provisionalNote } from "../../src/needsDetail.ts";

test("an empty World shows the empty message and no rows", () => {
  assert.deepEqual(needsDetailView([]), {
    items: [],
    emptyMessage: "Nothing is marked Needs detail.",
  });
});

test("the list shows the Nodes it is given, in order, with no empty message", () => {
  const nodes = [
    { id: 4, title: "The god of storms" },
    { id: 9, title: "The hidden relic" },
  ];
  assert.deepEqual(needsDetailView(nodes), { items: nodes, emptyMessage: null });
});

test("no note when the answer rests on no provisional Node", () => {
  assert.equal(provisionalNote([]), null);
});

test("the note names one provisional Node in the singular", () => {
  const note = provisionalNote([{ id: 4, title: "The god of storms" }]);
  assert.equal(
    note,
    "This answer rests on The god of storms, which is marked Needs detail: a provisional entry, not settled lore.",
  );
});

test("the note names every provisional Node in the plural", () => {
  const note = provisionalNote([
    { id: 4, title: "The god of storms" },
    { id: 9, title: "The hidden relic" },
  ]);
  assert.equal(
    note,
    "This answer rests on The god of storms, The hidden relic, which are marked Needs detail: provisional entries, not settled lore.",
  );
});
