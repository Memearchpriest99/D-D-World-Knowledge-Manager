// Pins the DM Secrets list of the index card (ADR 0034, secrets-and-knowers ticket 02): the edits, what is sent to the
// engine, how a saved or reloaded list merges into the rows on screen, and the wordings.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addSecretRow,
  editSecretText,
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
  assert.equal(knownByLossText(1), "1 Known by entry on a secret will be removed with it.");
  assert.equal(knownByLossText(3), "3 Known by entries on secrets will be removed with it.");
});
