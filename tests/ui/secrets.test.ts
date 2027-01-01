// Pins the Secrets list of the index card (ADR 0034, secrets-and-knowers ticket 02): the edits, what is sent to the
// engine, how a saved or reloaded list merges into the rows on screen, and the wordings. Each secret has a Known by of its
// own (amendment of 2026-12-30, known-by ticket 04). Also the "has secrets" badge and filter (ticket 08).
import { test } from "node:test";
import assert from "node:assert/strict";
import type { AudienceNode } from "../../src/audiences.ts";
import type { KnownBy, KnownByContent } from "../../src/knownBy.ts";
import * as secretsModule from "../../src/secrets.ts";
import {
  addSecretRow,
  editSecretText,
  forgetMissingSecrets,
  isBlank,
  mergeSavedSecrets,
  removalNeedsWarning,
  removeSecretRow,
  REMOVE_SECRET_WARNING,
  secretContent,
  secretRows,
  type SecretData,
  type SecretRow,
} from "../../src/secrets.ts";

const silas = { id: 4, title: "Silas Quint" };
const ysra = { id: 9, title: "Lady Ysra" };

const everyone: KnownBy = { scope: "everyone", beingHidden: false, knowers: [], level: "public" };
const nobody: KnownBy = { scope: "nobody", beingHidden: false, knowers: [], level: "unknown" };
const only = (...knowers: AudienceNode[]): KnownBy => ({ scope: "some", beingHidden: false, knowers, level: "littleKnown" });
const hiddenBy = (...knowers: AudienceNode[]): KnownBy => ({ scope: "some", beingHidden: true, knowers, level: "secret" });

/** What is sent for a secret nobody knows, and for one these Nodes are hiding. */
const toNobody: KnownByContent = { scope: "nobody", beingHidden: false, knowerIds: [] };
const hidden = (...knowerIds: number[]): KnownByContent => ({ scope: "some", beingHidden: true, knowerIds });

function saved(id: number, position: number, text: string, knownBy = hiddenBy(silas)): SecretData {
  return { id, nodeId: 3, position, text, knownBy };
}

/** A row on the card. One the engine does not hold (no id) has no level, since only the engine says one. */
function row(key: string, id: number | null, text: string, knownBy = hiddenBy(silas)): SecretRow {
  return { key, id, text, knownBy: { ...knownBy, level: id === null ? null : knownBy.level } };
}

const changeling = row("12", 12, "He is a changeling.");
const debts = row("15", 15, "He owes the guard.", nobody);

test("the card opens with a row for each saved secret, keyed by its id", () => {
  assert.deepEqual(secretRows([saved(12, 0, "He is a changeling."), saved(15, 1, "He owes the guard.", nobody)]), [
    changeling,
    debts,
  ]);
  assert.deepEqual(secretRows([]), []);
});

// ---- edits ----

test("a new row is blank, last, known by nobody, and keyed by its number", () => {
  const rows = addSecretRow([changeling], 1);
  assert.deepEqual(rows, [changeling, row("new-1", null, "", nobody)]);
  assert.equal(addSecretRow(rows, 2)[2].key, "new-2");
});

test("text changes in one row alone, and the old list is untouched", () => {
  const rows = [changeling, debts];
  assert.deepEqual(editSecretText(rows, "15", "He owes no one."), [
    changeling,
    { ...debts, text: "He owes no one." },
  ]);
  assert.deepEqual(removeSecretRow(rows, "12"), [debts]);
  assert.deepEqual(rows, [changeling, debts]);
});

// ---- who knows a secret ----

const setKnownBy = (rows: SecretRow[], key: string, content: KnownByContent) =>
  secretsModule.setSecretKnownBy(rows, key, content, [ysra, silas]);

