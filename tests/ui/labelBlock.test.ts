// Pins the blocked-by-label highlight: which Nodes a refused Label delete marks, and when the mark clears.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  blockedFromRefusal,
  blockedMessage,
  blockedNodeIds,
  filterForRefusal,
  nextHighlight,
  refusalText,
  withBadge,
  type BlockedByLabel,
} from "../../src/labelBlock.ts";

const refusal = { kind: "label_in_use", name: "Town", count: 2, node_ids: [3, 4] };
const held: BlockedByLabel = { labelName: "Town", count: 2, nodeIds: [3, 4] };

test("an in-use refusal names the Label and carries every blocking Node id", () => {
  assert.deepEqual(blockedFromRefusal(refusal), held);
});

test("a message refusal and a plain string error block nothing", () => {
  assert.equal(blockedFromRefusal({ kind: "message", message: "Built-in Labels cannot be deleted." }), null);
  assert.equal(blockedFromRefusal("Label 7 was not found."), null);
});

test("a refused delete marks its blocking Nodes", () => {
  assert.deepEqual(nextHighlight(null, { type: "refused", error: refusal }), held);
});

test("a refusal with a message replaces an earlier highlight with nothing", () => {
  assert.equal(nextHighlight(held, { type: "refused", error: { kind: "message", message: "No." } }), null);
});

test("dismissing the message clears the highlight", () => {
  assert.equal(nextHighlight(held, { type: "dismissed" }), null);
});

test("a World revision change clears the highlight", () => {
  assert.equal(nextHighlight(held, { type: "revisionChanged" }), null);
});

test("a retried delete that succeeds clears the highlight", () => {
  assert.equal(nextHighlight(held, { type: "deleted" }), null);
});

test("the highlight marks exactly the returned Node ids", () => {
  assert.deepEqual([...blockedNodeIds(held)].sort((a, b) => a - b), [3, 4]);
  assert.equal(blockedNodeIds(null).size, 0);
});

test("the refusal message gives the count and names the Label, with plural and singular Node", () => {
  assert.equal(blockedMessage(held), "Town is still on 2 Nodes. Relabel those Nodes, then delete it again.");
  assert.equal(
    blockedMessage({ labelName: "Lore", count: 1, nodeIds: [9] }),
    "Lore is still on 1 Node. Relabel that Node, then delete it again.",
  );
});

test("refusalText shows the engine's message, the blocked-Node message, or the raw error", () => {
  assert.equal(refusalText({ kind: "message", message: "Built-in Labels cannot be deleted." }), "Built-in Labels cannot be deleted.");
  assert.equal(refusalText(refusal), blockedMessage(held));
  assert.equal(refusalText("Label 7 was not found."), "Label 7 was not found.");
});

test("a blocked Node carries a text badge, so colour is not the only cue", () => {
  assert.equal(withBadge("Town", false), "Town");
  assert.equal(withBadge("Town", true), "Town\n[Blocks delete]");
});

test("a blocked delete points the Node list filter at the Label being deleted", () => {
  assert.equal(filterForRefusal(refusal, 7), 7);
});

test("a refusal that blocks no Node leaves the Node list filter alone", () => {
  assert.equal(filterForRefusal({ kind: "message", message: "Built-in Labels cannot be deleted." }, 7), null);
  assert.equal(filterForRefusal("Label 7 was not found.", 7), null);
});
