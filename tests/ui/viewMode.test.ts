// Pins the view modes, their toggle labels, that switching keeps the selection and range, and that the Timeline
// is offered only when the World has a calendar (ADR 0031, ticket 10).
import { test } from "node:test";
import assert from "node:assert/strict";
import { VIEW_MODES, availableModes, modeLabel, switchMode } from "../../src/viewMode.ts";

test("there are two view modes, graph first", () => {
  assert.deepEqual(VIEW_MODES, ["graph", "tree"]);
});

test("the toggle labels are Graph, Tree and Timeline", () => {
  assert.equal(modeLabel("graph"), "Graph");
  assert.equal(modeLabel("tree"), "Tree");
  assert.equal(modeLabel("timeline"), "Timeline");
});

test("the Timeline is offered only when the World has a calendar", () => {
  assert.deepEqual(availableModes(false), ["graph", "tree"]);
  assert.deepEqual(availableModes(true), ["graph", "tree", "timeline"]);
});

test("switching mode keeps the selected Node and the range", () => {
  assert.deepEqual(switchMode({ mode: "graph", focusId: 7, range: 2 }, "tree"), { mode: "tree", focusId: 7, range: 2 });
  assert.deepEqual(switchMode({ mode: "tree", focusId: null, range: "all" }, "graph"), { mode: "graph", focusId: null, range: "all" });
});
