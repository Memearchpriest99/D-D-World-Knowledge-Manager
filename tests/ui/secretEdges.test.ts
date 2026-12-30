// Pins how a secret link, and an Edge that is not Public, is drawn, and who sees a secret link on the card (ADR 0034 and its
// amendment of 2026-12-30). The engine derives who knows a link from its secrets. Ordinary Edges on the card are pinned in
// viewAsScreen, and their other marks in edgeState.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { edgeClasses, edgeLabel } from "../../src/edgeState.ts";
import type { KnownBy } from "../../src/knownBy.ts";
import { cardEdgesInView } from "../../src/secretNodes.ts";

const aldric = { id: 1, title: "Aldric" };
const silas = { id: 4, title: "Silas Quint" };

// ---- the canvas mark ---------------------------------------------------------------------------

test("a secret link says so in words on the canvas, before its other marks", () => {
  const state = { time_state: "current", certainty: "canon", secret: true } as const;
  assert.equal(edgeLabel("is mentioned", state), "is mentioned (secret)");
  assert.equal(edgeLabel("secretly serves", { ...state, time_state: "past", certainty: "rumor" }), "secretly serves (secret) (past) ?");
  assert.equal(edgeLabel("rules", { ...state, secret: false }), "rules");
});

test("a secret link has its own class, beside the past and rumor ones", () => {
  const state = { time_state: "current", certainty: "canon", secret: true } as const;
  assert.deepEqual(edgeClasses(state), ["secret"]);
  assert.deepEqual(edgeClasses({ ...state, time_state: "past", certainty: "rumor" }).sort(), ["past", "rumor", "secret"]);
  assert.deepEqual(edgeClasses({ ...state, secret: false }), []);
});

const edge = { time_state: "current", certainty: "canon", secret: false } as const;

test("a secret link keeps its one mark whatever its level and whoever is looking", () => {
  for (const level of ["secret", "unknown", null] as const) {
    for (const viewer of [null, silas.id]) {
      const link = { ...edge, secret: true, level };
      assert.equal(edgeLabel("is mentioned", link, viewer), "is mentioned (secret)");
      assert.deepEqual(edgeClasses(link, viewer), ["secret"]);
    }
  }
});

test("an Edge that is not Public says its level in words, before its other marks", () => {
  assert.equal(edgeLabel("rules", { ...edge, level: "public" }, null), "rules");
  assert.equal(edgeLabel("rules", { ...edge, level: "littleKnown" }, null), "rules (little known)");
  assert.equal(edgeLabel("rules", { ...edge, level: "secret" }, null), "rules (secret)");
  assert.equal(edgeLabel("rules", { ...edge, level: "unknown" }, null), "rules (unknown)");
  const past = { ...edge, time_state: "past", certainty: "rumor", level: "littleKnown" } as const;
  assert.equal(edgeLabel("ruled", past, null), "ruled (little known) (past) ?");
});

test("an Edge that is not Public has a class for its level, beside the past and rumor ones", () => {
  assert.deepEqual(edgeClasses({ ...edge, level: "public" }, null), []);
  assert.deepEqual(edgeClasses({ ...edge, level: "littleKnown" }, null), ["little-known"]);
  assert.deepEqual(edgeClasses({ ...edge, level: "secret" }, null), ["secret"]);
  assert.deepEqual(edgeClasses({ ...edge, level: "unknown" }, null), ["unknown"]);
  const past = { ...edge, time_state: "past", certainty: "rumor", level: "unknown" } as const;
  assert.deepEqual(edgeClasses(past, null).sort(), ["past", "rumor", "unknown"]);
});

test("View as draws no level, and neither does a caller that names no viewer", () => {
  for (const level of ["littleKnown", "secret", "unknown"] as const) {
    for (const viewer of [silas.id, 0, undefined]) {
      assert.equal(edgeLabel("rules", { ...edge, level }, viewer), "rules");
      assert.deepEqual(edgeClasses({ ...edge, level }, viewer), []);
    }
  }
});

// theme.ts reads its colours from the page, so its rules are read from the source. As in Cytoscape, the last rule that
// matches an Edge decides each property.
function canvasStyle(...classes: string[]): Record<string, string> {
  const theme = readFileSync(new URL("../../src/theme.ts", import.meta.url), "utf8");
  const style: Record<string, string> = {};
  for (const [, selector, body] of theme.matchAll(/selector: "edge\.([\w.-]+)", style: \{([^}]*)\}/g)) {
    if (!selector.split(".").every((c) => classes.includes(c))) continue;
    for (const [, name, value] of body.matchAll(/"?([\w-]+)"?: ("[^"]*"|\[[^\]]*\]|\w+)/g)) style[name] = value;
  }
  return style;
}

test("a secret link has a fine dash, a rumored one stays dotted and a past one stays muted", () => {
  const plain = canvasStyle("secret");
  assert.equal(plain["line-style"], '"dashed"');
  assert.ok(plain["line-dash-pattern"], "its dash is not that of a past Edge");
  assert.equal(plain["line-color"], undefined, "its colour is the ordinary one");

  assert.equal(canvasStyle("secret", "rumor")["line-style"], '"dotted"');

  const past = canvasStyle("secret", "past");
  for (const part of ["line-color", "target-arrow-color", "color"]) assert.equal(past[part], "muted", part);
  assert.equal(past["line-style"], '"dashed"');
});

test("each level that is not Public has a fine dash too, and a rumored or past one keeps its own style", () => {
  for (const level of ["little-known", "unknown"]) {
    const plain = canvasStyle(level);
    assert.equal(plain["line-style"], '"dashed"', level);
    assert.ok(plain["line-dash-pattern"], `${level}: its dash is not that of a past Edge`);
    assert.equal(plain["line-color"], undefined, `${level}: its colour is the ordinary one`);
    assert.equal(canvasStyle(level, "rumor")["line-style"], '"dotted"', level);
    assert.equal(canvasStyle(level, "past")["line-color"], "muted", level);
  }
});

// ---- the card during View as -------------------------------------------------------------------

const link = { id: 11, other_id: 2, secret: true };
const road = { id: 12, other_id: 3, secret: false };
const visible = new Set([2, 3]);
const everyone: KnownBy = { scope: "everyone", beingHidden: false, knowers: [], level: "public" };
const nobody: KnownBy = { scope: "nobody", beingHidden: false, knowers: [], level: "unknown" };
const bySilas: KnownBy = { scope: "some", beingHidden: true, knowers: [silas], level: "secret" };

test("the card's Edges leave out a secret link nobody knows", () => {
  const known = new Map([[11, nobody], [12, everyone]]);
  for (const viewer of [aldric.id, silas.id, 0]) {
    assert.deepEqual(cardEdgesInView([link, road], known, visible, viewer), [road]);
  }
  assert.deepEqual(cardEdgesInView([link, road], known, visible, null), [link, road], "the DM sees it");
});

test("the card's Edges show a secret link to an Audience that knows it, and only when it sees the other Node", () => {
  const known = new Map([[11, bySilas], [12, everyone]]);
  assert.deepEqual(cardEdgesInView([link, road], known, visible, silas.id), [link, road]);
  assert.deepEqual(cardEdgesInView([link, road], known, visible, aldric.id), [road]);
  assert.deepEqual(cardEdgesInView([link, road], known, new Set([3]), silas.id), [road]);
});
