// Session Log suggestions and who knows them (ADR 0034, known-by tickets 06 and 09): what a suggested Edge's row shows as its
// Known by, when it may be accepted and what is sent, the review's warning, and the switch of the conversion. The engine
// works out the start; the row shows it, so no test here says which start two Nodes give.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  EVENT_KNOWN_BY_NOTE,
  NEW_KNOWER_ID,
  acceptEdgeArgs,
  canAccept,
  createEventArgs,
  currentKnownBy,
  knowerChoices,
  sessionLogWarning,
  startingKnownBy,
  type EdgeDraft,
  type NamedKnownBy,
  type RowKnownBy,
} from "../../src/proposals.ts";
import type { AudienceNode } from "../../src/audiences.ts";
import {
  contentSentence,
  NOBODY_SENTENCE,
  PICK_SOMEONE,
  withBeingHidden,
  withKnower,
  withScope,
  type KnownBy,
  type KnownByContent,
} from "../../src/knownBy.ts";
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
];
const draft: EdgeDraft = { sourceId: 1, sourceTitle: "Silas Quint", targetId: 3, targetTitle: "The Cult" };
const some = (beingHidden: boolean, ...knowerIds: number[]): KnownByContent => ({ scope: "some", beingHidden, knowerIds });
const row = (content: KnownByContent, newKnower: string | null = null): RowKnownBy => ({ content, newKnower });
const NOBODY: KnownByContent = { scope: "nobody", beingHidden: false, knowerIds: [] };
const EVERYONE: KnownByContent = { scope: "everyone", beingHidden: false, knowerIds: [] };

// ---- what the row shows ------------------------------------------------------------------------

test("a row starts with the engine's start, and may be accepted as it is at every level", () => {
  for (const [start, content] of [
    [everyone, EVERYONE],
    [only(silas, ysra), some(false, 1, 2)],
    [hiddenBy(ysra), some(true, 2)],
    [nobody, NOBODY],
  ] as const) {
    const shown = currentKnownBy(startingKnownBy(start, null), nodes);
    assert.deepEqual(shown, row(content));
    assert.equal(canAccept("funds", shown.content), true, start.level);
  }
});

test("an Audience the notes name takes the start's place while the pair still starts the same", () => {
  const named: NamedKnownBy = { from: hiddenBy(silas, ysra), knownBy: hiddenBy(silas), newKnower: null };
  assert.deepEqual(startingKnownBy(hiddenBy(silas, ysra), named), row(some(true, 1)));
  // Another title of the same Node is the same start.
  assert.deepEqual(startingKnownBy(hiddenBy(silas, { id: 2, title: "Ysra" }), named), row(some(true, 1)));
  // An end changed since the model answered: its answer could be known to more than the new start allows.
  for (const start of [nobody, hiddenBy(ysra), only(silas, ysra), everyone]) {
    assert.deepEqual(startingKnownBy(start, named), startingKnownBy(start, null), start.level);
  }
});

test("a named Audience with no Node is ticked as a new Stub, and the DM can take it off and put it back", () => {
  const named: NamedKnownBy = { from: everyone, knownBy: only(), newKnower: "Ashen Cult" };
  const start = currentKnownBy(startingKnownBy(everyone, named), nodes);
  assert.deepEqual(start, row(some(false, NEW_KNOWER_ID), "Ashen Cult"));

  const choices = knowerChoices(nodes, start.newKnower);
  assert.deepEqual(choices.map((n) => n.title), ["Ashen Cult (new Stub)", "Silas Quint", "Lady Ysra", "The Cult", "The Vault"]);
  assert.equal(choices[0].id, NEW_KNOWER_ID);
  assert.equal(contentSentence(start.content, choices), "Known by Ashen Cult (new Stub).");

  const off = currentKnownBy(row(withKnower(start.content, NEW_KNOWER_ID), start.newKnower), nodes);
  assert.deepEqual(off, row(some(false), "Ashen Cult"), "still offered");
  assert.deepEqual(knowerChoices(nodes, null), nodes, "and nothing is offered when the notes name nobody new");
});

