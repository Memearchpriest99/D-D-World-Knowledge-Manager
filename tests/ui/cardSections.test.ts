// Pins the Edges and Labels open state, the Label chip rules and the focus target after a chip is removed (ticket 05).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_OPEN,
  addableLabels,
  focusAfterRemove,
  labelIdsAfterAdd,
  labelIdsAfterRemove,
  toggleOpen,
  unsortedLabelId,
} from "../../src/cardSections.ts";

test("Edges and Labels start open, and DM Secrets is not part of the open state", () => {
  assert.deepEqual(DEFAULT_OPEN, { edges: true, labels: true });
});

test("toggling a section flips only that section", () => {
  assert.deepEqual(toggleOpen(DEFAULT_OPEN, "edges"), { edges: false, labels: true });
  assert.deepEqual(toggleOpen({ edges: false, labels: true }, "edges"), { edges: true, labels: true });
  assert.deepEqual(toggleOpen(DEFAULT_OPEN, "labels"), { edges: true, labels: false });
});

test("removing a chip moves focus to the chip that takes its place, else the one before, else Add label", () => {
  assert.deepEqual(focusAfterRemove(0, 2), { kind: "chip", index: 0 });
  assert.deepEqual(focusAfterRemove(2, 2), { kind: "chip", index: 1 });
  assert.deepEqual(focusAfterRemove(0, 0), { kind: "add" });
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
