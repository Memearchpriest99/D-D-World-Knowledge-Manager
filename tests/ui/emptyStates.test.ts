// Pins which empty state each part of the World screen shows (ticket 06): the first-step prompt in a blank World,
// the pointing hint when nothing is selected, and the Stubs section only when there are Stubs.
import { test } from "node:test";
import assert from "node:assert/strict";
import { canvasPrompt, cardPrompt, listShowsFirstStep, showStubsSection } from "../../src/emptyStates.ts";

test("a blank World shows the first-step prompt in the list, unless a search is showing results", () => {
  assert.equal(listShowsFirstStep({ nodeCount: 0, showingResults: false }), true);
  assert.equal(listShowsFirstStep({ nodeCount: 0, showingResults: true }), false);
  assert.equal(listShowsFirstStep({ nodeCount: 3, showingResults: false }), false);
});

test("the canvas offers the first step in a blank World, whatever is focused", () => {
  assert.equal(canvasPrompt({ nodeCount: 0, focusId: null }), "createFirst");
});

test("a World with Nodes but none focused on the canvas says to pick one", () => {
  assert.equal(canvasPrompt({ nodeCount: 3, focusId: null }), "pickNode");
  assert.equal(canvasPrompt({ nodeCount: 3, focusId: 7 }), null);
});

test("the card area points at the list and canvas when nothing is selected", () => {
  assert.equal(cardPrompt({ nodeCount: 3, selected: false }), "pickNode");
  assert.equal(cardPrompt({ nodeCount: 3, selected: true }), null);
});

test("a blank World tells the card area to create a Node first", () => {
  assert.equal(cardPrompt({ nodeCount: 0, selected: false }), "createFirst");
});

test("the Stubs section appears only when there are Stubs", () => {
  assert.equal(showStubsSection(0), false);
  assert.equal(showStubsSection(1), true);
});
