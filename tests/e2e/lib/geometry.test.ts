import { test } from "node:test";
import assert from "node:assert/strict";
import { overlaps, inside, labelProblems, segmentCrossesBox, contains } from "./geometry.ts";

const box = (x1: number, y1: number, x2: number, y2: number) => ({ x1, y1, x2, y2 });
const viewport = { width: 800, height: 600 };

test("touching boxes do not overlap, crossing boxes do", () => {
  assert.equal(overlaps(box(0, 0, 10, 10), box(10, 0, 20, 10)), false);
  assert.equal(overlaps(box(0, 0, 10, 10), box(9, 9, 20, 20)), true);
});

test("a box is inside the viewport only when all four edges are", () => {
  assert.equal(inside(box(0, 0, 800, 600), viewport), true);
  assert.equal(inside(box(-1, 0, 10, 10), viewport), false);
  assert.equal(inside(box(790, 10, 810, 20), viewport), false);
});

test("labelProblems reports a label that overlaps a Node or another label, and one outside the viewport", () => {
  const probe = {
    width: 800,
    height: 600,
    zoom: 1,
    pan: { x: 0, y: 0 },
    animating: false,
    nodes: [{ id: "1", title: "A", classes: [], band: null, box: box(100, 100, 120, 120) }],
    edges: [
      { id: "e1", source: "1", target: "2", label: "a", classes: [], box: box(0, 0, 1, 1), labelBox: box(105, 105, 130, 115) },
      { id: "e2", source: "1", target: "3", label: "b", classes: [], box: box(0, 0, 1, 1), labelBox: box(300, 300, 320, 310) },
      { id: "e3", source: "2", target: "3", label: "c", classes: [], box: box(0, 0, 1, 1), labelBox: box(310, 305, 340, 320) },
      { id: "e4", source: "2", target: "3", label: "d", classes: [], box: box(0, 0, 1, 1), labelBox: box(780, 10, 820, 20) },
      { id: "e5", source: "2", target: "3", label: "", classes: [], box: box(0, 0, 1, 1), labelBox: null },
    ],
  };
  const problems = labelProblems(probe);
  assert.equal(problems.length, 3);
  assert.match(problems.join("\n"), /e1.*overlaps Node 1/);
  assert.match(problems.join("\n"), /e2.*overlaps e3/);
  assert.match(problems.join("\n"), /e4.*outside the canvas/);
});

test("labelProblems is empty for a clear canvas", () => {
  assert.deepEqual(labelProblems({ width: 800, height: 600, zoom: 1, pan: { x: 0, y: 0 }, animating: false, nodes: [], edges: [] }), []);
});

test("contains and segmentCrossesBox", () => {
  assert.equal(contains(box(0, 0, 100, 100), box(10, 10, 20, 20)), true);
  assert.equal(contains(box(0, 0, 100, 100), box(90, 10, 110, 20)), false);
  assert.equal(segmentCrossesBox({ x: 0, y: 50 }, { x: 100, y: 50 }, box(40, 40, 60, 60)), true);
  assert.equal(segmentCrossesBox({ x: 0, y: 0 }, { x: 100, y: 0 }, box(40, 40, 60, 60)), false);
});
