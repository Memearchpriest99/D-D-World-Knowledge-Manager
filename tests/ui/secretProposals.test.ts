// Session Log suggestions with something secret in them (ADR 0034, secrets-and-knowers ticket 07): who a suggested Edge
// to a secret Node is known by, when it may be accepted, the review's warning, and the switch of the conversion.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  SECRET_EVENT_NOTE,
  acceptKnownByArgs,
  canAccept,
  chooseAudiences,
  chooseEveryone,
  createEventArgs,
  currentKnownBy,
  knownByLine,
  sessionLogWarning,
  startingAudiences,
  type EdgeDraft,
} from "../../src/proposals.ts";
import { publicMentionWarning } from "../../src/secretNodes.ts";

const silas = { id: 1, title: "Silas Quint" };
const ysra = { id: 2, title: "Lady Ysra" };
const nodes = [
  { ...silas, secret: false, knowers: [] },
  { ...ysra, secret: false, knowers: [] },
  { id: 3, title: "The Cult", secret: true, knowers: [silas, ysra] },
  { id: 4, title: "The Vault", secret: true, knowers: [ysra] },
  { id: 5, title: "The Cellar", secret: true, knowers: [] },
  { id: 6, title: "The Heir", secret: true, knowers: [silas] },
];
const between = (sourceId: number, targetId: number): EdgeDraft => ({
  sourceId,
  sourceTitle: `Node ${sourceId}`,
  targetId,
  targetTitle: `Node ${targetId}`,
});
const nobody = { audiences: [], everyone: false };

test("a suggested Edge starts with the knowers of its secret end, whichever end that is", () => {
  assert.deepEqual(startingAudiences(between(1, 3), nodes), [silas, ysra]);
  assert.deepEqual(startingAudiences(between(3, 1), nodes), [silas, ysra]);
  assert.deepEqual(startingAudiences(between(1, 5), nodes), []);
});

test("between two secret Nodes it starts with those who know both", () => {
  assert.deepEqual(startingAudiences(between(3, 4), nodes), [ysra]);
  assert.deepEqual(startingAudiences(between(4, 6), nodes), []);
  assert.deepEqual(startingAudiences(between(3, 5), nodes), []);
});

test("between two public Nodes there is nothing to choose", () => {
  assert.equal(startingAudiences(between(1, 2), nodes), null);
});

test("an end that is not in the loaded list may be secret, so the DM is asked", () => {
  assert.deepEqual(startingAudiences(between(1, 99), nodes), []);
});

test("the choice follows the secret Node until the DM changes it, and ends when no end is secret", () => {
  const edited = { audiences: [ysra], everyone: false };
  assert.deepEqual(currentKnownBy(null, [silas]), { audiences: [silas], everyone: false });
  assert.deepEqual(currentKnownBy(edited, [silas]), edited);
  // The DM cleared the list: it does not go back to the start.
  assert.deepEqual(currentKnownBy(nobody, [silas]), nobody);
  assert.equal(currentKnownBy(null, null), null);
  assert.equal(currentKnownBy(edited, null), null);
});

test("picking Nodes and ticking everyone each take the other's place", () => {
  assert.deepEqual(chooseAudiences([2, 1], nodes), { audiences: [ysra, silas], everyone: false });
  assert.deepEqual(chooseEveryone(true), { audiences: [], everyone: true });
  // Clearing the list, or unticking everyone, leaves nobody chosen. Neither falls back to the other.
  assert.deepEqual(chooseAudiences([], nodes), nobody);
  assert.deepEqual(chooseEveryone(false), nobody);
});

test("Accept waits until somebody or everyone is chosen, and still needs a Predicate", () => {
  assert.equal(canAccept("funds", nobody), false);
  assert.equal(canAccept("funds", { audiences: [silas], everyone: false }), true);
  assert.equal(canAccept("funds", chooseEveryone(true)), true);
  assert.equal(canAccept("  ", { audiences: [silas], everyone: false }), false);
  assert.equal(canAccept("  ", chooseEveryone(true)), false);
  // No secret end: the Predicate alone decides, as before.
  assert.equal(canAccept("funds", null), true);
  assert.equal(canAccept(" ", null), false);
});

test("the line under the picker says who will know the Edge, or that it would otherwise be public", () => {
  assert.equal(
    knownByLine(nobody),
    "Pick who knows this Edge, or tick Known by everyone. The link would otherwise be public.",
  );
  assert.equal(knownByLine({ audiences: [silas, ysra], everyone: false }), "Known by Silas Quint, Lady Ysra.");
  assert.equal(knownByLine(chooseEveryone(true)), "Known to everyone.");
});

test("accepting sends the chosen Nodes, or says everyone", () => {
  const draft = between(1, 3);
  assert.deepEqual(acceptKnownByArgs(draft, " funds ", { audiences: [silas, ysra], everyone: false }), {
    source: 1,
    target: 3,
    predicate: "funds",
    audienceIds: [1, 2],
    everyone: false,
  });
  assert.deepEqual(acceptKnownByArgs(draft, "funds", chooseEveryone(true)), {
    source: 1,
    target: 3,
    predicate: "funds",
    audienceIds: [],
    everyone: true,
  });
});

test("the review warns when any line of the log names a secret Node, in the card's words", () => {
  const traits = ["Rain.", "Met @[Silas Quint](node:1).", "Fled @[The Cult](node:3)."];
  const warning = sessionLogWarning({ secret: false, traits }, nodes);
  assert.equal(
    warning,
    "This text names a secret Node: The Cult. The assistant can read the title even while DM Secrets are off.",
  );
  const two = [...traits, "Saw @[The Vault](node:4) and @[The Cult](node:3)."];
  assert.equal(
    sessionLogWarning({ secret: false, traits: two }, nodes),
    publicMentionWarning(two.join("\n"), { secret: false }, nodes, null),
  );
  assert.equal(sessionLogWarning({ secret: false, traits: traits.slice(0, 2) }, nodes), null);
});

test("a log that is itself secret gives no warning", () => {
  assert.equal(sessionLogWarning({ secret: true, traits: ["Fled @[The Cult](node:3)."] }, nodes), null);
});

test("converting asks for a secret Event only from a secret log with the switch on", () => {
  assert.deepEqual(createEventArgs({ id: 7, secret: true }, "  The Siege ", true), {
    sessionNodeId: 7,
    title: "The Siege",
    secret: true,
  });
  assert.equal(createEventArgs({ id: 7, secret: true }, "The Siege", false).secret, false);
  assert.equal(createEventArgs({ id: 7, secret: false }, "The Siege", true).secret, false);
  // A blank title takes the log's own, as before.
  assert.equal(createEventArgs({ id: 7, secret: false }, "  ", false).title, null);
});

test("the switch's line says what on and off do", () => {
  assert.equal(
    SECRET_EVENT_NOTE,
    "On: only those who know this Session Log know the Event. Off: the Event is public.",
  );
});
