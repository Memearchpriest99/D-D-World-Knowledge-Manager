// Pins what the UI does with a Node that is not Public (ADR 0034, known-by ticket 06): its marker on the DM's canvas, and
// what the card and the Timeline leave out during View as. They read unfiltered lists, so the UI applies the rule there.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import type { AudienceNode } from "../../src/audiences.ts";
import { isPublic, type KnownBy } from "../../src/knownBy.ts";
import * as secretNodes from "../../src/secretNodes.ts";
import {
  canvasTitle,
  hiddenFocusText,
  hiddenFromView,
  nodesInView,
  secretsInView,
  showsKnownBy,
} from "../../src/secretNodes.ts";

const everyone: KnownBy = { scope: "everyone", beingHidden: false, knowers: [], level: "public" };
const nobody: KnownBy = { scope: "nobody", beingHidden: false, knowers: [], level: "unknown" };
const only = (...knowers: AudienceNode[]): KnownBy => ({ scope: "some", beingHidden: false, knowers, level: "littleKnown" });
const hiddenBy = (...knowers: AudienceNode[]): KnownBy => ({ scope: "some", beingHidden: true, knowers, level: "secret" });
const aldric = { id: 1, title: "Aldric" };
const silas = { id: 4, title: "Silas Quint" };
const market = { id: 2, title: "Market", known_by: everyone };
const cult = { id: 5, title: "The Cult", known_by: hiddenBy(silas) };
const relic = { id: 6, title: "The Relic", known_by: nobody };
const guild = { id: 7, title: "The Guild", known_by: only(silas) };

// ---- the marker --------------------------------------------------------------------------------

test("the canvas says the level of a Node that is not Public in words, and a public Node has its title alone", () => {
  assert.equal(canvasTitle(cult, null), "The Cult (secret)");
  assert.equal(canvasTitle(relic, null), "The Relic (unknown)");
  assert.equal(canvasTitle(guild, null), "The Guild (little known)");
  assert.equal(canvasTitle(market, null), "Market");
});

test("the mark is the engine's level, not one worked out from the scope and the switch", () => {
  assert.equal(canvasTitle({ ...cult, known_by: { ...hiddenBy(silas), level: "littleKnown" } }, null), "The Cult (little known)");
});

test("a Node has a style of its own exactly when it has a level in words, and only for the DM", () => {
  for (const node of [cult, relic, guild]) {
    assert.equal(secretNodes.levelClass(node, null), "not-public");
    for (const viewer of [silas.id, aldric.id, 0, undefined]) assert.equal(secretNodes.levelClass(node, viewer), "");
  }
  assert.equal(secretNodes.levelClass(market, null), "");
  for (const viewer of [silas.id, 0]) assert.equal(secretNodes.levelClass({ known_by: null }, viewer), "");
});

test("the legend explains the style and the words", () => {
  assert.equal(secretNodes.NODE_LEVEL_LEGEND, "Dotted outline, with the level in brackets: a Node not known to everyone");
});

test("the canvas style of a Node that is not Public is a dotted outline, which a ghosted or blocked Node replaces", () => {
  // theme.ts reads its colours from the page, so its rules are read from the source. In Cytoscape the last rule wins.
  const theme = readFileSync(new URL("../../src/theme.ts", import.meta.url), "utf8");
  const body = /selector: "node\.not-public",\s*style: \{([^}]*)\}/.exec(theme)?.[1];
  assert.ok(body, "theme.ts has a rule for node.not-public");
  assert.match(body, /"border-style": "dotted"/);
  assert.doesNotMatch(body, /color/, "its colour is the ordinary one");
  const at = (name: string) => theme.indexOf(`selector: "node.${name}"`);
  assert.ok(at("focus") < at("not-public"), "after the focus, or the focus would hide it");
  for (const later of ["as-of-ghost", "blocked"]) assert.ok(at("not-public") < at(later), `before ${later}`);
});

test("the canvas marks no Node for an Audience, whatever its level, and none where no viewer is named", () => {
  for (const node of [cult, relic, guild, market]) {
    for (const viewer of [silas.id, aldric.id, 0]) assert.equal(canvasTitle(node, viewer), node.title);
    assert.equal(canvasTitle(node), node.title);
    // What the engine answers for an Audience: it does not say who knows the Node.
    assert.equal(canvasTitle({ ...node, known_by: null }, silas.id), node.title);
  }
});

