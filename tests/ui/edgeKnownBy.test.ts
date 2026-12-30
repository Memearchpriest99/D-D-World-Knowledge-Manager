// Pins what the card's Edges list says about who knows an Edge, and whether the DM can change it there (ADR 0028, ADR 0034,
// secrets-and-knowers ticket 06). A secret link follows its secret, so its knowers are text and never a picker.
import { test } from "node:test";
import assert from "node:assert/strict";
import { edgeKnownBy } from "../../src/audiences.ts";

const silas = { id: 4, title: "Silas Quint" };
const ysra = { id: 9, title: "Lady Ysra" };
const link = { secret: true };
const road = { secret: false };

test("a secret link has the badge of its secret and names its knowers, with nothing to edit", () => {
  assert.deepEqual(edgeKnownBy(link, [silas, ysra]), {
    badge: "Known by its secret",
    knowers: "Known by Silas Quint, Lady Ysra.",
    editable: false,
  });
});

test("a secret link nobody knows says nobody, never everyone", () => {
  assert.deepEqual(edgeKnownBy(link, []), {
    badge: "Known by its secret",
    knowers: "Known by nobody in the World. Only you know this.",
    editable: false,
  });
});

test("an ordinary Edge keeps its badge and its picker, which names the Audiences itself", () => {
  assert.deepEqual(edgeKnownBy(road, []), { badge: null, knowers: null, editable: true });
  assert.deepEqual(edgeKnownBy(road, [silas]), { badge: "Known by Silas Quint", knowers: null, editable: true });
  assert.deepEqual(edgeKnownBy(road, [silas, ysra]), { badge: "Known by 2 Nodes", knowers: null, editable: true });
});
