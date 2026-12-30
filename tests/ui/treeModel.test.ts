// Pins the tree view model: bands, outline rows, keyboard movement, edge routing and paging counts.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  NO_TIER_SLOT,
  bandToken,
  buildBands,
  outlineRows,
  outlineKeyAction,
  unplacedLabel,
  spreadBand,
  laneX,
  routeWaypoints,
  segmentParams,
  mergeTreeBatches,
  hiddenChildCount,
  containsNothing,
  layoutRows,
  type Band,
  type TierRef,
  type TreeItem,
} from "../../src/treeModel.ts";

interface ItemOptions {
  depth?: number;
  tier?: TierRef | null;
  inferred?: boolean;
  parent?: number;
  mismatch?: boolean;
  children?: number[];
}

const tier = (id: number, name: string, position: number, colour_slot: number): TierRef => ({ id, name, position, colour_slot });
const item = (id: number, opts: ItemOptions = {}): TreeItem => ({
  node: { id, title: "N" + id, known_by: { scope: "everyone", beingHidden: false, knowers: [], level: "public" } },
  depth: opts.depth ?? 0,
  tier: opts.tier ?? null,
  inferred: opts.inferred ?? false,
  parent_id: opts.parent ?? null,
  mismatch: opts.mismatch ?? false,
  child_ids: opts.children ?? [],
});

test("bands run from the highest Tier (position 0) down", () => {
  const world = tier(1, "World", 0, 0);
  const city = tier(3, "City", 4, 4);
  const planet = tier(2, "Planet", 1, 1);
  const { bands } = buildBands([item(10, { tier: city }), item(11, { tier: world }), item(12, { tier: planet })]);
  assert.deepEqual(bands.map((b) => b.name), ["World", "Planet", "City"]);
});

test("one band per Tier present, with the Nodes in it", () => {
  const city = tier(3, "City", 4, 4);
  const { bands, bandIndexOf } = buildBands([item(1, { tier: city }), item(2, { tier: city, depth: 1 })]);
  assert.equal(bands.length, 1);
  assert.deepEqual(bands[0].nodeIds, [1, 2]);
  assert.equal(bandIndexOf.get(2), 0);
});

test("a root with no Tier goes in a No Tier band at the very top", () => {
  const world = tier(1, "World", 0, 0);
  const { bands, bandIndexOf } = buildBands([item(5, { tier: world }), item(6, { tier: null })]);
  assert.equal(bands[0].name, "No Tier");
  assert.equal(bands[0].colourSlot, NO_TIER_SLOT);
  assert.deepEqual(bands[0].nodeIds, [6]);
  assert.equal(bandIndexOf.get(6), 0);
  assert.equal(bandIndexOf.get(5), 1);
});

test("no No Tier band when every shown Node has a Tier", () => {
  const { bands } = buildBands([item(1, { tier: tier(1, "World", 0, 0) })]);
  assert.deepEqual(bands.map((b) => b.name), ["World"]);
});

test("an inferred Tier places the Node in that band", () => {
  const town = tier(7, "Town", 5, 5);
  const { bands, bandIndexOf } = buildBands([item(9, { tier: town, inferred: true })]);
  assert.equal(bands[0].name, "Town");
  assert.equal(bandIndexOf.get(9), 0);
});

test("band tokens map colour slots 0 to 6 and No Tier to band-7", () => {
  assert.equal(bandToken(0), "band-0");
  assert.equal(bandToken(6), "band-6");
  assert.equal(bandToken(NO_TIER_SLOT), "band-7");
});

const tree = [
  item(1),
  item(5),
  item(2, { depth: 1, parent: 1 }),
  item(3, { depth: 1, parent: 1 }),
  item(4, { depth: 2, parent: 3 }),
];

test("outline rows are depth first with 1-based levels and parent indexes", () => {
  const rows = outlineRows(tree, new Set());
  assert.deepEqual(rows.map((r) => r.id), [1, 2, 3, 4, 5]);
  assert.deepEqual(rows.map((r) => r.level), [1, 2, 2, 3, 1]);
  assert.deepEqual(rows.map((r) => r.parentIndex), [null, 0, 0, 2, null]);
  assert.equal(rows[0].expanded, true);
  assert.equal(rows[4].hasChildren, false);
});

test("collapsing a Node hides its children from the visible rows", () => {
  const rows = outlineRows(tree, new Set([3]));
  assert.deepEqual(rows.map((r) => r.id), [1, 2, 3, 5]);
  assert.equal(rows[2].expanded, false);
  assert.equal(rows[2].hasChildren, true);
});

test("a Node the secrets filter leaves out never hides its children, collapsed or not", () => {
  for (const collapsed of [new Set<number>(), new Set([3])]) {
    const rows = outlineRows(tree, collapsed, null, new Set([1, 4]));
    assert.deepEqual(rows.map((r) => [r.id, r.level, r.parentIndex]), [[1, 1, null], [4, 2, 0]]);
  }
});

