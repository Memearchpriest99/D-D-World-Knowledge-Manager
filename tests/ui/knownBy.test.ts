// Pins the one Known by value in the UI (ADR 0034, amendment of 2026-12-30, known-by ticket 01): its words, its badge, who
// it is known to, and what the field sends while the DM changes it. The engine derives the level, and the UI only words it.
import * as knownByModule from "../../src/knownBy.ts";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import {
  contentOf,
  edgeBadge,
  HIDING_WORDS,
  hidingName,
  isComplete,
  knownById,
  knownBySentence,
  knownTo,
  levelBadge,
  levelWords,
  PICK_SOMEONE,
  sameKnownBy,
  SCOPES,
  scopeName,
  scopeWords,
  withBeingHidden,
  withKnower,
  withScope,
  type KnownBy,
  type KnownByContent,
} from "../../src/knownBy.ts";

const cult = { id: 4, title: "The Cult" };
const market = { id: 9, title: "Market" };

const everyone: KnownBy = { scope: "everyone", beingHidden: false, knowers: [], level: "public" };
const littleKnown: KnownBy = { scope: "some", beingHidden: false, knowers: [cult, market], level: "littleKnown" };
const secret: KnownBy = { scope: "some", beingHidden: true, knowers: [cult], level: "secret" };
const nobody: KnownBy = { scope: "nobody", beingHidden: false, knowers: [], level: "unknown" };

// ---- words -------------------------------------------------------------------------------------

test("the field offers Everyone, Only these and Nobody, in that order", () => {
  assert.deepEqual([...SCOPES], ["everyone", "some", "nobody"]);
  assert.deepEqual(SCOPES.map(scopeWords), ["Everyone", "Only these", "Nobody"]);
});

test("each control starts with its visible words and names what it is for", () => {
  assert.equal(scopeName("everyone", "edge 7"), "Everyone, edge 7");
  assert.equal(scopeName("some", "secret 2"), "Only these, secret 2");
  assert.equal(HIDING_WORDS, "They are hiding it");
  assert.equal(hidingName("edge 7"), "They are hiding it, edge 7");
});

test("each level has its name, and only a level that is not Public has a badge", () => {
  assert.deepEqual((["public", "littleKnown", "secret", "unknown"] as const).map(levelWords), ["Public", "Little known", "Secret", "Unknown"]);
  assert.deepEqual((["public", "littleKnown", "secret", "unknown"] as const).map(levelBadge), [null, "Little known", "Secret", "Unknown"]);
  assert.equal(levelBadge(null), null, "a level the engine does not say is not shown");
});

test("the levels are listed from the widest known to the least, for the filter of the Nodes list", () => {
  assert.deepEqual([...knownByModule.LEVELS], ["public", "littleKnown", "secret", "unknown"]);
});

test("the sentence says who knows it, and that they are hiding it", () => {
  assert.equal(knownBySentence(everyone), "Known to everyone.");
  assert.equal(knownBySentence(littleKnown), "Known by The Cult, Market.");
  assert.equal(knownBySentence(secret), "Known by The Cult. They are hiding it.");
  assert.equal(knownBySentence(nobody), "Known by nobody in the World. Only you know this.");
});

test("no words are made from an empty list: the scope alone says everyone or nobody", () => {
  assert.notEqual(knownBySentence(everyone), knownBySentence(nobody));
  assert.equal(knownTo(everyone, cult.id), true);
  assert.equal(knownTo(nobody, cult.id), false);
});

// ---- who knows it ------------------------------------------------------------------------------

test("a fact is known to an Audience by its scope and its knowers, hidden or not", () => {
  assert.equal(knownTo(littleKnown, market.id), true);
  assert.equal(knownTo(secret, cult.id), true);
  assert.equal(knownTo(secret, market.id), false);
  assert.equal(knownTo(littleKnown, 0), false, "Node 0 is an Audience like any other");
});

