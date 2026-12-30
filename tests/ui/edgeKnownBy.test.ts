// Pins what the card's Edges list says about who knows an Edge, and whether the DM can change it there (ADR 0034, and its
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

test("a secret link has its level as a badge, as every Edge does, and names its knowers, with nothing to edit", () => {
  assert.deepEqual(edgeKnownBy(link, some(true), names), {
    badge: "Secret",
    knowers: "Known by Silas Quint, Lady Ysra.",
    editable: false,
    source,
  });
});

test("a secret link known to some who do not hide it is Little known", () => {
  assert.equal(edgeKnownBy(link, some(false), names).badge, "Little known");
});

test("a secret link nobody knows says nobody, never everyone", () => {
  assert.deepEqual(edgeKnownBy(link, nobody, names), {
    badge: "Unknown",
    knowers: "Known by nobody in the World. Only you know this.",
    editable: false,
    source,
  });
});

test("a secret link everyone knows says so, and still has nothing to edit", () => {
  assert.deepEqual(edgeKnownBy(link, everyone, names), {
    badge: null,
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

test("an ordinary Edge has its level as a badge, none when it is Public, and its field names the knowers itself", () => {
  assert.deepEqual(edgeKnownBy(road, everyone), { badge: null, knowers: null, editable: true, source: null });
  assert.deepEqual(edgeKnownBy(road, some(false)), { badge: "Little known", knowers: null, editable: true, source: null });
  assert.deepEqual(edgeKnownBy(road, some(true)), { badge: "Secret", knowers: null, editable: true, source: null });
  assert.deepEqual(edgeKnownBy(road, nobody), { badge: "Unknown", knowers: null, editable: true, source: null });
});

test("the badge is the engine's level, not one worked out from the scope and the switch", () => {
  assert.equal(edgeKnownBy(road, { ...some(true), level: "littleKnown" }).badge, "Little known");
  assert.equal(edgeKnownBy(road, { ...everyone, level: "unknown" }).badge, "Unknown");
  assert.equal(edgeKnownBy(link, { ...some(true), level: "littleKnown" }, names).badge, "Little known");
});
