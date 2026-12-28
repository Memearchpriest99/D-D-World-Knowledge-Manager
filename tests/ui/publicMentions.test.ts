// Pins the warning under a public text that mentions a secret Node (ADR 0034, secrets-and-knowers ticket 05). The title
// then reaches the model with DM Secrets off, because it is in the DM's public text. The card warns and blocks nothing.
// Where the card draws it, and that the text is saved as before, is in tests/e2e/secrets.e2e.ts.
import { test } from "node:test";
import assert from "node:assert/strict";
import { publicMentionWarning } from "../../src/secretNodes.ts";

const market = { id: 2, title: "Market", secret: false };
const cult = { id: 5, title: "The Cult", secret: true };
const relic = { id: 6, title: "The Relic", secret: true };
const nodes = [market, relic, cult];
const card = { secret: false };

const CULT_WARNING =
  "This text names a secret Node: The Cult. The assistant can read the title even while DM Secrets are off.";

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

test("public text that mentions a secret Node names it in the warning", () => {
  assert.equal(warning(`He serves ${toCult} at night.`), CULT_WARNING);
});

test("several secret Nodes are named once each, in the order the text mentions them", () => {
  assert.equal(
    warning(`${toCult} holds ${toRelic}.\nNobody else knows ${toCult}.`),
    "This text names secret Nodes: The Cult, The Relic. The assistant can read their titles even while DM Secrets are off.",
  );
});

test("there is no warning without a mention of a secret Node", () => {
  assert.equal(warning(""), null);
  assert.equal(warning(`He trades at ${mentionToken(market.id, market.title)}.`), null);
  // A title typed as plain text is not a mention, so the app cannot tell.
  assert.equal(warning("He serves The Cult at night."), null);
});

test("the warning goes when the mention or the Label goes, and comes back with either", () => {
  assert.equal(warning(`He serves ${toCult}.`), CULT_WARNING);
  assert.equal(warning("He serves ."), null);
  const unlabelled = nodes.map((n) => ({ ...n, secret: false }));
  assert.equal(publicMentionWarning(`He serves ${toCult}.`, card, unlabelled, null), null);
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

test("a secret Node's own card gives no warning, since with DM Secrets off none of its text is sent", () => {
  assert.equal(publicMentionWarning(toCult, { secret: true }, nodes, null), null);
});