test("a choice changes one row alone, with its knowers named lowest id first", () => {
  const rows = [changeling, debts];
  const [first, second] = setKnownBy(rows, "15", hidden(9, 4));
  assert.equal(first, changeling);
  assert.equal(second.text, debts.text);
  assert.deepEqual([second.knownBy.scope, second.knownBy.beingHidden], ["some", true]);
  assert.deepEqual(second.knownBy.knowers, [silas, ysra]);
  assert.deepEqual(rows, [changeling, row("15", 15, "He owes the guard.", nobody)], "the old list is untouched");

  const shown = setKnownBy(rows, "12", { scope: "everyone", beingHidden: false, knowerIds: [] })[0].knownBy;
  assert.deepEqual([shown.scope, shown.beingHidden, shown.knowers], ["everyone", false, []]);
});

test("the level of a saved secret stays the engine's: a choice keeps the saved one until a save answers", () => {
  // The badge follows the save and not the click.
  const chosen = setKnownBy([debts], "15", hidden(4));
  assert.equal(chosen[0].knownBy.level, "unknown");

  const merged = mergeSavedSecrets(chosen, chosen, [saved(15, 0, "He owes the guard.")]);
  assert.deepEqual(merged, [row("15", 15, "He owes the guard.")]);
  assert.equal(merged[0].knownBy.level, "secret");
});

test("a row the engine does not hold has no level, whatever is chosen for it, until a save answers", () => {
  const blank = addSecretRow([changeling], 1);
  for (const [content, knownBy] of [
    [{ scope: "everyone", beingHidden: false, knowerIds: [] }, everyone],
    [{ scope: "some", beingHidden: false, knowerIds: [4] }, only(silas)],
    [hidden(4), hiddenBy(silas)],
    [toNobody, nobody],
  ] as [KnownByContent, KnownBy][]) {
    const chosen = setKnownBy(blank, "new-1", content)[1];
    assert.equal(chosen.knownBy.level, null);
    assert.deepEqual(chosen, row("new-1", null, "", knownBy), "the choice itself is kept");
  }
});

test("a secret that a save or an Undo takes away has no level any more", () => {
  const cleared = { ...changeling, text: "" };
  assert.equal(mergeSavedSecrets([cleared], [cleared], [])[0].knownBy.level, null);
  assert.equal(forgetMissingSecrets([changeling], [])[0].knownBy.level, null);
});

test("the level of a new row is the engine's once its text is saved", () => {
  const typed = editSecretText(setKnownBy(addSecretRow([], 1), "new-1", hidden(4)), "new-1", "He lies.");
  const answer = { ...hiddenBy(silas), level: "littleKnown" } as const;
  assert.deepEqual(mergeSavedSecrets(typed, typed, [saved(16, 0, "He lies.", answer)]), [row("new-1", 16, "He lies.", answer)]);
});

test("a choice made while a save runs is kept, and the answer to the older one does not undo it", () => {
  const sent = [debts];
  const now = setKnownBy(sent, "15", { scope: "everyone", beingHidden: false, knowerIds: [] });

  const merged = mergeSavedSecrets(now, sent, [saved(15, 0, "He owes the guard.", nobody)]);

  assert.equal(merged[0].knownBy.scope, "everyone");
  assert.deepEqual(secretContent(merged)[0].knownBy, { scope: "everyone", beingHidden: false, knowerIds: [] });
});

test("a new row keeps the choice made before it has any text, and sends it with the text", () => {
  const blank = setKnownBy(addSecretRow([], 1), "new-1", hidden(4));
  assert.deepEqual(secretContent(blank), [], "a blank row is not sent");
  assert.deepEqual(mergeSavedSecrets(blank, blank, []), blank, "and a save meanwhile changes nothing in it");
  assert.deepEqual(secretContent(editSecretText(blank, "new-1", "He lies.")), [{ id: null, text: "He lies.", knownBy: hidden(4) }]);
});

