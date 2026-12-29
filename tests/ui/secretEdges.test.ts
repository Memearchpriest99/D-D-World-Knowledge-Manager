// Pins how a secret link is drawn and who sees it on the card (ADR 0034, secrets-and-knowers ticket 06). The engine derives
// who knows it from its secrets, and an empty list is nobody. Ordinary Edges are pinned in viewAsScreen and edgeState.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { edgeClasses, edgeLabel } from "../../src/edgeState.ts";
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

// ---- the card during View as -------------------------------------------------------------------

const link = { id: 11, other_id: 2, secret: true };
const road = { id: 12, other_id: 3, secret: false };
const visible = new Set([2, 3]);

test("the card's Edges leave out a secret link nobody knows, whether its list is empty or missing", () => {
  for (const lists of [new Map([[11, []]]), new Map()]) {
    for (const viewer of [aldric.id, silas.id, 0]) {
      assert.deepEqual(cardEdgesInView([link, road], lists, visible, viewer), [road]);
    }
    assert.deepEqual(cardEdgesInView([link, road], lists, visible, null), [link, road], "the DM sees it");
  }
});

test("the card's Edges show a secret link to an Audience that knows it, and only when it sees the other Node", () => {
  const lists = new Map([[11, [silas]]]);
  assert.deepEqual(cardEdgesInView([link, road], lists, visible, silas.id), [link, road]);
  assert.deepEqual(cardEdgesInView([link, road], lists, visible, aldric.id), [road]);
  assert.deepEqual(cardEdgesInView([link, road], lists, new Set([3]), silas.id), [road]);
});
