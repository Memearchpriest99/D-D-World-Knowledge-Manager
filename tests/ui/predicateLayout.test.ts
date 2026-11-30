// Pins Predicate wrapping, label room and ring spacing on the canvas.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  estimateTextWidth,
  wrapPredicate,
  ringSpacing,
  viewSpacing,
  widenSpacing,
  labelsAlwaysVisible,
  predicateNotice,
  MIN_SPACING_PX,
  MAX_SPACING_PX,
  ALWAYS_LABEL_EDGE_LIMIT,
  longestPredicateByRing,
  layoutPredicate,
  predicateBoxHeight,
  LABEL_MAX_LINES,
} from "../../src/predicateLayout.ts";

test("a longer Predicate is estimated wider than a shorter one at 11 px", () => {
  assert.ok(estimateTextWidth("is the sworn liege of") > estimateTextWidth("knows"));
});

test("wrapping keeps every line within the maximum line width", () => {
  const lines = wrapPredicate("has been secretly funding the rebels of the northern marches", 120, 5);
  assert.ok(lines.length > 1, "a long Predicate wraps");
  for (const line of lines) assert.ok(estimateTextWidth(line) <= 120, `"${line}" is too wide`);
  assert.equal(lines.join(" "), "has been secretly funding the rebels of the northern marches");
});

test("wrapping stops at the maximum line count and marks the cut with an ellipsis", () => {
  const lines = wrapPredicate("one two three four five six seven eight nine ten eleven twelve", 60, 2);
  assert.equal(lines.length, 2);
  assert.ok(lines[1].endsWith("…"));
});

test("a long Predicate wraps onto as many lines as it needs, with no ellipsis", () => {
  const text = "has been secretly funding the rebels of the northern marches and paying the garrison at the old keep every quarter day";
  const lines = wrapPredicate(text);
  assert.ok(lines.length > 3, "more than the old three-line cap");
  assert.equal(lines.join(" "), text, "every word is kept");
  assert.ok(!lines.some((line) => line.includes("…")), "nothing is marked as cut");
});

test("the hard line guard is 12 lines, far above realistic Predicates", () => {
  assert.equal(LABEL_MAX_LINES, 12);
});

test("a Predicate within the guard is not cut, and the wrapped lines are the whole text", () => {
  const { lines, cut } = layoutPredicate("is the sworn liege of the northern marches");
  assert.equal(cut, false);
  assert.equal(lines.join(" "), "is the sworn liege of the northern marches");
});

test("a Predicate past the hard guard is cut with an ellipsis and reports that it was cut", () => {
  const text = Array.from({ length: 200 }, (_, i) => "word" + i).join(" ");
  const { lines, cut } = layoutPredicate(text);
  assert.equal(cut, true);
  assert.equal(lines.length, LABEL_MAX_LINES);
  assert.ok(lines[LABEL_MAX_LINES - 1].endsWith("…"));
  assert.ok(text.startsWith(lines[0]), "the kept text is the start of the full Predicate");
});

test("a Predicate on more lines needs more room than one of the same width on fewer lines", () => {
  const two = "abcdefgh ".repeat(4).trim(); // two words per 120 px line: 2 lines
  const six = "abcdefgh ".repeat(12).trim(); // 6 lines
  assert.equal(wrapPredicate(two).length, 2);
  assert.equal(wrapPredicate(six).length, 6);
  assert.ok(ringSpacing(six) > ringSpacing(two));
});

test("a label box grows with its line count", () => {
  assert.ok(predicateBoxHeight(3) > predicateBoxHeight(1));
  assert.ok(predicateBoxHeight(6) > predicateBoxHeight(3));
});

test("a short Predicate stays on one line", () => {
  assert.deepEqual(wrapPredicate("knows", 120, 3), ["knows"]);
});

test("a longer Predicate gets more room between Nodes than a shorter one", () => {
  assert.ok(ringSpacing("is the sworn liege of the northern marches") > ringSpacing("knows"));
});

test("ring spacing is bounded between the minimum and the maximum", () => {
  assert.equal(ringSpacing(""), MIN_SPACING_PX);
  assert.equal(ringSpacing("x".repeat(500)), MAX_SPACING_PX);
  assert.ok(MIN_SPACING_PX < MAX_SPACING_PX);
});

test("the view uses the widest ring's spacing", () => {
  assert.equal(viewSpacing(["knows", "is the sworn liege of the northern marches"]), ringSpacing("is the sworn liege of the northern marches"));
  assert.equal(viewSpacing([]), MIN_SPACING_PX);
});

test("widening steps grow spacing but never past the maximum", () => {
  const next = widenSpacing(MIN_SPACING_PX);
  assert.ok(next > MIN_SPACING_PX);
  assert.equal(widenSpacing(MAX_SPACING_PX), MAX_SPACING_PX);
});

test("labels are always shown for views of 40 Edges or fewer", () => {
  assert.equal(ALWAYS_LABEL_EDGE_LIMIT, 40);
  assert.equal(labelsAlwaysVisible(40), true);
  assert.equal(labelsAlwaysVisible(41), false);
});

test("views over the threshold get a notice saying how many links they have", () => {
  assert.equal(predicateNotice(40), null);
  assert.equal(predicateNotice(57), "Predicates shown on hover because this view has 57 links");
});

test("each ring takes the longest label among the Edges that reach it", () => {
  const byRing = longestPredicateByRing([
    { ring: 1, text: "knows" },
    { ring: 1, text: "is the sworn liege of" },
    { ring: 2, text: "located in" },
  ]);
  assert.equal(byRing[1], "is the sworn liege of");
  assert.equal(byRing[2], "located in");
  assert.equal(byRing[0], undefined);
});
