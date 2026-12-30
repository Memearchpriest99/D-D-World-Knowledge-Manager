// Pins undo and redo keys, button labels, the autosave group key and the selection after a reload.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  autosaveGroup,
  secretGroupKey,
  undoButtonText,
  undoShortcut,
  selectionAfterReload,
  textGroupKey,
  type ShortcutEvent,
} from "../../src/undo.ts";
import type { KnownBy } from "../../src/knownBy.ts";
import type { SecretRow } from "../../src/secrets.ts";

const plain: ShortcutEvent = {
  key: "z",
  ctrlKey: true,
  metaKey: false,
  shiftKey: false,
  altKey: false,
  editing: false,
};

test("Ctrl+Z undoes outside a text field", () => {
  assert.equal(undoShortcut(plain), "undo");
});

test("Meta+Z (macOS Command) undoes too", () => {
  assert.equal(undoShortcut({ ...plain, ctrlKey: false, metaKey: true }), "undo");
});

test("Ctrl+Y redoes", () => {
  assert.equal(undoShortcut({ ...plain, key: "y" }), "redo");
});

test("Ctrl+Shift+Z redoes, and the key case does not matter", () => {
  assert.equal(undoShortcut({ ...plain, key: "Z", shiftKey: true }), "redo");
});

test("inside a text field every undo and redo key is left to the browser", () => {
  assert.equal(undoShortcut({ ...plain, editing: true }), null);
  assert.equal(undoShortcut({ ...plain, key: "y", editing: true }), null);
  assert.equal(undoShortcut({ ...plain, key: "Z", shiftKey: true, editing: true }), null);
});

test("keys without Ctrl or Meta, and Alt combinations, do nothing", () => {
  assert.equal(undoShortcut({ ...plain, ctrlKey: false }), null);
  assert.equal(undoShortcut({ ...plain, altKey: true }), null);
});

test("other Ctrl shortcuts are not undo or redo", () => {
  assert.equal(undoShortcut({ ...plain, key: "n" }), null);
  assert.equal(undoShortcut({ ...plain, key: "f" }), null);
  assert.equal(undoShortcut({ ...plain, key: "y", shiftKey: true }), null);
});

test("Undo and Redo buttons say Undo or Redo alone when there is no label", () => {
  assert.equal(undoButtonText("Undo", null), "Undo");
  assert.equal(undoButtonText("Redo", null), "Redo");
});

test("Undo and Redo buttons name the next step", () => {
  assert.equal(undoButtonText("Undo", "Mark Edge past"), "Undo: Mark Edge past");
  assert.equal(undoButtonText("Redo", "Create Node Fenwick"), "Redo: Create Node Fenwick");
});

test("a blank label reads as no label", () => {
  assert.equal(undoButtonText("Undo", ""), "Undo");
});

test("the group key names the Node and the text field", () => {
  assert.equal(textGroupKey(7, "hook"), "node:7:hook");
  assert.equal(textGroupKey(12, "title"), "node:12:title");
});

const card = { title: "Mira", hook: "A smith", traits: "proud", secrets: [] as SecretRow[] };

test("an autosave that changes one text field is grouped under that field", () => {
  assert.equal(autosaveGroup(3, card, { ...card, hook: "A silver smith" }), "node:3:hook");
});

test("an autosave that changes several fields, or none, has no group key", () => {
  assert.equal(autosaveGroup(3, card, { ...card, hook: "x", title: "y" }), undefined);
  assert.equal(autosaveGroup(3, card, card), undefined);
});

const silas = { id: 4, title: "Silas Quint" };
const nobody: KnownBy = { scope: "nobody", beingHidden: false, knowers: [], level: "unknown" };
const bySilas: KnownBy = { scope: "some", beingHidden: true, knowers: [silas], level: "secret" };
const changeling: SecretRow = { key: "12", id: 12, text: "She is a changeling.", knownBy: bySilas };
const debts: SecretRow = { key: "15", id: 15, text: "She owes the guard.", knownBy: nobody };
const fresh: SecretRow = { key: "new-1", id: null, text: "", knownBy: nobody };
const told = { ...card, secrets: [changeling, debts] };

