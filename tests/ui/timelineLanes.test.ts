// Lane assignment for Periods on the Timeline (ADR 0031, ticket 10): a Period takes the first lane whose last bar
// ends before it starts, with a 4 px gap, so overlapping Periods stack and separate ones share a lane.
import { test } from "node:test";
import assert from "node:assert/strict";
import { assignLanes } from "../../src/timelineLanes.ts";

test("Periods that do not overlap share one lane", () => {
  const { lanes, count } = assignLanes([
    { id: "a", x0: 0, x1: 50 },
    { id: "b", x0: 60, x1: 90 },
  ]);
  assert.equal(lanes.get("a"), 0);
  assert.equal(lanes.get("b"), 0);
  assert.equal(count, 1);
});

test("overlapping Periods stack into separate lanes", () => {
  const { lanes, count } = assignLanes([
    { id: "a", x0: 0, x1: 50 },
    { id: "b", x0: 40, x1: 80 },
  ]);
  assert.equal(lanes.get("a"), 0);
  assert.equal(lanes.get("b"), 1);
  assert.equal(count, 2);
});

test("a gap of less than 4 px still counts as overlapping", () => {
  // Bar a ends at 50; bar b starts at 53, which is inside the 4 px gap, so it needs its own lane.
  const { lanes } = assignLanes([
    { id: "a", x0: 0, x1: 50 },
    { id: "b", x0: 53, x1: 70 },
  ]);
  assert.equal(lanes.get("b"), 1);
});

test("a later Period reuses the first lane that is free again", () => {
  const { lanes, count } = assignLanes([
    { id: "a", x0: 0, x1: 50 },
    { id: "b", x0: 10, x1: 20 },
    { id: "c", x0: 60, x1: 70 },
  ]);
  assert.equal(lanes.get("c"), 0);
  assert.equal(count, 2);
});

test("input order does not matter: bars are placed from left to right", () => {
  const { lanes } = assignLanes([
    { id: "b", x0: 60, x1: 90 },
    { id: "a", x0: 0, x1: 50 },
  ]);
  assert.equal(lanes.get("a"), 0);
  assert.equal(lanes.get("b"), 0);
});

test("no bars means no lanes", () => {
  assert.deepEqual(assignLanes([]), { lanes: new Map(), count: 0 });
});
