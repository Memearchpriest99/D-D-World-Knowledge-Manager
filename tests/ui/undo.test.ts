// Pins undo and redo keys, button labels, the autosave group key and the selection after a reload.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  autosaveGroup,
  undoButtonText,
  undoShortcut,
  selectionAfterReload,
  textGroupKey,
  type ShortcutEvent,
} from "../../src/undo.ts";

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

const card = { title: "Mira", hook: "A smith", traits: "proud", secrets: "" };

test("an autosave that changes one text field is grouped under that field", () => {
  assert.equal(autosaveGroup(3, card, { ...card, hook: "A silver smith" }), "node:3:hook");
});

test("an autosave that changes several fields, or none, has no group key", () => {
  assert.equal(autosaveGroup(3, card, { ...card, hook: "x", title: "y" }), undefined);
  assert.equal(autosaveGroup(3, card, card), undefined);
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