/** The group of an autosave that turns these secrets into those. */
function secretsGroup(before: SecretRow[], after: SecretRow[]): string | undefined {
  return autosaveGroup(3, { ...card, secrets: before }, { ...card, secrets: after });
}

test("typing in a saved secret is grouped under that secret's id", () => {
  assert.equal(secretGroupKey(3, "12"), "node:3:secret:12");
  assert.equal(secretsGroup([changeling, debts], [{ ...changeling, text: "She is" }, debts]), "node:3:secret:12");
  assert.equal(secretsGroup([changeling, debts], [changeling, { ...debts, text: "She owes" }]), "node:3:secret:15");
});

test("typing a new secret has one group from its first letter, before and after the save that gives it an id", () => {
  const typed = { ...fresh, text: "She" };
  const saved = { ...typed, id: 16 };
  const group = "node:3:secret:new-1";
  assert.equal(secretsGroup([changeling], [changeling, typed]), group, "the save before did not know the row");
  assert.equal(secretsGroup([changeling, fresh], [changeling, typed]), group, "the save before saw it blank");
  assert.equal(secretsGroup([changeling, saved], [changeling, { ...saved, text: "She lies" }]), group);
});

test("clearing a secret's text, and typing in it again, stay in that secret's group", () => {
  const cleared = { ...changeling, text: "" };
  assert.equal(secretsGroup([changeling, debts], [cleared, debts]), "node:3:secret:12");
  assert.equal(secretsGroup([{ ...cleared, id: null }], [{ ...changeling, id: null }]), "node:3:secret:12");
});

test("a blank new row and a new id are not changes, so they do not split another field's group", () => {
  const hook = { ...told, hook: "A silver smith", secrets: [...told.secrets, fresh] };
  assert.equal(autosaveGroup(3, told, hook), "node:3:hook");
  assert.equal(secretsGroup([{ ...debts, id: null }], [debts]), undefined);
});

test("a new row holding only U+0085 is blank, as the engine counts it, so it is no change", () => {
  const nel: SecretRow = { key: "new-2", id: null, text: "\u0085", knownBy: nobody };
  assert.equal(autosaveGroup(3, told, { ...told, hook: "A silver smith", secrets: [...told.secrets, nel] }), "node:3:hook");
});

test("removing a secret, or changing who knows it, is a step of its own", () => {
  assert.equal(secretsGroup([changeling, debts], [debts]), undefined);
  assert.equal(secretsGroup([changeling], [{ ...changeling, knownBy: nobody }]), undefined);
  assert.equal(secretsGroup([changeling], [{ ...changeling, text: "She lies.", knownBy: nobody }]), undefined);
  // The same knowers, no longer hiding it, and nobody against everyone: neither changes the list of knowers.
  assert.equal(secretsGroup([changeling], [{ ...changeling, text: "She lies.", knownBy: { ...bySilas, beingHidden: false } }]), undefined);
  assert.equal(secretsGroup([debts], [{ ...debts, text: "She lies.", knownBy: { ...nobody, scope: "everyone" } }]), undefined);
});

test("a level the engine answered with is no change of the DM's, so typing goes on in its group", () => {
  const answered = { ...changeling, knownBy: { ...bySilas, level: "littleKnown" as const } };
  assert.equal(secretsGroup([answered], [{ ...changeling, text: "She lies." }]), "node:3:secret:12");
  assert.equal(autosaveGroup(3, { ...card, secrets: [answered] }, { ...card, hook: "x", secrets: [changeling] }), "node:3:hook");
});

test("a save that changes two secrets, or a secret and another field, has no group", () => {
  const both = [{ ...changeling, text: "x" }, { ...debts, text: "y" }];
  assert.equal(secretsGroup([changeling, debts], both), undefined);
  assert.equal(autosaveGroup(3, told, { ...told, hook: "x", secrets: [{ ...changeling, text: "x" }, debts] }), undefined);
});

test("a selected Node that still exists stays selected after a reload", () => {
  assert.equal(selectionAfterReload(4, [2, 4, 9]), 4);
});

test("a selected Node that is gone (undone creation, deletion) is deselected", () => {
  assert.equal(selectionAfterReload(4, [2, 9]), null);
});

test("no selection stays no selection", () => {
  assert.equal(selectionAfterReload(null, [2, 9]), null);
});