test("the batch is keyed by Edge", () => {
  const byEdge = knownById([
    { edgeId: 7, knownBy: secret, secrets: ['secret 1 on "Market"'] },
    { edgeId: 8, knownBy: everyone, secrets: [] },
  ]);
  assert.equal(byEdge.get(7), secret);
  assert.equal(byEdge.get(8), everyone);
  assert.equal(byEdge.get(9), undefined);
});

test("the names of the secrets behind each Edge come from the same batch", () => {
  const byEdge = knownByModule.secretsById([
    { edgeId: 7, knownBy: secret, secrets: ['secret 1 on "Market"'] },
    { edgeId: 8, knownBy: everyone, secrets: [] },
  ]);
  assert.deepEqual(byEdge.get(7), ['secret 1 on "Market"']);
  assert.deepEqual(byEdge.get(8), []);
  assert.equal(byEdge.get(9), undefined);
});

// ---- the badge of an Edge ----------------------------------------------------------------------

test("an Edge's badge is its level, a secret link's too, and View as shows none", () => {
  // The Edge bar passes the whole Edge. Whether it is a secret link makes no difference to its badge.
  for (const secret of [false, true]) {
    const edge = (level: KnownBy["level"] | null) => ({ secret, level });
    assert.equal(edgeBadge(edge("public"), null), null);
    assert.equal(edgeBadge(edge("littleKnown"), null), "Little known");
    assert.equal(edgeBadge(edge("secret"), null), "Secret");
    assert.equal(edgeBadge(edge("unknown"), null), "Unknown");
    assert.equal(edgeBadge(edge(null), null), null);
    for (const viewer of [cult.id, 0]) assert.equal(edgeBadge(edge("secret"), viewer), null);
  }
});

// ---- changing the field ------------------------------------------------------------------------

const only = (beingHidden: boolean, ...knowerIds: number[]): KnownByContent => ({ scope: "some", beingHidden, knowerIds });

test("the field starts from what is saved, as ids", () => {
  assert.deepEqual(contentOf(littleKnown), only(false, 4, 9));
  assert.deepEqual(contentOf(secret), only(true, 4));
  assert.deepEqual(contentOf(nobody), { scope: "nobody", beingHidden: false, knowerIds: [] });
});

test("a change of scope clears the knowers and that they are hiding it, and the same scope again changes nothing", () => {
  for (const scope of ["everyone", "nobody"] as const) {
    assert.deepEqual(withScope(only(true, 4), scope), { scope, beingHidden: false, knowerIds: [] });
    assert.deepEqual(withScope({ scope, beingHidden: false, knowerIds: [] }, "some"), only(false));
  }
  assert.deepEqual(withScope(only(true, 4), "some"), only(true, 4));
});

test("picking a Node adds it, picking it again takes it off, and the ids stay sorted", () => {
  assert.deepEqual(withKnower(only(true, 9), 4), only(true, 4, 9));
  assert.deepEqual(withKnower(only(true, 4, 9), 9), only(true, 4));
});

test("they can be hiding it only with Only these", () => {
  assert.deepEqual(withBeingHidden(only(false, 4), true), only(true, 4));
  assert.deepEqual(withBeingHidden(only(true, 4), false), only(false, 4));
  for (const scope of ["everyone", "nobody"] as const) {
    const start = { scope, beingHidden: false, knowerIds: [] };
    assert.deepEqual(withBeingHidden(start, true), start);
  }
});

test("Only these with nobody picked is not complete, so it is not sent, and the field says why", () => {
  assert.equal(isComplete(only(false)), false);
  assert.equal(isComplete(only(true)), false);
  assert.equal(isComplete(only(false, 4)), true);
  assert.equal(isComplete({ scope: "everyone", beingHidden: false, knowerIds: [] }), true);
  assert.equal(isComplete({ scope: "nobody", beingHidden: false, knowerIds: [] }), true);
  assert.equal(PICK_SOMEONE, "Pick at least one Node. Nothing is saved until you do.");
});