test("a collapsed Node the secrets filter keeps hides its own children, also through one that is left out", () => {
  assert.deepEqual(outlineRows(tree, new Set([3]), null, new Set([1, 3, 4])).map((r) => r.id), [1, 3]);
  assert.deepEqual(outlineRows(tree, new Set([1]), null, new Set([1, 4])).map((r) => r.id), [1]);
});

test("a Node whose parent is not in the response is a root", () => {
  const rows = outlineRows([item(8, { parent: 99, depth: 1 })], new Set());
  assert.deepEqual(rows.map((r) => [r.id, r.level, r.parentIndex]), [[8, 1, null]]);
});

test("outline rows carry the Tier name, inferred flag and warnings as text", () => {
  const rows = outlineRows([item(2, { tier: tier(3, "City", 4, 4), inferred: true, mismatch: true, children: [901, 902, 903] })], new Set());
  assert.equal(rows[0].tierName, "City");
  assert.equal(rows[0].inferred, true);
  assert.equal(rows[0].mismatch, true);
  assert.equal(rows[0].hiddenChildren, 3);
});

test("arrow Down and Up move one visible row, clamped at the ends", () => {
  const rows = outlineRows(tree, new Set());
  assert.deepEqual(outlineKeyAction(rows, 0, "ArrowDown"), { type: "focus", index: 1 });
  assert.deepEqual(outlineKeyAction(rows, 4, "ArrowDown"), { type: "focus", index: 4 });
  assert.deepEqual(outlineKeyAction(rows, 2, "ArrowUp"), { type: "focus", index: 1 });
  assert.deepEqual(outlineKeyAction(rows, 0, "ArrowUp"), { type: "focus", index: 0 });
});

test("Home and End go to the first and last visible row", () => {
  const rows = outlineRows(tree, new Set());
  assert.deepEqual(outlineKeyAction(rows, 3, "Home"), { type: "focus", index: 0 });
  assert.deepEqual(outlineKeyAction(rows, 1, "End"), { type: "focus", index: 4 });
});

test("Right expands a collapsed parent, then moves into its first child", () => {
  const collapsed = outlineRows(tree, new Set([3]));
  assert.deepEqual(outlineKeyAction(collapsed, 2, "ArrowRight"), { type: "expand", id: 3 });
  const open = outlineRows(tree, new Set());
  assert.deepEqual(outlineKeyAction(open, 0, "ArrowRight"), { type: "focus", index: 1 });
});

test("Right on a leaf does nothing", () => {
  const rows = outlineRows(tree, new Set());
  assert.deepEqual(outlineKeyAction(rows, 3, "ArrowRight"), { type: "none" });
});

test("Left collapses an open parent, else moves to the parent row", () => {
  const rows = outlineRows(tree, new Set());
  assert.deepEqual(outlineKeyAction(rows, 0, "ArrowLeft"), { type: "collapse", id: 1 });
  assert.deepEqual(outlineKeyAction(rows, 3, "ArrowLeft"), { type: "focus", index: 2 });
  const collapsed = outlineRows(tree, new Set([1]));
  assert.deepEqual(outlineKeyAction(collapsed, 0, "ArrowLeft"), { type: "none" });
});

test("Enter selects the row's Node and other keys do nothing", () => {
  const rows = outlineRows(tree, new Set());
  assert.deepEqual(outlineKeyAction(rows, 2, "Enter"), { type: "select", id: 3 });
  assert.deepEqual(outlineKeyAction(rows, 2, "a"), { type: "none" });
});

test("unplaced count wording", () => {
  assert.equal(unplacedLabel(1), "1 unplaced Node");
  assert.equal(unplacedLabel(0), "0 unplaced Nodes");
  assert.equal(unplacedLabel(12), "12 unplaced Nodes");
});

test("spreadBand pushes Nodes apart in order and keeps the caller's order", () => {
  assert.deepEqual(spreadBand([20, 0, 10], 30), [60, 0, 30]);
  assert.deepEqual(spreadBand([0, 100], 30), [0, 100]);
});

test("laneX finds the nearest x that keeps clearance from every Node", () => {
  assert.equal(laneX(50, [40, 200], 20), 60);
  assert.equal(laneX(500, [], 20), 500);
  assert.equal(laneX(10, [0], 20), 20);
});

test("an edge between adjacent bands needs no waypoints", () => {
  const pts = routeWaypoints({ from: { x: 0, band: 0 }, to: { x: 100, band: 1 }, bandY: (b) => b * 120 + 60, occupied: () => [], clearance: 20 });
  assert.deepEqual(pts, []);
});

test("an edge spanning a middle band gets a waypoint clear of that band's Nodes", () => {
  const pts = routeWaypoints({ from: { x: 0, band: 0 }, to: { x: 100, band: 2 }, bandY: (b) => b * 120 + 60, occupied: (b) => (b === 1 ? [50] : []), clearance: 20 });
  assert.equal(pts.length, 1);
  assert.equal(pts[0].y, 1 * 120 + 60);
  assert.ok(Math.abs(pts[0].x - 50) >= 20);
});

