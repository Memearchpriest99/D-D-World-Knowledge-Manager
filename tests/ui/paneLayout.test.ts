// Pins pane clamping, dragging, keyboard steps and the saved-layout round trip.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_WIDTHS,
  MIN_CANVAS,
  MIN_CARD,
  MIN_SIDE,
  SPLITTER_TOTAL,
  clampWidths,
  dragTo,
  nudge,
  parseWidths,
  serializeWidths,
} from "../../src/paneLayout.ts";

const TOTAL = 1400;

test("widths inside the limits are kept", () => {
  assert.deepEqual(clampWidths({ side: 300, card: 400 }, TOTAL), { side: 300, card: 400 });
});

test("a pane cannot shrink below its minimum", () => {
  assert.deepEqual(dragTo(DEFAULT_WIDTHS, "side", 10, TOTAL), { side: MIN_SIDE, card: 380 });
  assert.deepEqual(dragTo(DEFAULT_WIDTHS, "card", TOTAL - 10, TOTAL), { side: 280, card: MIN_CARD });
});

test("the canvas keeps its minimum width", () => {
  const out = dragTo(DEFAULT_WIDTHS, "side", 5000, TOTAL);
  assert.equal(TOTAL - SPLITTER_TOTAL - out.side - out.card >= MIN_CANVAS, true);
  assert.equal(out.card >= MIN_CARD, true);
});

test("dragging one splitter shrinks the other pane first, not the dragged one", () => {
  const out = dragTo({ side: 280, card: 500 }, "side", 600, TOTAL);
  assert.equal(out.side, 600);
  assert.equal(out.card, TOTAL - SPLITTER_TOTAL - MIN_CANVAS - 600);
});

test("a window too small for everything falls back to the minimums", () => {
  assert.deepEqual(clampWidths({ side: 500, card: 500 }, 600), { side: MIN_SIDE, card: MIN_CARD });
});

test("arrow keys move the handle, shift-sized steps are bigger, other keys are ignored", () => {
  const right = nudge(DEFAULT_WIDTHS, "side", "ArrowRight", false, TOTAL);
  assert.equal(right?.side, 296);
  assert.equal(nudge(DEFAULT_WIDTHS, "side", "ArrowLeft", true, TOTAL)?.side, 216);
  // The card's left handle moving right makes the card narrower.
  assert.equal(nudge(DEFAULT_WIDTHS, "card", "ArrowRight", false, TOTAL)?.card, 364);
  assert.equal(nudge(DEFAULT_WIDTHS, "side", "Enter", false, TOTAL), null);
});

test("a saved layout round-trips", () => {
  assert.deepEqual(parseWidths(serializeWidths({ side: 333.4, card: 410 })), { side: 333, card: 410 });
});

test("missing or damaged saved layouts give the defaults", () => {
  assert.deepEqual(parseWidths(null), DEFAULT_WIDTHS);
  assert.deepEqual(parseWidths("not json"), DEFAULT_WIDTHS);
  assert.deepEqual(parseWidths('{"side":"x","card":1}'), DEFAULT_WIDTHS);
  assert.deepEqual(parseWidths("null"), DEFAULT_WIDTHS);
});
