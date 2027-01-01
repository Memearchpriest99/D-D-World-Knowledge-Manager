// Pins what the card's Edges, the Timeline's axis and Tree mode draw for an Audience (ADR 0028 and 0034), and how Tree mode
// marks a Node that is not Public. A whole-module import, so one rule that is missing fails only its own tests.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as secretNodes from "../../src/secretNodes.ts";
import type { KnownBy, KnownByLevel } from "../../src/knownBy.ts";
import * as treeModel from "../../src/treeModel.ts";
import { buildAxisEras, dayIndex, timelineItems, type AxisCalendar, type DatedNodeLike } from "../../src/timelineAxis.ts";

const aldric = { id: 1, title: "Aldric" };
const silas = { id: 4, title: "Silas Quint" };

// ---- the card's Edges --------------------------------------------------------------------------

// Aldric's card: an Edge everyone knows, one only Silas knows, and one everyone knows to a Node hidden from both.
const open = { id: 11, other_id: 2, secret: false };
const silasOnly = { id: 12, other_id: 3, secret: false };
const toHidden = { id: 13, other_id: 6, secret: false };
const cardEdges = [open, silasOnly, toHidden];
const everyone: KnownBy = { scope: "everyone", beingHidden: false, knowers: [], level: "public" };
const nobody: KnownBy = { scope: "nobody", beingHidden: false, knowers: [], level: "unknown" };
const bySilas: KnownBy = { scope: "some", beingHidden: false, knowers: [silas], level: "littleKnown" };
const known = new Map([[11, everyone], [12, bySilas], [13, everyone]]);
// The ids of the Nodes on the list that the Audience sees: Node 6 is hidden from it.
const visible = new Set([2, 3]);

test("the card's Edges leave out one whose own Known by list leaves the Audience out", () => {
  assert.deepEqual(secretNodes.cardEdgesInView([open, silasOnly], known, visible, aldric.id), [open]);
  assert.deepEqual(secretNodes.cardEdgesInView([open, silasOnly], known, visible, silas.id), [open, silasOnly]);
});

test("the card's Edges leave out one to a hidden Node, even when the Audience knows the Edge", () => {
  assert.deepEqual(secretNodes.cardEdgesInView(cardEdges, known, visible, silas.id), [open, silasOnly]);
  const knownToSilas = new Map([[13, bySilas]]);
  assert.deepEqual(secretNodes.cardEdgesInView([toHidden], knownToSilas, visible, silas.id), []);
});

test("the card's Edges leave out one that nobody knows, for every Audience", () => {
  const lists = new Map([[11, nobody]]);
  for (const viewer of [aldric.id, silas.id, 0]) assert.deepEqual(secretNodes.cardEdgesInView([open], lists, visible, viewer), []);
  assert.deepEqual(secretNodes.cardEdgesInView([open], lists, visible, null), [open], "the DM sees it");
});

test("an Edge whose Known by is not in the answer is left out for an Audience, never taken as public", () => {
  // The engine lists every Edge of the Node, so a missing one is an Edge made since the answer.
  assert.deepEqual(secretNodes.cardEdgesInView([open], new Map(), visible, aldric.id), []);
  assert.deepEqual(secretNodes.cardEdgesInView([open], new Map(), visible, null), [open]);
});

test("no Edge is drawn for an Audience until the Known by lists are read, and the DM does not wait", () => {
  assert.deepEqual(secretNodes.cardEdgesInView(cardEdges, null, visible, aldric.id), []);
  assert.deepEqual(secretNodes.cardEdgesInView(cardEdges, null, new Set(), null), cardEdges);
});

test("the DM's card keeps every Edge, and an Audience that is Node 0 is still an Audience", () => {
  assert.deepEqual(secretNodes.cardEdgesInView(cardEdges, known, new Set(), null), cardEdges);
  assert.deepEqual(secretNodes.cardEdgesInView(cardEdges, known, visible, 0), [open]);
});

test("an Edge to a Node that is not in the loaded list is left out for an Audience, and drawn for the DM", () => {
  // An undone delete: the Edge is back before the Node list is, so nothing says yet whether its other end is secret.
  const returning = { id: 14, other_id: 99, secret: false };
  const withIt = new Map([...known, [14, everyone] as const]);
  assert.deepEqual(secretNodes.cardEdgesInView([open, returning], withIt, visible, silas.id), [open]);
  assert.deepEqual(secretNodes.cardEdgesInView([open, returning], known, new Set(), null), [open, returning]);
});