test("no Node of the World has the id that stands for a new knower", () => {
  assert.ok(NEW_KNOWER_ID < 0);
});

test("a new knower that has become a Node is that Node", () => {
  const cult = { id: 9, title: "ashen cult" };
  const shown = currentKnownBy(row(some(true, NEW_KNOWER_ID, 2), "Ashen Cult"), [...nodes, cult]);
  assert.deepEqual(shown, row(some(true, 2, 9)));
  // Not ticked: it is only no longer offered as new.
  assert.deepEqual(currentKnownBy(row(some(false, 2), "Ashen Cult"), [...nodes, cult]), row(some(false, 2)));
});

test("a knower that is gone is left out, and with none left nobody knows it", () => {
  assert.deepEqual(currentKnownBy(row(some(true, 1, 99)), nodes), row(some(true, 1)));
  assert.deepEqual(currentKnownBy(row(some(true, 99)), nodes), row(NOBODY));
});

test("the DM may choose anything, wider than the start too, and an unfinished choice stays as it is", () => {
  const start = startingKnownBy(nobody, null).content;
  const open = withScope(start, "some");
  assert.deepEqual(currentKnownBy(row(open), nodes), row(some(false)), "not turned back into Nobody");
  assert.deepEqual(currentKnownBy(row(withBeingHidden(withKnower(open, 2), true)), nodes), row(some(true, 2)));
  assert.deepEqual(currentKnownBy(row(withScope(start, "everyone")), nodes), row(EVERYONE));
});

test("the row's sentence is the card's, with the titles as they are now", () => {
  assert.equal(contentSentence(EVERYONE, nodes), "Known to everyone.");
  assert.equal(contentSentence(some(false, 1, 2), nodes), "Known by Silas Quint, Lady Ysra.");
  // In the order of the choice, as on a card, however the Nodes list is sorted.
  assert.equal(contentSentence(some(false, 1, 2), [...nodes].reverse()), "Known by Silas Quint, Lady Ysra.");
  assert.equal(contentSentence(some(true, 2), nodes), "Known by Lady Ysra. They are hiding it.");
  assert.equal(contentSentence(NOBODY, nodes), NOBODY_SENTENCE);
  assert.equal(contentSentence(some(true), nodes), PICK_SOMEONE);
});

// ---- accepting ---------------------------------------------------------------------------------

test("only an unfinished choice of the DM's own holds Accept back, and a Predicate is still needed", () => {
  assert.equal(canAccept("funds", some(false)), false);
  assert.equal(canAccept("funds", some(false, 1)), true);
  assert.equal(canAccept("funds", some(false, NEW_KNOWER_ID)), true);
  assert.equal(canAccept("funds", NOBODY), true);
  assert.equal(canAccept(" ", NOBODY), false);
});

test("accepting sends exactly what the row shows", () => {
  const sent = (shown: RowKnownBy) => {
    const { knownBy, newKnower } = acceptEdgeArgs(draft, "funds", shown);
    return { knownBy, newKnower };
  };
  for (const content of [EVERYONE, NOBODY, some(false, 1, 2), some(true, 2)]) {
    assert.deepEqual(sent(row(content)), { knownBy: content, newKnower: null });
  }
  // A new knower goes by its title, never by the id that stands for it, and only while it is ticked.
  assert.deepEqual(sent(row(some(true, NEW_KNOWER_ID, 2), "Ashen Cult")), { knownBy: some(true, 2), newKnower: "Ashen Cult" });
  assert.deepEqual(sent(row(some(false, NEW_KNOWER_ID), "Ashen Cult")), { knownBy: some(false), newKnower: "Ashen Cult" });
  assert.deepEqual(sent(row(some(false, 2), "Ashen Cult")), { knownBy: some(false, 2), newKnower: null });
  assert.deepEqual(sent(row(NOBODY, "Ashen Cult")), { knownBy: NOBODY, newKnower: null });
});

// ---- the warning and the conversion ------------------------------------------------------------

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