test("a Node is public only at that level, and one whose level is not said is not taken as public", () => {
  assert.equal(isPublic(everyone), true);
  for (const known of [nobody, only(silas), hiddenBy(silas), null]) assert.equal(isPublic(known), false);
});

test("the canvas title says which marks a Node has: its level, has secrets, or both (ticket 08)", () => {
  const secrets = [{ id: 12 }];
  assert.equal(canvasTitle({ ...market, secrets }, null), "Market (has secrets)");
  assert.equal(canvasTitle({ ...cult, secrets }, null), "The Cult (secret, has secrets)");
  assert.equal(canvasTitle({ ...guild, secrets }, null), "The Guild (little known, has secrets)");
  assert.equal(canvasTitle({ ...cult, secrets: [] }, null), "The Cult (secret)");
});

test("the canvas title leaves out has secrets for an Audience, and where no viewer is named", () => {
  const secrets = [{ id: 12 }];
  assert.equal(canvasTitle({ ...market, secrets }, silas.id), "Market");
  assert.equal(canvasTitle({ ...cult, secrets }, silas.id), "The Cult");
  assert.equal(canvasTitle({ ...market, secrets }), "Market");
});

// ---- View as -----------------------------------------------------------------------------------

test("View as hides a Node from an Audience that does not know it, whether or not those who do hide it", () => {
  for (const known of [cult, guild]) {
    assert.equal(hiddenFromView(known, aldric.id), true);
    assert.equal(hiddenFromView(known, silas.id), false);
  }
  assert.equal(hiddenFromView(market, aldric.id), false);
  for (const viewer of [aldric.id, silas.id, market.id, relic.id]) {
    assert.equal(hiddenFromView(relic, viewer), true, `Node ${viewer} is nobody who knows it`);
  }
});

test("viewing as the Node itself hides it unless it is listed", () => {
  assert.equal(hiddenFromView(cult, cult.id), true);
  assert.equal(hiddenFromView({ known_by: hiddenBy({ id: cult.id, title: "The Cult" }) }, cult.id), false);
});

test("only these with no knower left, and a Node whose Known by is not said, are hidden from every Audience", () => {
  for (const known_by of [only(), hiddenBy(), null]) {
    for (const viewer of [aldric.id, silas.id, 0]) assert.equal(hiddenFromView({ known_by }, viewer), true);
  }
});

test("the DM's view hides no Node, no secret and no Edge", () => {
  const all = [market, cult, relic];
  assert.deepEqual(nodesInView(all, null), all);
  const lie = { text: "a", knownBy: nobody };
  assert.deepEqual(secretsInView([lie], null), [lie]);
  assert.equal(showsKnownBy(null), true);
});

test("the Timeline's Nodes under View as leave out those the Audience does not know, in the same order", () => {
  const all = [relic, market, cult];
  assert.deepEqual(nodesInView(all, silas.id), [market, cult]);
  assert.deepEqual(nodesInView(all, aldric.id), [market]);
});

test("the card under View as shows only the secrets the Audience knows", () => {
  const unknown = { key: "15", id: 15, text: "He is a changeling.", knownBy: nobody };
  const hidden = { key: "12", id: 12, text: "He gambles.", knownBy: hiddenBy(silas) };
  const told = { key: "13", id: 13, text: "He limps.", knownBy: only(silas) };
  const open = { key: "14", id: 14, text: "He is a duke.", knownBy: everyone };
  const rows = [unknown, hidden, told, open];
  assert.deepEqual(secretsInView(rows, silas.id), [hidden, told, open]);
  for (const viewer of [aldric.id, 0]) assert.deepEqual(secretsInView(rows, viewer), [open]);
  // The card still holds every row, since a save sends the whole list and the engine deletes what is not in it.
  assert.deepEqual(rows, [unknown, hidden, told, open]);
});

test("a secret for only these with nobody left in the list is shown to no Audience", () => {
  const left: KnownBy = { scope: "some", beingHidden: false, knowers: [], level: "littleKnown" };
  for (const viewer of [aldric.id, silas.id, 0]) assert.deepEqual(secretsInView([{ knownBy: left }], viewer), []);
});

test("no Known by list is shown during View as, not even to an Audience that is Node 0", () => {
  assert.equal(showsKnownBy(silas.id), false);
  assert.equal(showsKnownBy(0), false);
  assert.equal(hiddenFromView(cult, 0), true);
});

