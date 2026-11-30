// Pins the clearance check that decides whether the graph's Predicate labels fit on the canvas.
import { test } from "node:test";
import assert from "node:assert/strict";
import { labelsClear, type Box } from "../../src/labelClearance.ts";

const box = (x1: number, y1: number, x2: number, y2: number): Box => ({ x1, y1, x2, y2 });

test("labels clear of every Node box and of each other are clear", () => {
  const labels = [box(0, 0, 10, 10), box(50, 0, 60, 10)];
  assert.equal(labelsClear({ labels, nodes: [box(0, 40, 10, 50)], margin: 2 }), true);
});

test("a label over a Node box is not clear", () => {
  assert.equal(labelsClear({ labels: [box(0, 0, 10, 10)], nodes: [box(5, 5, 20, 20)], margin: 0 }), false);
});

test("a label over a Node title box is not clear, because titles are passed in with the Node boxes", () => {
  // The focus Node's title sits below its body, where a Predicate ran across it in the failing view.
  const title = box(20, 30, 60, 40);
  assert.equal(labelsClear({ labels: [box(25, 35, 55, 50)], nodes: [title], margin: 0 }), false);
});

test("two labels over each other are not clear", () => {
  assert.equal(labelsClear({ labels: [box(0, 0, 10, 10), box(5, 5, 15, 15)], nodes: [], margin: 0 }), false);
});

test("boxes that only touch do not overlap", () => {
  assert.equal(labelsClear({ labels: [box(0, 0, 10, 10), box(10, 0, 20, 10)], nodes: [], margin: 0 }), true);
});

test("the margin grows every box, so labels closer than twice the margin are not clear", () => {
  const labels = [box(0, 0, 10, 10), box(13, 0, 20, 10)];
  assert.equal(labelsClear({ labels, nodes: [], margin: 1 }), true);
  assert.equal(labelsClear({ labels, nodes: [], margin: 2 }), false);
});

test("no labels is always clear", () => {
  assert.equal(labelsClear({ labels: [], nodes: [box(0, 0, 10, 10)], margin: 2 }), true);
});
