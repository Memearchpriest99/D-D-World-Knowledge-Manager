// Stacking on the Timeline (ADR 0031, ticket 11): Nodes within a few pixels of each other stack into one count badge
// until the axis is zoomed past about 2 px a year, when each Node takes its own lane instead.
import { test } from "node:test";
import assert from "node:assert/strict";
import { stackByX, stackMode, STACK_PX } from "../../src/timelineStacks.ts";
import { zoomPxPerDay } from "../../src/timelineAxis.ts";

test("Nodes within the stacking distance share one stack", () => {
  const stacks = stackByX([
    { id: 1, x: 100 },
    { id: 2, x: 100 + STACK_PX },
    { id: 3, x: 100 + 2 * STACK_PX },
  ]);
  assert.equal(stacks.length, 1);
  assert.deepEqual(stacks[0].ids, [1, 2, 3]);
});

test("Nodes further apart than the stacking distance stay in separate stacks", () => {
  const stacks = stackByX([
    { id: 1, x: 100 },
    { id: 2, x: 100 + STACK_PX + 1 },
  ]);
  assert.equal(stacks.length, 2);
  assert.deepEqual(stacks.map((s) => s.ids), [[1], [2]]);
});

test("a stack is placed at the x of its first Node", () => {
  const stacks = stackByX([
    { id: 9, x: 40 },
    { id: 8, x: 42 },
  ]);
  assert.equal(stacks[0].x, 40);
});

test("stacks come out in x order whatever order the Nodes arrive in", () => {
  const stacks = stackByX([
    { id: 1, x: 500 },
    { id: 2, x: 10 },
  ]);
  assert.deepEqual(stacks.map((s) => s.ids), [[2], [1]]);
});

test("the Nodes of a stack keep their arrival order inside it", () => {
  const stacks = stackByX([
    { id: 7, x: 10 },
    { id: 3, x: 11 },
  ]);
  assert.deepEqual(stacks[0].ids, [7, 3]);
});

test("below about 2 px a year the Timeline stacks Nodes into badges", () => {
  assert.equal(stackMode(1.5), "badge");
});

test("above about 2 px a year the Timeline gives each Node its own lane", () => {
  assert.equal(stackMode(2.5), "lanes");
});

test("exactly 2 px a year still stacks into badges", () => {
  assert.equal(stackMode(2), "badge");
});

test("the default Era zoom is not zoomed in: on an Earth-length year Events stack into badges", () => {
  // The Timeline opens at Era zoom (ticket 11 decision); a 365-day year there must stay at or under 2 px a year.
  assert.equal(stackMode(zoomPxPerDay("era") * 365), "badge");
});

test("the Year zoom is zoomed in past the threshold, so each Node takes its own lane", () => {
  assert.equal(stackMode(zoomPxPerDay("year") * 365), "lanes");
});