test("the ids an Audience sees leave out the Nodes it does not know", () => {
  const nodes = [
    { id: 2, title: "Market", known_by: everyone },
    { id: 5, title: "The Cult", known_by: bySilas },
    { id: 6, title: "The Relic", known_by: nobody },
  ];
  assert.deepEqual([...secretNodes.visibleNodeIds(nodes, silas.id)], [2, 5]);
  assert.deepEqual([...secretNodes.visibleNodeIds(nodes, aldric.id)], [2]);
  assert.deepEqual([...secretNodes.visibleNodeIds(nodes, null)], [2, 5, 6]);
});

test("the knowers and the Known by picker are drawn only for the DM, and only once the lists are read", () => {
  // Over unread lists the picker would say "known to everyone", and a click would save that over the real list.
  assert.equal(secretNodes.edgeKnownByShown(null, null), false);
  assert.equal(secretNodes.edgeKnownByShown(null, new Map()), true);
  assert.equal(secretNodes.edgeKnownByShown(null, known), true);
  for (const viewer of [aldric.id, 0]) {
    assert.equal(secretNodes.edgeKnownByShown(viewer, known), false);
    assert.equal(secretNodes.edgeKnownByShown(viewer, null), false);
  }
});

test("a card whose Edges are all left out says so without a count, and one with none says there are none yet", () => {
  assert.equal(secretNodes.noEdgesText(0, 0), "No Edges yet.");
  assert.equal(secretNodes.noEdgesText(1, 0), "No Edges in this view.");
  assert.equal(secretNodes.noEdgesText(7, 0), "No Edges in this view.");
  assert.equal(secretNodes.noEdgesText(7, 1), null);
});

test("a Session Log's proposals are drawn only for the DM", () => {
  assert.equal(secretNodes.proposalsShown(true, null), true);
  assert.equal(secretNodes.proposalsShown(false, null), false);
  assert.equal(secretNodes.proposalsShown(true, aldric.id), false);
  assert.equal(secretNodes.proposalsShown(true, 0), false);
});

// ---- the card's wiring that no e2e can stage: a failed read of the lists -----------------------

const source = (file: string) => readFileSync(new URL(`../../src/${file}`, import.meta.url), "utf8").replace(/^\s*\/\/.*$/gm, "");

/** The top-level arguments of the first call to `name` that is not its import, or null when there is no call. */
function argsOf(text: string, name: string): string[] | null {
  const start = text.search(new RegExp(`\\b${name}\\(`));
  if (start === -1) return null;
  const args = [""];
  let depth = 1;
  for (const c of text.slice(start + name.length + 1)) {
    if (")]}".includes(c)) depth -= 1;
    if (depth === 0) break;
    if (c === "," && depth === 1) args.push("");
    else args[args.length - 1] += c;
    if ("([{".includes(c)) depth += 1;
  }
  return args.map((a) => a.trim());
}

/** Whether the lists given to `name` (its argument `index`) stay null while unread, rather than turn into an empty map. */
function unreadStaysNull(text: string, name: string, index: number): boolean {
  const arg = argsOf(text, name)?.[index];
  if (arg === undefined) return false;
  // A plain name is looked up; an expression is judged as it stands.
  const value = /^\w+$/.test(arg) ? (new RegExp(`\\bconst ${arg}\\b[^=]*=([^;]*);`).exec(text)?.[1] ?? "") : arg;
  return /=== null \? null :/.test(value) && !/\?\?|\|\||new Map|\[\s*\]/.test(value);
}

test("Edges.tsx hands on unread lists as null, so a failed read never passes for \"everyone knows\"", () => {
  const text = source("Edges.tsx");
  assert.ok(unreadStaysNull(text, "cardEdgesInView", 1), "what decides the drawn Edges");
  assert.ok(unreadStaysNull(text, "edgeKnownByShown", 1), "what decides the knowers and the picker");
});

test("the unread-lists scan accepts null handed on, and flags an empty map in its place", () => {
  const call = "const shown = cardEdgesInView(edges, lists, visibleNodeIds(others, viewAs), viewAs);";
  const ok = (text: string) => unreadStaysNull(text, "cardEdgesInView", 1);
  assert.equal(ok(`const lists = useMemo(() => (list === null ? null : byId(list)), [list]); ${call}`), true);
  assert.equal(ok("cardEdgesInView(edges, list === null ? null : byId, visible, viewAs)"), true);
  assert.equal(ok(`const lists = useMemo(() => byId(list ?? []), [list]); ${call}`), false);
  assert.equal(ok(`const lists = list === null ? new Map() : byId(list); ${call}`), false);
  assert.equal(ok("cardEdgesInView(edges, list === null ? null : (byId ?? new Map()), visible, viewAs)"), false);
  assert.equal(ok(""), false);
});

