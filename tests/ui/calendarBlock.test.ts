import { test } from "node:test";
import assert from "node:assert/strict";
import { blockedEdgeIds, blockedNodeIds, blockedRows, calendarRefusal, calendarRefusalText } from "../../src/calendarBlock.ts";

const refusal = {
  kind: "calendar_in_use",
  reason: "This calendar change would break dates on 2 Nodes and 1 Era.",
  node_ids: [4, 9],
  edge_ids: [],
  edge_names: [],
  era_names: ["Thaw Age"],
  rename_names: [],
};

test("a calendar_in_use refusal is read with its Nodes, Edges and Eras", () => {
  const r = calendarRefusal(refusal);
  assert.deepEqual(r, {
    reason: "This calendar change would break dates on 2 Nodes and 1 Era.",
    nodeIds: [4, 9],
    edgeIds: [],
    edgeIds: [],
    edgeNames: [],
    eraNames: ["Thaw Age"],
    renameNames: [],
  });
});

test("a message refusal and an unknown error are not calendar refusals", () => {
  assert.equal(calendarRefusal({ kind: "message", message: "A calendar needs at least one month." }), null);
  assert.equal(calendarRefusal("network down"), null);
  assert.equal(calendarRefusal(null), null);
});

test("the text of a calendar refusal ends by saying nothing was saved", () => {
  assert.equal(
    calendarRefusalText(refusal),
    "This calendar change would break dates on 2 Nodes and 1 Era. Nothing was saved.",
  );
});

test("the text of a message refusal is its message as the engine wrote it", () => {
  assert.equal(
    calendarRefusalText({ kind: "message", message: "A calendar needs at least one month." }),
    "A calendar needs at least one month.",
  );
});

test("each blocked Node is marked with its title and the badge, so the cue is text", () => {
  const rows = blockedRows(calendarRefusal(refusal)!, new Map([[4, "The Thaw Festival"]]));
  assert.deepEqual(rows, [
    { key: "node-4", text: "Node: The Thaw Festival [Blocks calendar edit]" },
    { key: "node-9", text: "Node 9 [Blocks calendar edit]" },
    { key: "era-Thaw Age", text: "Era: Thaw Age [Blocks calendar edit]" },
  ]);
});

test("each blocked Edge is listed by its name, source, predicate and target, and nothing is listed for a refusal with no blockers", () => {
  const edges = blockedRows(
    { reason: "r", nodeIds: [], edgeIds: [3], edgeNames: ["Oren —rules→ Thaw Court"], eraNames: [], renameNames: [] },
    new Map(),
  );
  assert.deepEqual(edges, [{ key: "edge-3", text: "Edge: Oren —rules→ Thaw Court [Blocks calendar edit]" }]);
  assert.deepEqual(
    blockedRows({ reason: "r", nodeIds: [], edgeIds: [], edgeNames: [], eraNames: [], renameNames: [] }, new Map()),
    [],
  );
});

test("each rename that names a removed month is listed, so the DM can see what to fix", () => {
  const rows = blockedRows(
    { reason: "r", nodeIds: [], edgeIds: [], edgeNames: [], eraNames: [], renameNames: ["Melt"] },
    new Map(),
  );
  assert.deepEqual(rows, [{ key: "rename-Melt", text: "Rename: Melt [Blocks calendar edit]" }]);
});

test("the refusal reads its Edge names and rename names from the engine's answer", () => {
  const r = calendarRefusal({
    kind: "calendar_in_use",
    reason: "r",
    node_ids: [],
    edge_ids: [3],
    edge_names: ["Oren —rules→ Thaw Court"],
    era_names: [],
    rename_names: ["Melt"],
  });
  assert.deepEqual(r?.edgeNames, ["Oren —rules→ Thaw Court"]);
  assert.deepEqual(r?.renameNames, ["Melt"]);
});

test("the Node and Edge ids a refusal blocks are the ones the canvas, Node list and Edge list mark", () => {
  const r = { reason: "r", nodeIds: [4, 9], edgeIds: [3], edgeNames: ["a"], eraNames: [], renameNames: [] };
  assert.deepEqual([...blockedNodeIds(r)].sort(), [4, 9]);
  assert.deepEqual([...blockedEdgeIds(r)], [3]);
  assert.deepEqual([...blockedNodeIds(null)], []);
  assert.deepEqual([...blockedEdgeIds(null)], []);
});