test("a change gives a new value and leaves the one on screen alone", () => {
  const shown = only(false, 4);
  withKnower(shown, 9);
  withScope(shown, "nobody");
  withBeingHidden(shown, true);
  assert.deepEqual(shown, only(false, 4));
});

// ---- when an unsaved choice is dropped ----------------------------------------------------------

test("a reload with the same Known by is no change, so an unsaved choice is kept", () => {
  for (const saved of [everyone, littleKnown, secret, nobody]) {
    assert.equal(sameKnownBy(saved, structuredClone(saved)), true, saved.level);
  }
  const renamed: KnownBy = { ...secret, knowers: [{ ...cult, title: "The Old Cult" }] };
  assert.equal(sameKnownBy(secret, renamed), true, "a knower with a new title is the same knower");
});

test("another scope, another switch or other knowers is a change", () => {
  const all = [everyone, littleKnown, secret, nobody];
  for (const a of all) for (const b of all) assert.equal(sameKnownBy(a, b), a === b, `${a.level} and ${b.level}`);
  assert.equal(sameKnownBy(secret, { ...secret, beingHidden: false, level: "littleKnown" }), false, "the switch");
  assert.equal(sameKnownBy(secret, { ...secret, knowers: [market] }), false, "another knower");
  assert.equal(sameKnownBy(secret, { ...secret, knowers: [cult, market] }), false, "one more knower");
  assert.equal(sameKnownBy({ ...secret, knowers: [cult, market] }, secret), false, "one knower fewer");
});

// ---- the canvas --------------------------------------------------------------------------------

/** How many arguments each call to `name` in `text` has. Imports and definitions are not calls. */
function argumentCounts(text: string, name: string): number[] {
  const counts: number[] = [];
  for (const m of text.matchAll(new RegExp(`(?<!function )\\b${name}\\(`, "g"))) {
    let depth = 1;
    let count = 1;
    for (let i = m.index + m[0].length; i < text.length && depth > 0; i += 1) {
      if ("([{".includes(text[i])) depth += 1;
      if (")]}".includes(text[i])) depth -= 1;
      if (text[i] === "," && depth === 1) count += 1;
    }
    counts.push(count);
  }
  return counts;
}

test("each canvas says who is looking when it words and styles an Edge or a Node, so View as never draws a level", () => {
  // The engine leaves the level out of an Audience's answer, but Ghosted draws the DM's answer.
  const src = new URL("../../src/", import.meta.url);
  const edgeCanvases = ["EgoGraph.tsx", "TreeMode.tsx"];
  // The Timeline draws Nodes and no Edges.
  const nodeCanvases = ["EgoGraph.tsx", "TimelineMode.tsx", "TreeMode.tsx"];
  const rules = [
    { name: "edgeLabel", wanted: 3, canvases: edgeCanvases },
    { name: "edgeClasses", wanted: 2, canvases: edgeCanvases },
    { name: "canvasTitle", wanted: 2, canvases: nodeCanvases },
    { name: "levelClass", wanted: 2, canvases: nodeCanvases },
  ];
  const callers = new Map(rules.map((rule) => [rule.name, new Set<string>()]));
  for (const file of readdirSync(src).filter((name) => name.endsWith(".tsx"))) {
    const text = readFileSync(new URL(file, src), "utf8").replace(/^\s*\/\/.*$/gm, "");
    for (const { name, wanted } of rules) {
      for (const count of argumentCounts(text, name)) {
        callers.get(name)?.add(file);
        assert.equal(count, wanted, `${file}: ${name} names the viewer`);
      }
    }
  }
  for (const { name, canvases } of rules) assert.deepEqual([...(callers.get(name) ?? [])].sort(), canvases, name);
});

test("the argument scan counts the arguments of a call and skips a definition", () => {
  assert.deepEqual(argumentCounts("function edgeLabel(a, b) {} edgeLabel(f(1, 2), { a, b }, v); edgeLabel(p, e)", "edgeLabel"), [3, 2]);
});
