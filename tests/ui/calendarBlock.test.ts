import { test } from "node:test";
import assert from "node:assert/strict";
import { blockedRows, calendarRefusal, calendarRefusalText } from "../../src/calendarBlock.ts";

const refusal = {
  kind: "calendar_in_use",
  reason: "This calendar change would break dates on 2 Nodes and 1 Era.",
  node_ids: [4, 9],
  edge_ids: [],
  era_names: ["Thaw Age"],
};

test("a calendar_in_use refusal is read with its Nodes, Edges and Eras", () => {
  const r = calendarRefusal(refusal);
  assert.deepEqual(r, {
    reason: "This calendar change would break dates on 2 Nodes and 1 Era.",
    nodeIds: [4, 9],
    edgeIds: [],
    eraNames: ["Thaw Age"],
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

test("each blocked Edge is listed by its id, and nothing is listed for a refusal with no blockers", () => {
  const edges = blockedRows({ reason: "r", nodeIds: [], edgeIds: [3], eraNames: [] }, new Map());
  assert.deepEqual(edges, [{ key: "edge-3", text: "Edge 3 [Blocks calendar edit]" }]);
  assert.deepEqual(blockedRows({ reason: "r", nodeIds: [], edgeIds: [], eraNames: [] }, new Map()), []);
});