test("a cleared secret keeps its choice, whichever it is, for the text typed next", () => {
  for (const knownBy of [everyone, only(silas), nobody]) {
    const sent = [row("12", 12, "", knownBy)];
    assert.deepEqual(mergeSavedSecrets(sent, sent, []), [row("12", null, "", knownBy)]);
    assert.deepEqual(forgetMissingSecrets([row("12", 12, "He lies.", knownBy)], []), [row("12", null, "He lies.", knownBy)]);
  }
});

// ---- what is sent ----

test("the engine is sent each secret's id, exact text and Known by, in order", () => {
  const spaced = { ...changeling, text: " He is a changeling.\n", knownBy: hiddenBy(silas, ysra) };
  assert.deepEqual(secretContent([debts, spaced, row("new-1", null, "He is cursed.")]), [
    { id: 15, text: "He owes the guard.", knownBy: toNobody },
    { id: 12, text: " He is a changeling.\n", knownBy: hidden(4, 9) },
    { id: null, text: "He is cursed.", knownBy: hidden(4) },
  ]);
});

test("a blank row is not sent, so a new one saves nothing and a cleared secret is deleted", () => {
  const cleared = { ...changeling, text: " \n " };
  assert.deepEqual(secretContent([cleared, debts, row("new-1", null, "")]), [
    { id: 15, text: "He owes the guard.", knownBy: toNobody },
  ]);
});

// ---- the result of a save ----

test("new rows take their ids from the save and keep their keys, so focus stays", () => {
  const sent = [changeling, row("new-1", null, ""), row("new-2", null, "Same."), row("new-3", null, "Same.")];
  const result = [saved(12, 0, "He is a changeling."), saved(16, 1, "Same."), saved(17, 2, "Same.")];

  assert.deepEqual(mergeSavedSecrets(sent, sent, result), [
    changeling,
    row("new-1", null, ""),
    row("new-2", 16, "Same."),
    row("new-3", 17, "Same."),
  ]);
});

test("text typed and knowers picked while a save runs are kept, and the next save changes that secret", () => {
  const sent = [row("new-1", null, "He")];
  const now = [row("new-1", null, "He is cursed. ", hiddenBy(silas, ysra))];

  const merged = mergeSavedSecrets(now, sent, [saved(16, 0, "He")]);

  // The answer is about the older choice, so the newer one has no level until the next save.
  assert.deepEqual(merged, [{ ...now[0], id: 16 }]);
  // With the id, the next save updates the secret. Without it, the engine would store a second one.
  assert.deepEqual(secretContent(merged), [{ id: 16, text: "He is cursed. ", knownBy: hidden(4, 9) }]);
});

test("a row added while a save runs waits for the next one, and a row removed meanwhile does not come back", () => {
  const sent = [changeling, row("new-1", null, "He is cursed.")];
  const added = row("new-2", null, "He gambles.");
  const result = [saved(12, 0, "He is a changeling."), saved(16, 1, "He is cursed.")];

  assert.deepEqual(mergeSavedSecrets([changeling, added], sent, result), [changeling, added]);
});

test("a secret cleared by a save loses its id, so typing in it again makes a new one with its knowers", () => {
  const sent = [{ ...changeling, text: "" }, debts];
  const result = [saved(15, 0, "He owes the guard.", nobody)];

  assert.deepEqual(mergeSavedSecrets(sent, sent, result), [row("12", null, ""), debts]);

  const typedMeanwhile = [{ ...changeling, text: "He is cursed." }, debts];
  assert.deepEqual(secretContent(mergeSavedSecrets(typedMeanwhile, sent, result))[0], {
    id: null,
    text: "He is cursed.",
    knownBy: hidden(4),
  });
});

// ---- a reload (undo, redo, a renamed knower) ----

test("a reload shows the engine's text and knowers in the rows already on screen", () => {
  const shown = [changeling, row("new-1", 16, "He is cursed.", nobody)];
  const renamed = { id: 4, title: "Silas the Grey" };

  assert.deepEqual(secretRows([saved(16, 0, "He is cursed no more.", nobody), saved(12, 1, "He lies.", hiddenBy(renamed))], shown), [
    row("new-1", 16, "He is cursed no more.", nobody),
    row("12", 12, "He lies.", hiddenBy(renamed)),
  ]);
});

