// Timeline membership, tray and filters (ADR 0031, ticket 11): which Nodes the Timeline considers, which of them sit in
// the collapsed Unplaced tray, and what the Label chips and the neighbours switch keep.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  isTimelineNode,
  labelChipNames,
  passesTimelineFilter,
  unplacedNodes,
  type TimelineNode,
} from "../../src/timelineTray.ts";

const NO_FILTER = { chips: new Set<string>(), neighboursOnly: false, hood: new Set<number>() };

function node(id: number, title: string, labels: string[]): TimelineNode {
  return { id, title, labels };
}

test("an Event or a Period Node is a Timeline Node, whatever the case of its label", () => {
  assert.equal(isTimelineNode(["event"]), true);
  assert.equal(isTimelineNode(["Period", "City"]), true);
});

test("a Node with neither Event nor Period is not a Timeline Node", () => {
  assert.equal(isTimelineNode(["City", "Person"]), false);
  assert.equal(isTimelineNode([]), false);
});

test("the Unplaced tray holds Timeline Nodes that have no date", () => {
  const nodes = [node(1, "Coronation", ["Event"]), node(2, "Siege", ["Period"]), node(3, "Aldric", ["Person"])];
  const tray = unplacedNodes(nodes, new Set([1]), NO_FILTER);
  assert.deepEqual(tray.map((n) => n.id), [2]);
});

test("a dated Node is not in the tray", () => {
  const nodes = [node(1, "Coronation", ["Event"])];
  assert.deepEqual(unplacedNodes(nodes, new Set([1]), NO_FILTER), []);
});

test("the tray lists undated Nodes in title order", () => {
  const nodes = [node(1, "Zeal", ["Event"]), node(2, "Abbey", ["Event"])];
  const tray = unplacedNodes(nodes, new Set(), NO_FILTER);
  assert.deepEqual(tray.map((n) => n.title), ["Abbey", "Zeal"]);
});

test("with no Label chip and no neighbours switch every Timeline Node passes the filter", () => {
  assert.equal(passesTimelineFilter(node(1, "A", ["Event"]), NO_FILTER), true);
});

test("with Label chips on, a Node passes only if it carries one of the chosen labels", () => {
  const chips = new Set(["Faction"]);
  assert.equal(passesTimelineFilter(node(1, "A", ["Event", "Faction"]), { chips, neighboursOnly: false, hood: new Set() }), true);
  assert.equal(passesTimelineFilter(node(2, "B", ["Event", "Person"]), { chips, neighboursOnly: false, hood: new Set() }), false);
});

test("with the neighbours switch on, only Nodes in the focus neighbourhood pass", () => {
  const hood = new Set([1, 2]);
  assert.equal(passesTimelineFilter(node(1, "A", ["Event"]), { chips: new Set(), neighboursOnly: true, hood }), true);
  assert.equal(passesTimelineFilter(node(3, "C", ["Event"]), { chips: new Set(), neighboursOnly: true, hood }), false);
});

test("the tray applies the same filter as the axis", () => {
  const nodes = [node(1, "Faction day", ["Event", "Faction"]), node(2, "Feast", ["Event"])];
  const tray = unplacedNodes(nodes, new Set(), { chips: new Set(["Faction"]), neighboursOnly: false, hood: new Set() });
  assert.deepEqual(tray.map((n) => n.id), [1]);
});

test("Label chips offer the labels on Timeline Nodes, without Event and Period, sorted", () => {
  const nodes = [
    node(1, "Coronation", ["Event", "Faction"]),
    node(2, "Siege", ["Period", "Battle"]),
    node(3, "Aldric", ["Person", "Armour"]),
  ];
  assert.deepEqual(labelChipNames(nodes), ["Battle", "Faction"]);
});
