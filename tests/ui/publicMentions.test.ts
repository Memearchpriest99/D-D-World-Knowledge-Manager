// Pins the warning under a public text that mentions a Node that is not Public (ADR 0034, secrets-and-knowers ticket 05,
// known-by tickets 06 and 07): everyone who knows the text then knows the name. The card warns and blocks nothing.
// Where the card draws it, and that the text is saved as before, is in tests/e2e/secrets.e2e.ts.
import { test } from "node:test";
import assert from "node:assert/strict";
import type { KnownBy } from "../../src/knownBy.ts";
import { publicMentionWarning, secretMentionWarning } from "../../src/secretNodes.ts";

const silas = { id: 4, title: "Silas Quint" };
const everyone: KnownBy = { scope: "everyone", beingHidden: false, knowers: [], level: "public" };
const nobody: KnownBy = { scope: "nobody", beingHidden: false, knowers: [], level: "unknown" };
const some = (beingHidden: boolean): KnownBy => ({
  scope: "some",
  beingHidden,
  knowers: [silas],
  level: beingHidden ? "secret" : "littleKnown",
});

const market = { id: 2, title: "Market", known_by: everyone };
const cult = { id: 5, title: "The Cult", known_by: some(true) };
const relic = { id: 6, title: "The Relic", known_by: nobody };
const nodes = [market, relic, cult];
const card = { known_by: everyone };

const CULT_WARNING =
  "This text names a Node that is not Public: The Cult. Everyone who knows this text then knows the name.";

/** The warning the DM sees under `text` on a public card. */
function warning(text: string): string | null {
  return publicMentionWarning(text, card, nodes, null);
}

/** A mention as the text stores it (src/Mentions.tsx, crates/world-engine/src/mentions.rs). */
function mentionToken(id: number, title: string): string {
  return `@[${title}](node:${id})`;
}

const toCult = mentionToken(cult.id, cult.title);
const toRelic = mentionToken(relic.id, relic.title);

test("public text that mentions a Node that is not Public names it in the warning", () => {
  assert.equal(warning(`He serves ${toCult} at night.`), CULT_WARNING);
});

test("it names a Node at every level but Public", () => {
  for (const known_by of [some(true), some(false), nobody]) {
    assert.equal(publicMentionWarning(`He serves ${toCult}.`, card, [{ ...cult, known_by }], null), CULT_WARNING);
  }
});

test("several Nodes that are not Public are named once each, in the order the text mentions them", () => {
  assert.equal(
    warning(`${toCult} holds ${toRelic}.\nNobody else knows ${toCult}.`),
    "This text names Nodes that are not Public: The Cult, The Relic. Everyone who knows this text then knows the names.",
  );
});

test("there is no warning without a mention of a Node that is not Public", () => {
  assert.equal(warning(""), null);
  assert.equal(warning(`He trades at ${mentionToken(market.id, market.title)}.`), null);
  // A title typed as plain text is not a mention, so the app cannot tell.
  assert.equal(warning("He serves The Cult at night."), null);
});

test("the warning goes when the mention goes, or when everyone knows the Node", () => {
  assert.equal(warning(`He serves ${toCult}.`), CULT_WARNING);
  assert.equal(warning("He serves ."), null);
  const open = nodes.map((n) => ({ ...n, known_by: everyone }));
  assert.equal(publicMentionWarning(`He serves ${toCult}.`, card, open, null), null);
});

test("a mention of a Node that is gone gives no warning", () => {
  assert.equal(warning(mentionToken(99, "Nobody")), null);
});

test("the warning uses the Node's title of today, not the one in the text", () => {
  assert.equal(warning(mentionToken(cult.id, "The Old Name")), CULT_WARNING);
});

test("the mention is read as the engine reads it", () => {
  // An unclosed bracket before the token becomes part of its title; a token without a number is plain text.
  assert.equal(warning(`@[unclosed ${toCult}`), CULT_WARNING);
  assert.equal(warning(`@[x](node:abc) ${toCult}`), CULT_WARNING);
  assert.equal(warning("@[The Cult](node:) @[The Cult](node:5"), null);
});

test("no warning is given during View as, not even to an Audience that knows the Node", () => {
  for (const viewer of [market.id, cult.id, 0]) {
    assert.equal(publicMentionWarning(toCult, card, nodes, viewer), null);
  }
});

test("the card of a Node that is not Public gives no warning, since its text is not public either", () => {
  for (const known_by of [some(true), some(false), nobody]) {
    assert.equal(publicMentionWarning(toCult, { known_by }, nodes, null), null);
  }
});

// ---- a secret that everyone knows ----

test("a secret known to everyone is public text, so it gives the same warning as the hook", () => {
  const told = (text: string) => secretMentionWarning({ text, knownBy: { scope: "everyone" } }, nodes, null);
  assert.equal(told(`He serves ${toCult}.`), CULT_WARNING);
  assert.equal(told(`${toCult} holds ${toRelic}.`), warning(`${toCult} holds ${toRelic}.`));
  assert.equal(told(`He trades at ${mentionToken(market.id, market.title)}.`), null);
  assert.equal(told("He serves The Cult."), null);
});

test("a secret that only some or nobody know gives no warning", () => {
  for (const scope of ["some", "nobody"] as const) {
    assert.equal(secretMentionWarning({ text: toCult, knownBy: { scope } }, nodes, null), null);
  }
});

test("the warning follows the choice on screen, not the level a save has still to say", () => {
  const unsaved = { ...everyone, level: null };
  assert.equal(secretMentionWarning({ text: toCult, knownBy: unsaved }, nodes, null), CULT_WARNING);
  const before = { ...everyone, level: "unknown" } as const;
  assert.equal(secretMentionWarning({ text: toCult, knownBy: before }, nodes, null), CULT_WARNING);
});

test("a secret gives no warning during View as, as the hook gives none", () => {
  for (const viewer of [market.id, cult.id, 0]) {
    assert.equal(secretMentionWarning({ text: toCult, knownBy: everyone }, nodes, viewer), null);
  }
});
