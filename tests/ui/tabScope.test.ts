// Pins which keys and targets start a child with Tab and which leave keyboard navigation alone.
import { test } from "node:test";
import assert from "node:assert/strict";
import { tabStartsChild, type TabContext } from "../../src/tabScope.ts";

const base: TabContext = {
  key: "Tab",
  shiftKey: false,
  editing: false,
  onCanvas: false,
  onNodeItem: false,
  onBody: false,
  nodeSelected: true,
  childOpen: false,
};

test("Tab on the document body starts a child when a Node is selected", () => {
  assert.equal(tabStartsChild({ ...base, onBody: true }), true);
});

test("Tab on the canvas starts a child when a Node is selected", () => {
  assert.equal(tabStartsChild({ ...base, onCanvas: true }), true);
});

test("Tab on a Node list item starts a child when a Node is selected", () => {
  assert.equal(tabStartsChild({ ...base, onNodeItem: true }), true);
});

test("Tab on any other control behaves normally, so keyboard navigation still works", () => {
  // Buttons, links and selects that are not the canvas or a Node list item.
  assert.equal(tabStartsChild({ ...base, onBody: false }), false);
  assert.equal(tabStartsChild({ ...base, onBody: false, onCanvas: false, onNodeItem: false }), false);
});

test("Tab in a text field never starts a child", () => {
  assert.equal(tabStartsChild({ ...base, onBody: true, editing: true }), false);
});

test("Shift+Tab, other keys, no selection and an open child creator never start a child", () => {
  assert.equal(tabStartsChild({ ...base, onBody: true, shiftKey: true }), false);
  assert.equal(tabStartsChild({ ...base, onBody: true, key: "Enter" }), false);
  assert.equal(tabStartsChild({ ...base, onBody: true, nodeSelected: false }), false);
  assert.equal(tabStartsChild({ ...base, onBody: true, childOpen: true }), false);
});