test("the card, the Edges list, the Edge bar and the secret rows draw the level with no condition on who is looking", () => {
  // Each asks the one rule for a badge, of the value's own level. A test of the viewer beside it would hide it in View as.
  for (const [file, value] of [
    ["Nodes.tsx", "node.level"],
    ["Edges.tsx", "edge.level"],
    ["EdgeActionBar.tsx", "found.level"],
    ["CardSecrets.tsx", "row.knownBy.level"],
  ]) {
    const line = source(file).split("\n").find((l) => l.includes("levelBadge(")) ?? "";
    assert.equal(argsOf(line, "levelBadge")?.[0], value, file);
    assert.doesNotMatch(line, /viewAs|showsKnownBy|knownBy &&/, file);
  }
});

// ---- what closes when the View changes ---------------------------------------------------------

/** The dependencies of every effect that does nothing but reset state and calls `reset`. */
function resetDeps(text: string, reset: string): string[][] {
  return [...text.matchAll(/useEffect\(\(\) => \{([^{}]*)\}, \[([^\]]*)\]\);/g)]
    .filter((m) => m[1].includes(reset))
    .map((m) => m[2].split(",").map((d) => d.trim()));
}

for (const [what, reset] of [
  ["the Edge bar", "setSelectedEdge(null);"],
  ["the Graph tooltip", "setHover(null);"],
]) {
  test(`${what} closes when View as changes and when Hidden or Ghosted does`, () => {
    // viewRequest is the text key of the View: the Audience, the preference and the date.
    const follows = (deps: string[]) => deps.includes("viewRequest") || (deps.includes("viewAs") && deps.includes("asOfPreference"));
    const found = resetDeps(source("EgoGraph.tsx"), reset);
    assert.ok(found.some(follows), `an effect with ${reset} depends on: ${JSON.stringify(found)}`);
  });
}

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
    { id: 1, known_by: everyone },
    { id: 6, known_by: bySilas },
    { id: 7, known_by: nobody },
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

const treeItem = (level: KnownByLevel, over = {}) => ({
  node: { id: 5, title: "The Cult", level },
  depth: 0,
  tier: null,
  inferred: false,
  parent_id: null,
  mismatch: false,
  child_ids: [],
  ...over,
});

test("Tree mode's canvas label marks a Node that is not Public, before the warning and the hidden children", () => {
  for (const viewer of [null, silas.id, 0]) {
    const label = (item: ReturnType<typeof treeItem>, loaded: number[]) => treeModel.treeLabel(item, new Set(loaded), viewer);
    assert.equal(label(treeItem("littleKnown"), [5]), "The Cult (little known)");
    assert.equal(label(treeItem("secret"), [5]), "The Cult (secret)");
    assert.equal(label(treeItem("unknown"), [5]), "The Cult (unknown)");
    assert.equal(label(treeItem("littleKnown", { mismatch: true, child_ids: [7, 8] }), [5, 7]), "The Cult (little known) (!) (+1 more)");
    assert.equal(label(treeItem("public", { mismatch: true }), [5]), "The Cult (!)");
  }
});

test("the Tree outline marks a Node that is not Public", () => {
  for (const viewer of [null, silas.id, 0]) {
    const title = (level: KnownByLevel) => treeModel.outlineRows([treeItem(level)], new Set(), viewer)[0].title;
    assert.equal(title("littleKnown"), "The Cult (little known)");
    assert.equal(title("secret"), "The Cult (secret)");
    assert.equal(title("unknown"), "The Cult (unknown)");
    assert.equal(title("public"), "The Cult");
  }
});

test("Tree mode's canvas label and outline mark a Node with secrets for the DM alone (ticket 08)", () => {
  const item = treeItem("secret", { node: { id: 5, title: "The Cult", level: "secret", secrets: [{ id: 12 }] }, mismatch: true });
  assert.equal(treeModel.treeLabel(item, new Set([5]), null), "The Cult (secret, has secrets) (!)");
  assert.equal(treeModel.treeLabel(item, new Set([5]), aldric.id), "The Cult (secret) (!)");
  assert.equal(treeModel.outlineRows([item], new Set(), null)[0].title, "The Cult (secret, has secrets)");
  assert.equal(treeModel.outlineRows([item], new Set(), aldric.id)[0].title, "The Cult (secret)");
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
