// Pins what the card's Edges, the Timeline's axis and Tree mode draw for an Audience (ADR 0028 and 0034), and how Tree mode
// marks a secret Node for the DM. A whole-module import, so one rule that is missing fails only its own tests.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as secretNodes from "../../src/secretNodes.ts";
import * as treeModel from "../../src/treeModel.ts";
import { buildAxisEras, dayIndex, timelineItems, type AxisCalendar, type DatedNodeLike } from "../../src/timelineAxis.ts";

const aldric = { id: 1, title: "Aldric" };
const silas = { id: 4, title: "Silas Quint" };

// ---- the card's Edges --------------------------------------------------------------------------

// Aldric's card: an Edge everyone knows, one only Silas knows, and one everyone knows to a Node hidden from both.
const open = { id: 11, other_id: 2 };
const silasOnly = { id: 12, other_id: 3 };
const toHidden = { id: 13, other_id: 6 };
const cardEdges = [open, silasOnly, toHidden];
const audiences = new Map([[12, [silas]]]);
const hidden = new Set([6]);

test("the card's Edges leave out one whose own Known by list leaves the Audience out", () => {
  assert.deepEqual(secretNodes.cardEdgesInView([open, silasOnly], audiences, new Set(), aldric.id), [open]);
  assert.deepEqual(secretNodes.cardEdgesInView([open, silasOnly], audiences, new Set(), silas.id), [open, silasOnly]);
});

test("the card's Edges leave out one to a hidden Node, even when the Audience knows the Edge", () => {
  assert.deepEqual(secretNodes.cardEdgesInView(cardEdges, audiences, hidden, silas.id), [open, silasOnly]);
  const known = new Map([[13, [silas]]]);
  assert.deepEqual(secretNodes.cardEdgesInView([toHidden], known, hidden, silas.id), []);
});

test("an empty Known by list on an ordinary Edge still means everyone", () => {
  assert.deepEqual(secretNodes.cardEdgesInView([open], new Map([[11, []]]), new Set(), aldric.id), [open]);
  assert.deepEqual(secretNodes.cardEdgesInView([open], new Map(), new Set(), aldric.id), [open]);
});

test("no Edge is drawn for an Audience until the Known by lists are read, and the DM does not wait", () => {
  assert.deepEqual(secretNodes.cardEdgesInView(cardEdges, null, hidden, aldric.id), []);
  assert.deepEqual(secretNodes.cardEdgesInView(cardEdges, null, new Set(), null), cardEdges);
});

test("the DM's card keeps every Edge, and an Audience that is Node 0 is still an Audience", () => {
  assert.deepEqual(secretNodes.cardEdgesInView(cardEdges, audiences, new Set(), null), cardEdges);
  assert.deepEqual(secretNodes.cardEdgesInView(cardEdges, audiences, hidden, 0), [open]);
});

// ---- the Timeline's axis -----------------------------------------------------------------------

const calendar: AxisCalendar = { months: Array.from({ length: 12 }, () => ({ days: 30 })), leap: null };
const datedEvent = (nodeId: number, year: number): DatedNodeLike => ({
  nodeId,
  title: `N${nodeId}`,
  kind: "event",
  start: { date: { year, month: 1, day: 1, precision: "day", about: false }, display: `${year}` },
  end: null,
  repeat: null,
});

test("a hidden Event far away does not stretch the Timeline's axis or its Era", () => {
  const near = datedEvent(1, 500);
  const before = datedEvent(6, -9000);
  const after = datedEvent(7, 9000);
  const nodes = [
    { id: 1, secret: false, knowers: [] },
    { id: 6, secret: true, knowers: [silas] },
    { id: 7, secret: true, knowers: [] },
  ];
  const present = { year: 1000, month: 1, day: 1 };
  const axis = (viewer: number | null) => {
    const items = timelineItems(calendar, secretNodes.datedInView([before, near, after], nodes, viewer));
    const [era] = buildAxisEras(calendar, [{ name: "First", start: null, secret: false }], items, present);
    return [era.startDay, era.endDay];
  };
  const day = (year: number) => dayIndex(calendar, { year, month: 1, day: 1 });
  assert.deepEqual(axis(aldric.id), [day(500), day(1000)]);
  assert.deepEqual(axis(silas.id), [day(-9000), day(1000)]);
  assert.deepEqual(axis(null), [day(-9000), day(9000) + 1]);
});

test("a dated Node that is not in the Node list is left out for an Audience", () => {
  assert.deepEqual(secretNodes.datedInView([{ nodeId: 9 }], [], aldric.id), []);
  assert.deepEqual(secretNodes.datedInView([{ nodeId: 9 }], [], null), [{ nodeId: 9 }]);
});

// ---- Tree mode ---------------------------------------------------------------------------------

const treeItem = (secret: boolean, over = {}) => ({
  node: { id: 5, title: "The Cult", secret },
  depth: 0,
  tier: null,
  inferred: false,
  parent_id: null,
  mismatch: false,
  child_ids: [],
  ...over,
});

test("Tree mode's canvas label marks a secret Node, before the warning and the hidden children", () => {
  assert.equal(treeModel.treeLabel(treeItem(true), new Set([5])), "The Cult (secret)");
  assert.equal(treeModel.treeLabel(treeItem(true, { mismatch: true, child_ids: [7, 8] }), new Set([5, 7])), "The Cult (secret) (!) (+1 more)");
  assert.equal(treeModel.treeLabel(treeItem(false, { mismatch: true }), new Set([5])), "The Cult (!)");
});

test("the Tree outline marks a secret Node", () => {
  assert.equal(treeModel.outlineRows([treeItem(true)], new Set())[0].title, "The Cult (secret)");
  assert.equal(treeModel.outlineRows([treeItem(false)], new Set())[0].title, "The Cult");
});

test("Tree mode says that the Audience does not know a hidden focus, not that it contains nothing", () => {
  const note = "Aldric does not know this Node.";
  assert.equal(treeModel.treeNote([], 5, note), note);
  assert.equal(treeModel.treeNote([], 5, null), "This Node contains nothing yet.");
  assert.equal(treeModel.treeNote([5], 5, null), "This Node contains nothing yet.");
  assert.equal(treeModel.treeNote([], null, null), "No containment links yet. Create a child under a Node to build the tree.");
  assert.equal(treeModel.treeNote([5, 6], 5, null), null);
  // No answer yet: the hidden focus is already known, but nothing can be said about what a shown one contains.
  assert.equal(treeModel.treeNote(null, 5, note), note);
  assert.equal(treeModel.treeNote(null, 5, null), null);
});

// A failed or slow query cannot be staged in the real app, so the dependency itself is pinned: `data` is null as soon as
// View as changes, `loaded` still holds the old View's answer.
test("the Tree canvas is rebuilt from the answer for this View, so an old View's canvas is emptied at once", () => {
  const text = readFileSync(new URL("../../src/TreeMode.tsx", import.meta.url), "utf8");
  const build = text.indexOf('setCanvasProbe("tree", cy');
  assert.notEqual(build, -1, "the scan finds the effect that builds the canvas");
  const deps = /\n {2}\}, \[([^\]]*)\]\);/.exec(text.slice(build))?.[1].split(",").map((d) => d.trim()) ?? [];
  assert.ok(deps.includes("data"), `the canvas effect depends on: ${deps.join(", ")}`);
  assert.ok(!deps.includes("loaded"), "loaded is the last answer for any View");
});