test("a hidden focus says that the Audience does not know the Node, and does not name it", () => {
  assert.equal(hiddenFocusText("Aldric"), "Aldric does not know this Node.");
});

// ---- every query that draws a view is asked with the Audience ----------------------------------

const VIEW_QUERIES = ["neighbourhood", "tree_view", "list_unplaced", "resolve_tiers", "hidden_in_view"];

/** Every invoke() of a view query in `text`, with whether its arguments name the Audience. */
function viewCalls(text: string): { command: string; audience: boolean }[] {
  const calls: { command: string; audience: boolean }[] = [];
  for (const m of text.matchAll(/\binvoke\b\s*(?:<[^()]*>)?\s*\(\s*["'`](\w+)["'`]/g)) {
    if (!VIEW_QUERIES.includes(m[1])) continue;
    let depth = 0;
    let end = m.index + m[0].indexOf("(");
    do {
      if (text[end] === "(") depth += 1;
      if (text[end] === ")") depth -= 1;
      end += 1;
    } while (depth > 0 && end < text.length);
    calls.push({ command: m[1], audience: /\baudience\b/.test(text.slice(m.index, end)) });
  }
  return calls;
}

test("every query that draws a view names the Audience", () => {
  const src = new URL("../../src/", import.meta.url);
  const missing: string[] = [];
  const found = new Set<string>();
  for (const file of readdirSync(src).filter((name) => /\.tsx?$/.test(name))) {
    for (const call of viewCalls(readFileSync(new URL(file, src), "utf8"))) {
      found.add(call.command);
      if (!call.audience) missing.push(`${file}: ${call.command}`);
    }
  }
  assert.deepEqual([...found].sort(), [...VIEW_QUERIES].sort(), "the scan sees every view query");
  assert.deepEqual(missing, []);
});

test("the scan flags a call without the Audience and accepts one with it", () => {
  const text = 'invoke<A>("neighbourhood", { ids: f(1) }); invoke("tree_view", { g: f(2), audience }); invoke("list_nodes", {});';
  assert.deepEqual(viewCalls(text), [
    { command: "neighbourhood", audience: false },
    { command: "tree_view", audience: true },
  ]);
});

// ---- the card's queries name no Audience, so the file that asks them applies the rule ----------

const CARD_QUERIES = ["edge_known_by_of_node", "node_edges"];
// The Selected Edge bar reads the one Edge the DM tapped, and closes when View as changes (view-as.e2e.ts).
const ONE_TAPPED_EDGE = "EdgeActionBar.tsx";

/** The card queries `text` asks, and whether it passes Edges through the rule. Comments do not count. */
function cardQueries(text: string): { commands: string[]; filtered: boolean } {
  const code = text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/^\s*\/\/.*$/gm, "");
  return {
    commands: CARD_QUERIES.filter((name) => new RegExp(`["'\`]${name}["'\`]`).test(code)),
    filtered: /\bcardEdgesInView\s*\(/.test(code),
  };
}

test("every file that reads a Node's Edges or who knows them leaves out what the Audience does not know", () => {
  const src = new URL("../../src/", import.meta.url);
  const found = new Set<string>();
  const bypassing: string[] = [];
  for (const file of readdirSync(src).filter((name) => /\.tsx?$/.test(name))) {
    const { commands, filtered } = cardQueries(readFileSync(new URL(file, src), "utf8"));
    for (const command of commands) {
      found.add(command);
      const exempt = file === ONE_TAPPED_EDGE && command === "node_edges";
      if (!filtered && !exempt) bypassing.push(`${file}: ${command}`);
    }
  }
  assert.deepEqual([...found].sort(), CARD_QUERIES, "the scan sees every card query");
  assert.deepEqual(bypassing, []);
});

test("the card scan flags a file that never applies the rule, and a comment or an import does not satisfy it", () => {
  const ask = 'invoke<A[]>("node_edges", { nodeId });';
  assert.deepEqual(cardQueries(ask), { commands: ["node_edges"], filtered: false });
  assert.equal(cardQueries(`import { cardEdgesInView } from "./secretNodes";\n// cardEdgesInView(edges)\n${ask}`).filtered, false);
  assert.equal(cardQueries(`${ask} const drawn = cardEdgesInView(edges, a, h, v);`).filtered, true);
});
