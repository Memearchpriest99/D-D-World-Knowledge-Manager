// Session Log suggestions and Nodes that are not Public (ADR 0034, secrets-and-knowers ticket 07, known-by ticket 06): who a
// suggested Edge to such a Node is known by, when it may be accepted, the review's warning, and the switch of the conversion.
// A "secret" Node here is one at any level but Public.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  EVENT_KNOWN_BY_NOTE,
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
import type { AudienceNode } from "../../src/audiences.ts";
import type { KnownBy } from "../../src/knownBy.ts";
import { publicMentionWarning } from "../../src/secretNodes.ts";

const everyone: KnownBy = { scope: "everyone", beingHidden: false, knowers: [], level: "public" };
const nobody: KnownBy = { scope: "nobody", beingHidden: false, knowers: [], level: "unknown" };
const only = (...knowers: AudienceNode[]): KnownBy => ({ scope: "some", beingHidden: false, knowers, level: "littleKnown" });
const hiddenBy = (...knowers: AudienceNode[]): KnownBy => ({ scope: "some", beingHidden: true, knowers, level: "secret" });

const silas = { id: 1, title: "Silas Quint" };
const ysra = { id: 2, title: "Lady Ysra" };
const nodes = [
  { ...silas, known_by: everyone },
  { ...ysra, known_by: everyone },
  { id: 3, title: "The Cult", known_by: hiddenBy(silas, ysra) },
  { id: 4, title: "The Vault", known_by: only(ysra) },
  { id: 5, title: "The Cellar", known_by: nobody },
  { id: 6, title: "The Heir", known_by: hiddenBy(silas) },
];
const between = (sourceId: number, targetId: number): EdgeDraft => ({
  sourceId,
  sourceTitle: `Node ${sourceId}`,
  targetId,
  targetTitle: `Node ${targetId}`,
});
const nobodyChosen = { audiences: [], everyone: false };

test("a suggested Edge starts with the knowers of its secret end, whichever end that is", () => {
  assert.deepEqual(startingAudiences(between(1, 3), nodes), [silas, ysra]);
  assert.deepEqual(startingAudiences(between(3, 1), nodes), [silas, ysra]);
  assert.deepEqual(startingAudiences(between(1, 5), nodes), []);
  assert.deepEqual(startingAudiences(between(1, 4), nodes), [ysra], "one that is not being hidden counts too");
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
  assert.deepEqual(currentKnownBy(nobodyChosen, [silas]), nobodyChosen);
  assert.equal(currentKnownBy(null, null), null);
  assert.equal(currentKnownBy(edited, null), null);
});

test("picking Nodes and ticking everyone each take the other's place", () => {
  assert.deepEqual(chooseAudiences([2, 1], nodes), { audiences: [ysra, silas], everyone: false });
  assert.deepEqual(chooseEveryone(true), { audiences: [], everyone: true });
  // Clearing the list, or unticking everyone, leaves nobody chosen. Neither falls back to the other.
  assert.deepEqual(chooseAudiences([], nodes), nobodyChosen);
  assert.deepEqual(chooseEveryone(false), nobodyChosen);
});

test("Accept waits until somebody or everyone is chosen, and still needs a Predicate", () => {
  assert.equal(canAccept("funds", nobodyChosen), false);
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
    knownByLine(nobodyChosen),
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

test("the review warns when any line of the log names a Node that is not Public, in the card's words", () => {
  const traits = ["Rain.", "Met @[Silas Quint](node:1).", "Fled @[The Cult](node:3)."];
  const warning = sessionLogWarning({ known_by: everyone, traits }, nodes);
  assert.equal(
    warning,
    "This text names a Node that is not Public: The Cult. Everyone who knows this text then knows the name.",
  );
  const two = [...traits, "Saw @[The Vault](node:4) and @[The Cult](node:3)."];
  assert.equal(
    sessionLogWarning({ known_by: everyone, traits: two }, nodes),
    publicMentionWarning(two.join("\n"), { known_by: everyone }, nodes, null),
  );
  assert.equal(sessionLogWarning({ known_by: everyone, traits: traits.slice(0, 2) }, nodes), null);
});

test("a log that is not Public itself gives no warning", () => {
  for (const known_by of [nobody, only(silas), hiddenBy(silas)]) {
    assert.equal(sessionLogWarning({ known_by, traits: ["Fled @[The Cult](node:3)."] }, nodes), null);
  }
});

test("converting keeps the log's Known by only from a log that is not Public, with the switch on", () => {
  for (const known_by of [nobody, only(silas), hiddenBy(silas)]) {
    assert.deepEqual(createEventArgs({ id: 7, known_by }, "  The Siege ", true), {
      sessionNodeId: 7,
      title: "The Siege",
      keepKnownBy: true,
    });
    assert.equal(createEventArgs({ id: 7, known_by }, "The Siege", false).keepKnownBy, false);
  }
  assert.equal(createEventArgs({ id: 7, known_by: everyone }, "The Siege", true).keepKnownBy, false);
  // A blank title takes the log's own, as before.
  assert.equal(createEventArgs({ id: 7, known_by: everyone }, "  ", false).title, null);
});

test("the switch's line says what on and off do", () => {
  assert.equal(
    EVENT_KNOWN_BY_NOTE,
    "On: the Event is known to those who know this Session Log, and hidden if the log is. Off: everyone knows the Event.",
  );
});
