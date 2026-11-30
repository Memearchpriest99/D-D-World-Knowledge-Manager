// Pins the two view modes, their toggle labels, and that switching keeps the selection and range.
import { test } from "node:test";
import assert from "node:assert/strict";
import { VIEW_MODES, modeLabel, switchMode } from "../../src/viewMode.ts";

test("there are two view modes, graph first", () => {
  assert.deepEqual(VIEW_MODES, ["graph", "tree"]);
});

test("the toggle labels are Graph and Tree", () => {
  assert.equal(modeLabel("graph"), "Graph");
  assert.equal(modeLabel("tree"), "Tree");
});

test("switching mode keeps the selected Node and the range", () => {
  assert.deepEqual(switchMode({ mode: "graph", focusId: 7, range: 2 }, "tree"), { mode: "tree", focusId: 7, range: 2 });
  assert.deepEqual(switchMode({ mode: "tree", focusId: null, range: "all" }, "graph"), { mode: "graph", focusId: null, range: "all" });
});
