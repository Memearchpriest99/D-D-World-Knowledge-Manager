// Pins the Tier settings model: Tier order, unassigned Labels and move descriptions.
import { test } from "node:test";
import assert from "node:assert/strict";
import { groupLabelsByTier, moveMessage, tierIdFor } from "../../src/tiers.ts";

test("each Label sits in the Tier the engine reports, Tiers in height order", () => {
  const tiers = [
    { id: 2, name: "City", position: 4, colour_slot: 4, labels: [{ id: 11, name: "City" }] },
    { id: 1, name: "Country/Kingdom", position: 3, colour_slot: 3, labels: [{ id: 10, name: "Kingdom" }] },
  ];
  const labels = [
    { id: 10, name: "Kingdom" },
    { id: 11, name: "City" },
  ];
  const grouping = groupLabelsByTier(tiers, labels);
  assert.deepEqual(
    grouping.tiers.map((t) => [t.name, t.labels.map((l) => l.name)]),
    [
      ["Country/Kingdom", ["Kingdom"]],
      ["City", ["City"]],
    ],
  );
});

test("Labels in no Tier, custom ones included, are listed as unassigned", () => {
  const tiers = [{ id: 1, name: "World", position: 0, colour_slot: 0, labels: [{ id: 9, name: "World" }] }];
  const labels = [
    { id: 9, name: "World" },
    { id: 30, name: "Guild" },
    { id: 31, name: "Dragon" },
  ];
  const grouping = groupLabelsByTier(tiers, labels);
  assert.deepEqual(grouping.unassigned.map((l) => l.name), ["Dragon", "Guild"]);
});

test("moving a Label between Tiers says where it came from and where it went", () => {
  assert.equal(moveMessage({ label: "City", from: "City", to: "Town/Village" }), "Moved City to Town/Village");
  assert.equal(moveMessage({ label: "City", from: null, to: "Town/Village" }), "Assigned City to Town/Village");
  assert.equal(moveMessage({ label: "City", from: "Town/Village", to: null }), "Removed City from Town/Village");
});

test("a Label reports the one Tier it is in, or none", () => {
  const tiers = [
    { id: 1, name: "World", position: 0, colour_slot: 0, labels: [{ id: 9, name: "World" }] },
    { id: 2, name: "City", position: 4, colour_slot: 4, labels: [{ id: 11, name: "City" }] },
  ];
  const grouping = groupLabelsByTier(tiers, [{ id: 9, name: "World" }, { id: 11, name: "City" }, { id: 30, name: "Guild" }]);
  assert.equal(tierIdFor(grouping, 11), 2);
  assert.equal(tierIdFor(grouping, 30), null);
});
