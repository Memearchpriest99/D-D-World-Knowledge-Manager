// Pins what the card's Edges list says to the DM about who knows an Edge beside its level, and whether the DM can change it there (ADR 0034, and its
// amendment of 2026-12-30). A secret link follows its secret, so its knowers are text and never a picker, and
// it names the secrets that decide it.
import { test } from "node:test";
import assert from "node:assert/strict";
import * as audiences from "../../src/audiences.ts";
import type { KnownBy } from "../../src/knownBy.ts";

const edgeKnownBy = (edge: { secret: boolean }, known: KnownBy, secrets: string[] = []) => audiences.edgeKnownBy(edge, known, secrets);
const silas = { id: 4, title: "Silas Quint" };
const ysra = { id: 9, title: "Lady Ysra" };
const source = 'Its Known by comes from its secret: secret 2 on "Duke Perrin".';
const names = ['secret 2 on "Duke Perrin"'];
const link = { secret: true };
const road = { secret: false };

const everyone: KnownBy = { scope: "everyone", beingHidden: false, knowers: [], level: "public" };
const nobody: KnownBy = { scope: "nobody", beingHidden: false, knowers: [], level: "unknown" };
const some = (beingHidden: boolean): KnownBy => ({
  scope: "some",
  beingHidden,
  knowers: [silas, ysra],
  level: beingHidden ? "secret" : "littleKnown",
});

test("a secret link names its knowers, with nothing to edit", () => {
  assert.deepEqual(edgeKnownBy(link, some(true), names), {
    knowers: "Known by Silas Quint, Lady Ysra.",
    editable: false,
    source,
  });
});

test("a secret link nobody knows says nobody, never everyone", () => {
  assert.deepEqual(edgeKnownBy(link, nobody, names), {
    knowers: "Known by nobody in the World. Only you know this.",
    editable: false,
    source,
  });
});

test("a secret link everyone knows says so, and still has nothing to edit", () => {
  assert.deepEqual(edgeKnownBy(link, everyone, names), {
    knowers: "Known to everyone.",
    editable: false,
    source,
  });
});

test("a secret link names every secret behind it, and says so when none is left", () => {
  const two = ['secret 1 on "Duke Perrin"', 'secret 3 on "Duke Perrin"'];
  assert.equal(
    edgeKnownBy(link, nobody, two).source,
    'Its Known by comes from its secrets: secret 1 on "Duke Perrin", secret 3 on "Duke Perrin".',
  );
  assert.equal(edgeKnownBy(link, nobody, []).source, "Its Known by comes from its secret, and no secret names it now.");
});

test("an ordinary Edge says nothing here, since its field names the knowers itself", () => {
  for (const known of [everyone, some(false), some(true), nobody]) {
    assert.deepEqual(edgeKnownBy(road, known), { knowers: null, editable: true, source: null });
  }
});
