// Pins the DM Secrets list of the index card (ADR 0034, secrets-and-knowers ticket 02): the edits, what is sent to the
// engine, how a saved or reloaded list merges into the rows on screen, and the wordings. Also
// the "has secrets" badge and filter (ticket 08).
import { test } from "node:test";
import assert from "node:assert/strict";
import * as secretsModule from "../../src/secrets.ts";
import {
  addSecretRow,
  editSecretText,
  forgetMissingSecrets,
  isBlank,
  knownByLossText,
  mergeSavedSecrets,
  removalNeedsWarning,
  removeSecretRow,
  REMOVE_SECRET_WARNING,
  secretContent,
  secretKnownBySummary,
  secretRows,
  setSecretKnowers,
  type SecretData,
  type SecretRow,
} from "../../src/secrets.ts";

const silas = { id: 4, title: "Silas Quint" };
const ysra = { id: 9, title: "Lady Ysra" };

function saved(id: number, position: number, text: string, knowers = [silas]): SecretData {
  return { id, nodeId: 3, position, text, knowers };
}

function row(key: string, id: number | null, text: string, knowers = [silas]): SecretRow {
  return { key, id, text, knowers };
}

const changeling = row("12", 12, "He is a changeling.");
const debts = row("15", 15, "He owes the guard.", []);

test("the card opens with a row for each saved secret, keyed by its id", () => {
  assert.deepEqual(secretRows([saved(12, 0, "He is a changeling."), saved(15, 1, "He owes the guard.", [])]), [
    changeling,
    debts,
  ]);
  assert.deepEqual(secretRows([]), []);
});

// ---- edits ----

test("a new row is blank, last, known by nobody, and keyed by its number", () => {
  const rows = addSecretRow([changeling], 1);
  assert.deepEqual(rows, [changeling, row("new-1", null, "", [])]);
  assert.equal(addSecretRow(rows, 2)[2].key, "new-2");
});

test("text and knowers change in one row alone, and the old list is untouched", () => {
  const rows = [changeling, debts];
  assert.deepEqual(editSecretText(rows, "15", "He owes no one."), [
    changeling,
    { ...debts, text: "He owes no one." },
  ]);
  assert.deepEqual(setSecretKnowers(rows, "15", [4, 9], [ysra, silas]), [changeling, { ...debts, knowers: [silas, ysra] }]);
  assert.deepEqual(setSecretKnowers(rows, "12", [], [ysra, silas]), [{ ...changeling, knowers: [] }, debts]);
  assert.deepEqual(removeSecretRow(rows, "12"), [debts]);
  assert.deepEqual(rows, [changeling, debts]);
});

// ---- what is sent ----

test("the engine is sent each secret's id, exact text and knower ids, in order", () => {
  const spaced = { ...changeling, text: " He is a changeling.\n", knowers: [silas, ysra] };
  assert.deepEqual(secretContent([debts, spaced, row("new-1", null, "He is cursed.")]), [
    { id: 15, text: "He owes the guard.", knowerIds: [] },
    { id: 12, text: " He is a changeling.\n", knowerIds: [4, 9] },
    { id: null, text: "He is cursed.", knowerIds: [4] },
  ]);
});

