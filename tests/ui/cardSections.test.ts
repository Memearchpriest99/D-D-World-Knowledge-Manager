// Pins the index card's section order, the Edges and Labels collapse state, and the Label chip rules (ticket 05).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_COLLAPSE,
  addableLabels,
  cardSectionOrder,
  labelIdsAfterAdd,
  labelIdsAfterRemove,
  toggleCollapse,
  unsortedLabelId,
} from "../../src/cardSections.ts";

test("the card's sections run Title, Hook, Traits, nudge, Edges, Labels, DM Secrets, Delete", () => {
  assert.deepEqual(cardSectionOrder(false), ["title", "hook", "traits", "nudge", "edges", "labels", "secrets", "delete"]);
});

test("a Session Log Node adds its Session Log section after the nudge and before Edges", () => {
  assert.deepEqual(cardSectionOrder(true), [
    "title",
    "hook",
    "traits",
    "nudge",
    "sessionLog",
    "edges",
    "labels",
    "secrets",
    "delete",
  ]);
});

test("Edges and Labels start open, and DM Secrets is not part of the collapse state", () => {
  assert.deepEqual(DEFAULT_COLLAPSE, { edges: true, labels: true });
});

test("toggling a section flips only that section", () => {
  assert.deepEqual(toggleCollapse(DEFAULT_COLLAPSE, "edges"), { edges: false, labels: true });
  assert.deepEqual(toggleCollapse({ edges: false, labels: true }, "edges"), { edges: true, labels: true });
  assert.deepEqual(toggleCollapse(DEFAULT_COLLAPSE, "labels"), { edges: true, labels: false });
});

test("the built-in Unsorted Label is found by name and built-in flag", () => {
  const labels = [
    { id: 1, name: "Unsorted", builtin: true },
    { id: 2, name: "Planet", builtin: true },
    { id: 9, name: "unsorted", builtin: false },
  ];
  assert.equal(unsortedLabelId(labels), 1);
  assert.equal(unsortedLabelId([{ id: 2, name: "Planet", builtin: true }]), null);
});

test("adding a Label keeps the Node's others and never repeats one", () => {
  assert.deepEqual(labelIdsAfterAdd([1, 2], 3), [1, 2, 3]);
  assert.deepEqual(labelIdsAfterAdd([1, 2], 2), [1, 2]);
});

test("removing one of several Labels keeps the rest", () => {
  assert.deepEqual(labelIdsAfterRemove([1, 2, 3], 2, 1), [1, 3]);
});

test("removing the last Label leaves the Node on Unsorted", () => {
  assert.deepEqual(labelIdsAfterRemove([2], 2, 1), [1]);
});

test("removing the last Label with no Unsorted to fall back to leaves the set empty for the engine to refuse", () => {
  assert.deepEqual(labelIdsAfterRemove([2], 2, null), []);
});

test("removing Unsorted when it is the only Label keeps it", () => {
  assert.deepEqual(labelIdsAfterRemove([1], 1, 1), [1]);
});

test("the Add label list offers only the Labels the Node does not have", () => {
  const labels = [
    { id: 1, name: "Unsorted", builtin: true },
    { id: 2, name: "Planet", builtin: true },
    { id: 3, name: "Harbour Guild", builtin: false },
  ];
  assert.deepEqual(
    addableLabels(labels, [2]).map((l) => l.name),
    ["Unsorted", "Harbour Guild"],
  );
});
