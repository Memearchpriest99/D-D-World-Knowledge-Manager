// Pins the sole-Audience delete refusal (ADR 0028): the Edges a Node's deletion would leave unknown, as the engine's
// sole_audience refusal names them, and the text and rows the DM sees. Pure: no React, no invoke.
import { test } from "node:test";
import assert from "node:assert/strict";
import { soleAudienceEdgeIds, soleAudienceRefusal, soleAudienceRows, soleAudienceText } from "../../src/soleAudience.ts";

const refusal = {
  kind: "sole_audience",
  message:
    "\"The Cult\" is the only Audience of 2 Edges: Harasia —rules→ Kazan; Kazan —fears→ Relic. Give those Edges another Audience or clear it first. Nothing was saved.",
  name: "The Cult",
  count: 2,
  edge_ids: [12, 17],
  edge_names: ["Harasia —rules→ Kazan", "Kazan —fears→ Relic"],
};

test("a sole_audience refusal is read with its Edge ids and names in the engine's order", () => {
  const r = soleAudienceRefusal(refusal);
  assert.deepEqual(r, {
    name: "The Cult",
    count: 2,
    edgeIds: [12, 17],
    edgeNames: ["Harasia —rules→ Kazan", "Kazan —fears→ Relic"],
    message: refusal.message,
  });
});

test("a message refusal, an unknown error and a label refusal are not sole-Audience refusals", () => {
  assert.equal(soleAudienceRefusal({ kind: "message", message: "No Node with id 3 in this World." }), null);
  assert.equal(soleAudienceRefusal({ kind: "label_in_use", name: "Ruin", count: 1, node_ids: [4] }), null);
  assert.equal(soleAudienceRefusal("network down"), null);
  assert.equal(soleAudienceRefusal(null), null);
});

test("the text is the engine's message, which names the Edges", () => {
  assert.equal(soleAudienceText(refusal), refusal.message);
  assert.match(soleAudienceText(refusal), /Harasia —rules→ Kazan/);
});

test("the text falls back to the plain message or the raw error for other refusals", () => {
  assert.equal(soleAudienceText({ kind: "message", message: "Nothing to do." }), "Nothing to do.");
  assert.equal(soleAudienceText("network down"), "network down");
});

test("each blocking Edge is a row that names it and carries the badge, so the cue is text and not colour alone", () => {
  const rows = soleAudienceRows(soleAudienceRefusal(refusal)!);
  assert.deepEqual(rows, [
    { key: "edge-12", text: "Edge: Harasia —rules→ Kazan [Blocks delete]" },
    { key: "edge-17", text: "Edge: Kazan —fears→ Relic [Blocks delete]" },
  ]);
});

test("the Edge ids the refusal marks are empty when there is no refusal", () => {
  assert.deepEqual([...soleAudienceEdgeIds(null)], []);
  assert.deepEqual([...soleAudienceEdgeIds(soleAudienceRefusal(refusal))].sort((a, b) => a - b), [12, 17]);
});
