// Semantic zoom rules (ADR 0015): which Nodes fold into which hub at a zoom, and the lines that stand in for their Edges.
import { test } from "node:test";
import assert from "node:assert/strict";
import { containmentTree, foldLevel, fullCollapseRatio, planFold, foldLabel, type FoldEdge } from "../../src/collapse.ts";

const containers = (pairs: [number, number | null][]) => new Map(pairs);
// 1 holds 2, 2 holds 3 and 4; 5 is outside.
const IDS = [1, 2, 3, 4, 5];
const WORLD = containers([[1, null], [2, 1], [3, 2], [4, 2], [5, null]]);
const edge = (id: number, source: number, target: number): FoldEdge => ({ id, source, target });
const plan = (level: number, edges: FoldEdge[] = [], focusId = 5) =>
  planFold({ tree: containmentTree(IDS, WORLD), edges, focusId, level });
const pairs = (lines: { a: number; b: number }[]) => lines.map((l) => [l.a, l.b]);

test("depth counts containers from the top-level hub", () => {
  const tree = containmentTree(IDS, WORLD);
  assert.deepEqual(IDS.map((id) => tree.depth.get(id)), [0, 1, 2, 2, 0]);
  assert.equal(tree.maxDepth, 2);
});

test("a Node whose first container is not loaded is a top-level hub", () => {
  const tree = containmentTree([2, 3], WORLD);
  assert.equal(tree.depth.get(2), 0);
  assert.equal(tree.parent.has(2), false);
  assert.equal(tree.depth.get(3), 1);
});

test("only the engine's structural first container places a Node: an Edge alone (past, rumored, second) does not", () => {
  const tree = containmentTree([1, 2], containers([[1, null], [2, null]]));
  const folded = planFold({ tree, edges: [edge(7, 2, 1)], focusId: 1, level: 5 });
  assert.equal(folded.folded.size, 0);
  assert.equal(folded.lines.length, 0);
});

test("a containment loop in damaged data ends, with one of its Nodes as the hub", () => {
  const tree = containmentTree([1, 2, 3, 4], containers([[1, 2], [2, 3], [3, 1], [4, 4]]));
  assert.equal(tree.depth.get(1), 0);
  assert.equal(tree.depth.get(3), 1);
  assert.equal(tree.depth.get(2), 2);
  assert.equal(tree.depth.get(4), 0);
});

test("the level grows one per threshold, relative to the fitted zoom", () => {
  assert.equal(foldLevel(1, 0, 3), 0);
  assert.equal(foldLevel(0.8, 0, 3), 0);
  assert.equal(foldLevel(0.7, 0, 3), 1);
  assert.equal(foldLevel(0.5, 0, 3), 2);
  assert.equal(foldLevel(0.1, 0, 3), 3);
  assert.equal(foldLevel(2, 3, 3), 0);
});

test("a level does not flicker around its threshold", () => {
  assert.equal(foldLevel(0.74, 0, 2), 1);
  assert.equal(foldLevel(0.76, 1, 2), 1);
  assert.equal(foldLevel(0.8, 1, 2), 0);
  assert.equal(foldLevel(0.76, 0, 2), 0);
});

test("the full collapse ratio reaches the last level at any depth", () => {
  for (const depth of [0, 1, 4, 20]) assert.equal(foldLevel(fullCollapseRatio(depth), 0, depth), depth);
});

test("the deepest level folds first, and each hub counts all its folded descendants", () => {
  assert.equal(plan(0).folded.size, 0);
  assert.deepEqual([...plan(1).folded], [[3, 2], [4, 2]]);
  assert.deepEqual([...plan(1).counts], [[2, 2]]);
  assert.deepEqual([...plan(2).folded], [[2, 1], [3, 1], [4, 1]]);
  assert.deepEqual([...plan(2).counts], [[1, 3]]);
});

test("the focus stays visible and its own children fold into it", () => {
  const folded = plan(2, [], 2);
  assert.deepEqual([...folded.folded], [[3, 2], [4, 2]]);
  assert.deepEqual([...folded.counts], [[2, 2]]);
});

test("an Edge leaving a hub is drawn from the hub, one line per pair; Edges inside the hub are hidden", () => {
  const edges = [edge(1, 3, 5), edge(2, 5, 4), edge(3, 3, 4), edge(4, 3, 2)];
  assert.deepEqual(plan(1, edges).lines, [{ a: 2, b: 5, edgeIds: [1, 2] }]);
});

test("no line is drawn where a real Edge already joins the pair, in either direction", () => {
  assert.deepEqual(plan(1, [edge(1, 3, 5), edge(2, 5, 2)]).lines, []);
});

test("Edges between two folded Nodes of different hubs join the hubs", () => {
  const tree = containmentTree([1, 2, 3, 4], containers([[1, null], [2, null], [3, 1], [4, 2]]));
  const folded = planFold({ tree, edges: [edge(1, 3, 4)], focusId: 1, level: 1 });
  assert.deepEqual(pairs(folded.lines), [[1, 2]]);
});

test("the count is written in words under the title", () => {
  assert.equal(foldLabel("Khazan", 3), "Khazan\n(+3 inside)");
});