test("a blank row is not sent, so a new one saves nothing and a cleared secret is deleted", () => {
  const cleared = { ...changeling, text: " \n " };
  assert.deepEqual(secretContent([cleared, debts, row("new-1", null, "")]), [
    { id: 15, text: "He owes the guard.", knowerIds: [] },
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
  const now = [row("new-1", null, "He is cursed. ", [silas, ysra])];

  const merged = mergeSavedSecrets(now, sent, [saved(16, 0, "He")]);

  assert.deepEqual(merged, [row("new-1", 16, "He is cursed. ", [silas, ysra])]);
  // With the id, the next save updates the secret. Without it, the engine would store a second one.
  assert.deepEqual(secretContent(merged), [{ id: 16, text: "He is cursed. ", knowerIds: [4, 9] }]);
});

test("a row added while a save runs waits for the next one, and a row removed meanwhile does not come back", () => {
  const sent = [changeling, row("new-1", null, "He is cursed.")];
  const added = row("new-2", null, "He gambles.");
  const result = [saved(12, 0, "He is a changeling."), saved(16, 1, "He is cursed.")];

  assert.deepEqual(mergeSavedSecrets([changeling, added], sent, result), [changeling, added]);
});

test("a secret cleared by a save loses its id, so typing in it again makes a new one with its knowers", () => {
  const sent = [{ ...changeling, text: "" }, debts];
  const result = [saved(15, 0, "He owes the guard.", [])];

  assert.deepEqual(mergeSavedSecrets(sent, sent, result), [row("12", null, ""), debts]);

  const typedMeanwhile = [{ ...changeling, text: "He is cursed." }, debts];
  assert.deepEqual(secretContent(mergeSavedSecrets(typedMeanwhile, sent, result))[0], {
    id: null,
    text: "He is cursed.",
    knowerIds: [4],
  });
});

// ---- a reload (undo, redo, a renamed knower) ----

test("a reload shows the engine's text and knowers in the rows already on screen", () => {
  const shown = [changeling, row("new-1", 16, "He is cursed.", [])];
  const renamed = { id: 4, title: "Silas the Grey" };

  assert.deepEqual(secretRows([saved(16, 0, "He is cursed no more.", []), saved(12, 1, "He lies.", [renamed])], shown), [
    row("new-1", 16, "He is cursed no more.", []),
    row("12", 12, "He lies.", [renamed]),
  ]);
});

test("a reload drops a secret that is gone, brings one back, and keeps a blank new row", () => {
  const blank = row("new-1", null, "", []);
  assert.deepEqual(secretRows([saved(12, 0, "He is a changeling.")], [debts, blank]), [changeling, blank]);
});

test("undoing the clearing of a secret fills its row again and adds no second one", () => {
  assert.deepEqual(secretRows([saved(12, 0, "He is a changeling.")], [row("12", null, "")]), [changeling]);
});

// ---- wordings ----

test("an empty Known by list says that nobody knows, and is never blank", () => {
  assert.equal(secretKnownBySummary([]), "Known by nobody in the World. Only you know this.");
  assert.equal(secretKnownBySummary([silas]), "Known by Silas Quint.");
  assert.equal(secretKnownBySummary([silas, ysra]), "Known by Silas Quint, Lady Ysra.");
});

test("removing a secret warns about Checkpoints, unless the row was never saved and is blank", () => {
  assert.equal(REMOVE_SECRET_WARNING, "Older Checkpoints keep this text.");
  assert.equal(removalNeedsWarning(changeling), true);
  assert.equal(removalNeedsWarning({ ...changeling, text: "" }), true);
  assert.equal(removalNeedsWarning(row("new-1", null, "He is cursed.")), true);
  assert.equal(removalNeedsWarning(row("new-1", null, " ")), false);
});

test("the delete confirmation counts the Known by entries that go with the Node", () => {
  assert.equal(knownByLossText(0), "");
  assert.equal(knownByLossText(1), "1 Known by entry on a secret or a secret Node will be removed with it.");
  assert.equal(knownByLossText(3), "3 Known by entries on secrets or secret Nodes will be removed with it.");
});

// ---- a row whose secret the engine no longer holds, and text that Rust and JS disagree on ----

test("an id the engine no longer holds is forgotten, so the next save inserts the row again with its text and knowers", () => {
  // An Undo removed the secret 16 that the card still shows with its id.
  const shown = [changeling, row("new-1", 16, "He is cursed.", [silas, ysra])];
  const forgotten = forgetMissingSecrets(shown, [saved(12, 0, "He is a changeling.")]);

  assert.deepEqual(forgotten, [changeling, row("new-1", null, "He is cursed.", [silas, ysra])]);
  assert.deepEqual(secretContent(forgotten), [
    { id: 12, text: "He is a changeling.", knowerIds: [4] },
    { id: null, text: "He is cursed.", knowerIds: [4, 9] },
  ]);
});

test("forgetting ids is right when the Node is older than the last save: nothing is duplicated or lost", () => {
  // The card saved secret 20 a moment ago, but the Node it was given predates that save.
  const shown = [row("new-1", 20, "He is cursed.", [silas])];
  const forgotten = forgetMissingSecrets(shown, []);

  const sent = secretContent(forgotten);
  assert.deepEqual(sent, [{ id: null, text: "He is cursed.", knowerIds: [4] }]);
  const ids = sent.map((e) => e.id).filter((id) => id !== null);
  assert.deepEqual(ids, [], "no id names a secret the engine may have removed");
});

test("a row whose secret the Node still holds keeps its id", () => {
  const shown = [changeling, debts];
  assert.deepEqual(forgetMissingSecrets(shown, [saved(12, 0, "He is a changeling."), saved(15, 1, "He owes the guard.", [])]), shown);
});

test("a no-break space, a line break or a space is blank, as the engine counts it", () => {
  assert.equal(isBlank("\u00a0"), true);
  assert.equal(isBlank("\u3000 \n"), true);
  assert.equal(isBlank(""), true);
});

test("U+0085 is blank, as the engine counts it, so its row is not sent and does not take an id", () => {
  assert.equal(isBlank("\u0085"), true);
  const sent = [row("new-1", null, "\u0085"), row("new-2", null, "He gambles.")];
  assert.deepEqual(secretContent(sent), [{ id: null, text: "He gambles.", knowerIds: [4] }]);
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

const holder = { id: 3, secrets: [saved(12, 0, "He is a changeling.", [])] };
const plain = { id: 5, secrets: [] };

test("a Node has the badge while it holds a saved secret, and the Secret Label alone does not give it", () => {
  assert.equal(secretsModule.HAS_SECRETS, "Has secrets");
  assert.equal(secretsModule.showsHasSecrets(holder, null), true);
  assert.equal(secretsModule.showsHasSecrets(plain, null), false);
  const labelledSecret = { ...plain, secret: true };
  assert.equal(secretsModule.showsHasSecrets(labelledSecret, null), false);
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
  const text = "No Nodes in this view hold DM Secrets.";
  assert.equal(secretsModule.secretsFilterNote([]), text);
  assert.equal(secretsModule.secretsFilterNote([{ node: plain }]), text);
  assert.equal(secretsModule.secretsFilterNote([{ node: plain }, { node: holder }]), null);
});