test("a reload drops a secret that is gone, brings one back, and keeps a blank new row", () => {
  const blank = row("new-1", null, "", nobody);
  assert.deepEqual(secretRows([saved(12, 0, "He is a changeling.")], [debts, blank]), [changeling, blank]);
});

test("undoing the clearing of a secret fills its row again and adds no second one", () => {
  assert.deepEqual(secretRows([saved(12, 0, "He is a changeling.")], [row("12", null, "")]), [changeling]);
});

// ---- wordings ----

test("removing a secret warns about Checkpoints, unless the row was never saved and is blank", () => {
  assert.equal(REMOVE_SECRET_WARNING, "Older Checkpoints keep this text.");
  assert.equal(removalNeedsWarning(changeling), true);
  assert.equal(removalNeedsWarning({ ...changeling, text: "" }), true);
  assert.equal(removalNeedsWarning(row("new-1", null, "He is cursed.")), true);
  assert.equal(removalNeedsWarning(row("new-1", null, " ")), false);
});

// ---- a row whose secret the engine no longer holds, and text that Rust and JS disagree on ----

test("an id the engine no longer holds is forgotten, so the next save inserts the row again with its text and knowers", () => {
  // An Undo removed the secret 16 that the card still shows with its id.
  const shown = [changeling, row("new-1", 16, "He is cursed.", hiddenBy(silas, ysra))];
  const forgotten = forgetMissingSecrets(shown, [saved(12, 0, "He is a changeling.")]);

  assert.deepEqual(forgotten, [changeling, row("new-1", null, "He is cursed.", hiddenBy(silas, ysra))]);
  assert.deepEqual(secretContent(forgotten), [
    { id: 12, text: "He is a changeling.", knownBy: hidden(4) },
    { id: null, text: "He is cursed.", knownBy: hidden(4, 9) },
  ]);
});

test("forgetting ids is right when the Node is older than the last save: nothing is duplicated or lost", () => {
  // The card saved secret 20 a moment ago, but the Node it was given predates that save.
  const shown = [row("new-1", 20, "He is cursed.")];
  const forgotten = forgetMissingSecrets(shown, []);

  const sent = secretContent(forgotten);
  assert.deepEqual(sent, [{ id: null, text: "He is cursed.", knownBy: hidden(4) }]);
  const ids = sent.map((e) => e.id).filter((id) => id !== null);
  assert.deepEqual(ids, [], "no id names a secret the engine may have removed");
});

test("a row whose secret the Node still holds keeps its id", () => {
  const shown = [changeling, debts];
  assert.deepEqual(forgetMissingSecrets(shown, [saved(12, 0, "He is a changeling."), saved(15, 1, "He owes the guard.", nobody)]), shown);
});

test("a no-break space, a line break or a space is blank, as the engine counts it", () => {
  assert.equal(isBlank("\u00a0"), true);
  assert.equal(isBlank("\u3000 \n"), true);
  assert.equal(isBlank(""), true);
});

test("U+0085 is blank, as the engine counts it, so its row is not sent and does not take an id", () => {
  assert.equal(isBlank("\u0085"), true);
  const sent = [row("new-1", null, "\u0085"), row("new-2", null, "He gambles.")];
  assert.deepEqual(secretContent(sent), [{ id: null, text: "He gambles.", knownBy: hidden(4) }]);
  assert.deepEqual(mergeSavedSecrets(sent, sent, [saved(17, 0, "He gambles.")]), [
    row("new-1", null, "\u0085"),
    row("new-2", 17, "He gambles."),
  ]);
});