test("an edge within one band is routed above that band's Nodes", () => {
  const pts = routeWaypoints({ from: { x: 0, band: 1 }, to: { x: 100, band: 1 }, bandY: (b) => b * 120 + 60, occupied: () => [50], clearance: 20 });
  assert.equal(pts.length, 1);
  assert.ok(pts[0].y < 1 * 120 + 60);
});

test("segment parameters place a horizontal and a vertical waypoint exactly", () => {
  assert.deepEqual(segmentParams({ x: 0, y: 0 }, { x: 100, y: 0 }, [{ x: 50, y: 10 }]), { weights: "0.5", distances: "10" });
  assert.deepEqual(segmentParams({ x: 0, y: 0 }, { x: 0, y: 100 }, [{ x: 10, y: 50 }]), { weights: "0.5", distances: "-10" });
  assert.deepEqual(segmentParams({ x: 0, y: 0 }, { x: 0, y: 100 }, []), { weights: "", distances: "" });
});

test("tree batches union Nodes and Edges by id, first occurrence kept", () => {
  const merged = mergeTreeBatches(
    { nodes: [{ node: { id: 1 } }, { node: { id: 2 } }], edges: [{ id: 10 }] },
    { nodes: [{ node: { id: 2 } }, { node: { id: 3 } }], edges: [{ id: 10 }, { id: 11 }] },
  );
  assert.deepEqual(merged.nodes.map((n) => n.node.id), [1, 2, 3]);
  assert.deepEqual(merged.edges.map((e) => e.id), [10, 11]);
});

test("a Node's '+N more' counts its containment children that are not loaded yet", () => {
  const hall = item(1, { children: [2, 3, 4] });
  assert.equal(hiddenChildCount(hall, new Set([1, 2])), 2);
  assert.equal(hiddenChildCount(hall, new Set([1, 2, 3, 4])), 0);
});

test("the count drops when a later batch brings the children in", () => {
  const first = { nodes: [item(1, { children: [2, 3] })], edges: [] };
  const later = { nodes: [item(2)], edges: [] };
  const merged = mergeTreeBatches(first, later);
  const loaded = new Set(merged.nodes.map((n) => n.node.id));
  assert.equal(hiddenChildCount(first.nodes[0], new Set([1])), 2, "before the batch arrives");
  assert.equal(hiddenChildCount(first.nodes[0], loaded), 1, "after, one child is still not loaded");
});

test("a focused Node that contains nothing is the empty case, with or without other links", () => {
  assert.equal(containsNothing([5], 5), true);
  assert.equal(containsNothing([5, 6], 5), false);
  assert.equal(containsNothing([], null), true);
  assert.equal(containsNothing([1], null), false);
});

const link = (source: number, target: number) => ({ source, target });
const bandsOf = (...groups: number[][]): Band[] => groups.map((nodeIds, i) => ({ key: "b" + i, name: "B" + i, colourSlot: 0, position: i, nodeIds }));

test("bands with no container and child of their own take one row each", () => {
  const { rowOf, spans } = layoutRows(bandsOf([1], [2, 3]), [link(2, 1), link(3, 1)]);
  assert.deepEqual(spans, [{ first: 0, count: 1 }, { first: 1, count: 1 }]);
  assert.deepEqual([1, 2, 3].map((id) => rowOf.get(id)), [0, 1, 1]);
});

test("a child in its container's band takes a lower sub-row, to any depth, and later bands move down", () => {
  // 3 is in 2, 2 is in 1, all in the first band; 4 is in the band below.
  const { rowOf, spans } = layoutRows(bandsOf([3, 2, 1, 5], [4]), [link(3, 2), link(2, 1), link(4, 3)]);
  assert.deepEqual([1, 2, 3, 5].map((id) => rowOf.get(id)), [0, 1, 2, 0]);
  assert.deepEqual(spans, [{ first: 0, count: 3 }, { first: 3, count: 1 }]);
  assert.equal(rowOf.get(4), 3);
});

test("a child of two containers in its band sits below the deeper one", () => {
  const { rowOf } = layoutRows(bandsOf([1, 2, 3]), [link(3, 1), link(2, 1), link(3, 2)]);
  assert.deepEqual([1, 2, 3].map((id) => rowOf.get(id)), [0, 1, 2]);
});

test("a containment loop in damaged data does not hang, and every Node still gets a row", () => {
  const { rowOf, spans } = layoutRows(bandsOf([1, 2, 3]), [link(1, 2), link(2, 1), link(3, 2), link(3, 3)]);
  assert.deepEqual([1, 2, 3].map((id) => rowOf.get(id)), [0, 0, 0]);
  assert.deepEqual(spans, [{ first: 0, count: 1 }]);
});

test("a link to a Node that is not shown is ignored", () => {
  const { rowOf } = layoutRows(bandsOf([1]), [link(1, 99), link(99, 1)]);
  assert.equal(rowOf.get(1), 0);
  assert.equal(rowOf.has(99), false);
});