test("U+FEFF is text, as the engine counts it, so its row is sent and keeps the id order of the list", () => {
  assert.equal(isBlank("\uFEFF"), false);
  const sent = [row("new-1", null, "\uFEFF"), row("new-2", null, "He gambles.")];
  assert.deepEqual(mergeSavedSecrets(sent, sent, [saved(16, 0, "\uFEFF"), saved(17, 1, "He gambles.")]), [
    row("new-1", 16, "\uFEFF"),
    row("new-2", 17, "He gambles."),
  ]);
});

// ---- the "has secrets" badge and filter (ticket 08) ----

const holder = { id: 3, secrets: [saved(12, 0, "He is a changeling.", nobody)] };
const plain = { id: 5, secrets: [] };

test("a Node has the badge while it holds a saved secret, and its level alone does not give it", () => {
  assert.equal(secretsModule.HAS_SECRETS, "Has secrets");
  assert.equal(secretsModule.showsHasSecrets(holder, null), true);
  assert.equal(secretsModule.showsHasSecrets(plain, null), false);
  const secretNode = { ...plain, known_by: hiddenBy(silas) };
  assert.equal(secretsModule.showsHasSecrets(secretNode, null), false);
});

test("the badge, the filter and the legend say that they are about a secret text on the card, not about the level", () => {
  assert.equal(secretsModule.HAS_SECRETS_NOTE, "This card holds a secret text. The badge does not say who knows the Node.");
  // The name of the badge on the card, which explains itself on focus as a Stub does.
  assert.equal(secretsModule.HAS_SECRETS_QUESTION, "What does Has secrets mean?");
  assert.equal(secretsModule.SECRETS_FILTER_LABEL, "Only Nodes with a secret text on the card");
  assert.equal(secretsModule.HAS_SECRETS_LEGEND, "\"has secrets\" in brackets: the card holds a secret text");
});

test("View as shows no badge, not even to an Audience that knows the secret or is Node 0", () => {
  const known = { id: 3, secrets: [saved(12, 0, "He is a changeling.")] };
  assert.equal(secretsModule.showsHasSecrets(known, silas.id), false);
  assert.equal(secretsModule.showsHasSecrets(known, 0), false);
});

test("the Nodes list's badges are read from the World's Nodes, since a search result does not carry its secrets", () => {
  assert.deepEqual(secretsModule.badgedIds([holder, plain], null), new Set([3]));
  assert.deepEqual(secretsModule.badgedIds([holder, plain], silas.id), new Set());
});

test("the filter applies in the DM's view alone, and is on again when View as ends", () => {
  assert.equal(secretsModule.secretsFilterOn(true, null), true);
  assert.equal(secretsModule.secretsFilterOn(true, silas.id), false);
  assert.equal(secretsModule.secretsFilterOn(true, 0), false);
  assert.equal(secretsModule.secretsFilterOn(false, null), false);
});

test("the filtered canvas keeps the focus, the Nodes with secrets, and the Edges between two Nodes it draws", () => {
  const focus = { node: plain, hops: 0 };
  const near = { node: holder, hops: 1 };
  const far = { node: { id: 7, secrets: [] }, hops: 1 };
  const edges = [
    { id: 1, source: 5, target: 3 },
    { id: 2, source: 5, target: 7 },
    { id: 3, source: 7, target: 3 },
  ];
  const view = { nodes: [focus, far, near], edges };

  assert.deepEqual(secretsModule.secretsOnlyCanvas(view, 5), { nodes: [focus, near], edges: [edges[0]] });
  // Tree mode without a focus.
  assert.deepEqual(secretsModule.secretsOnlyCanvas(view, null), { nodes: [near], edges: [] });
  assert.deepEqual(view.nodes, [focus, far, near], "the loaded answer is kept, since Show more counts from it");
});

test("the filtered canvas says so when no Node it draws holds a secret", () => {
  const text = "No Node in this view holds a secret text.";
  assert.equal(secretsModule.secretsFilterNote([]), text);
  assert.equal(secretsModule.secretsFilterNote([{ node: plain }]), text);
  assert.equal(secretsModule.secretsFilterNote([{ node: plain }, { node: holder }]), null);
});
