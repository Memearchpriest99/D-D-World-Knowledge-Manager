// The Timeline axis scale (ADR 0031, ticket 10): day numbering under the calendar's leap rule, per-Era minimum
// width with break marks, the Fit scale and its availability rule, and the zoom levels. Pure logic, no DOM.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  BREAK_PX,
  eraBandStyle,
  dayAtX,
  requestRange,
  rangeCovers,
  visibleDays,
  dayIndex,
  daysInYear,
  fitAvailable,
  fitPxPerDay,
  layoutAxis,
  dayToX,
  eraWidth,
  zoomPxPerDay,
  showsRepeatTicks,
  ZOOM_LEVELS,
  dateFromDay,
  xForDay,
  type AxisCalendar,
} from "../../src/timelineAxis.ts";

const plain: AxisCalendar = { months: Array.from({ length: 12 }, () => ({ days: 30 })), leap: null };
const twoMonths: AxisCalendar = {
  months: [{ days: 30 }, { days: 30 }],
  leap: { every: 2, month: 2, days: 1 },
};

test("day numbers count whole years and months before the date", () => {
  // Two 360-day years, then two 30-day months, then four days: 720 + 60 + 4.
  assert.equal(dayIndex(plain, { year: 2, month: 3, day: 5 }), 784);
});

test("a leap year adds its extra days to the leap month", () => {
  // Year 0 is a leap year (61 days), so year 1 starts on day 61 and year 2 on day 121.
  assert.equal(daysInYear(twoMonths, 0), 61);
  assert.equal(daysInYear(twoMonths, 1), 60);
  assert.equal(dayIndex(twoMonths, { year: 2, month: 1, day: 1 }), 121);
});

test("day numbers before year zero are negative and respect leap years", () => {
  // Year -1 has 60 days, so it starts on day -60; year -2 has 61 days (a leap year), so it starts on day -121.
  assert.equal(dayIndex(twoMonths, { year: -1, month: 1, day: 1 }), -60);
  assert.equal(dayIndex(twoMonths, { year: -2, month: 1, day: 1 }), -121);
});

test("an Era is as wide as its span at the scale, but never under the minimum", () => {
  assert.equal(eraWidth(1000, 1, 100), 1000);
  assert.equal(eraWidth(8, 1, 100), 100);
});

test("the axis places Eras end to end with a break mark between them", () => {
  const layout = layoutAxis(
    [
      { name: "A", startDay: 0, endDay: 10, secret: false },
      { name: "B", startDay: 10, endDay: 1010, secret: false },
    ],
    1,
    100,
  );
  assert.equal(layout.eras[0].x0, 0);
  assert.equal(layout.eras[0].width, 100);
  assert.equal(layout.eras[1].x0, 100 + BREAK_PX);
  assert.equal(layout.eras[1].width, 1000);
  assert.equal(layout.width, 100 + BREAK_PX + 1000);
});

test("inside an Era the scale is linear from its own width", () => {
  const layout = layoutAxis(
    [
      { name: "A", startDay: 0, endDay: 10, secret: false },
      { name: "B", startDay: 10, endDay: 1010, secret: false },
    ],
    1,
    100,
  );
  // Era B starts at x 112 and spans 1000 days over 1000 px, so day 510 is 500 px in.
  assert.equal(dayToX(layout, 510), 112 + 500);
  // Era A is 10 days over 100 px: the minimum width stretches it, so day 5 sits at 50 px.
  assert.equal(dayToX(layout, 5), 50);
});

test("a day outside the axis has no position", () => {
  const layout = layoutAxis([{ name: "A", startDay: 0, endDay: 10, secret: false }], 1, 100);
  assert.equal(dayToX(layout, 10), null);
  assert.equal(dayToX(layout, -1), null);
});

test("Fit is available only when every Era keeps its minimum width on screen", () => {
  // Four Eras at 60 px need 4x60 + 3x12 = 276 px; the 20 px margin is kept free.
  assert.equal(fitAvailable(4, 296, 60), true);
  assert.equal(fitAvailable(4, 295, 60), false);
  // At 100 px the prototype's threshold is about 456 px.
  assert.equal(fitAvailable(4, 456, 100), true);
  assert.equal(fitAvailable(4, 455, 100), false);
});

test("Fit solves the scale so the axis exactly fills the viewport", () => {
  // Two 100-day Eras at 1 px/day with no minimum: 2 x 100k + 12 = 980 - 12 => k = 4.9.
  const k = fitPxPerDay([100, 100], 1012, 0);
  assert.ok(Math.abs(k - 4.9) < 1e-6, `expected 4.9, got ${k}`);
});

test("Fit keeps a short Era at the minimum width while the long one scales", () => {
  // Spans 10 and 1000 days, viewport 400 px (380 usable), minimum 100 px. The short Era stays at 100 px:
  // 100 + 1000k + 12 = 380, so k = 0.268.
  const k = fitPxPerDay([10, 1000], 400, 100);
  assert.ok(Math.abs(k - 0.268) < 1e-6, `expected 0.268, got ${k}`);
});

test("the zoom levels run era, year, month, day with a growing scale", () => {
  assert.deepEqual(ZOOM_LEVELS, ["era", "year", "month", "day"]);
  const scales = ZOOM_LEVELS.map(zoomPxPerDay);
  for (let i = 1; i < scales.length; i++) assert.ok(scales[i] > scales[i - 1]);
});

test("repeating ticks show only at month and day zoom", () => {
  assert.equal(showsRepeatTicks("era"), false);
  assert.equal(showsRepeatTicks("year"), false);
  assert.equal(showsRepeatTicks("month"), true);
  assert.equal(showsRepeatTicks("day"), true);
});

test("a day number turns back into its calendar date, across leap years and before year zero", () => {
  for (const day of [-500, -121, -61, -60, -1, 0, 1, 60, 61, 121, 500, 1000]) {
    const date = dateFromDay(twoMonths, day);
    assert.equal(dayIndex(twoMonths, date), day, `round trip of day ${day}`);
  }
  assert.deepEqual(dateFromDay(twoMonths, 121), { year: 2, month: 1, day: 1 });
});

test("the axis ends clamp to the edges and keep an in-between day linear", () => {
  const layout = layoutAxis([{ name: "A", startDay: 0, endDay: 10, secret: false }], 1, 100);
  assert.equal(xForDay(layout, -5), 0);
  assert.equal(xForDay(layout, 10), 100);
  assert.equal(xForDay(layout, 5), 50);
});

// ---- Visible range (ticket 11): repeat ticks are requested only for the days on screen ----

test("dayAtX reads the day under an x position, inside an Era", () => {
  const layout = layoutAxis([{ name: "A", startDay: 0, endDay: 100, secret: false }], 1, 0);
  assert.equal(dayAtX(layout, 25), 25);
});

test("dayAtX on a break mark reads the start of the next Era", () => {
  const layout = layoutAxis(
    [
      { name: "A", startDay: 0, endDay: 100, secret: false },
      { name: "B", startDay: 100, endDay: 200, secret: false },
    ],
    1,
    0,
  );
  // Era A ends at x=100, the break runs 100 to 112, Era B starts at 112 and day 100.
  assert.equal(dayAtX(layout, 106), 100);
});

test("dayAtX clamps a position past the axis to its last day", () => {
  const layout = layoutAxis([{ name: "A", startDay: 0, endDay: 100, secret: false }], 1, 0);
  assert.equal(dayAtX(layout, 5000), 100);
});

test("visibleDays spans from the left edge to the right edge of the viewport", () => {
  const layout = layoutAxis([{ name: "A", startDay: 0, endDay: 1000, secret: false }], 1, 0);
  assert.deepEqual(visibleDays(layout, 200, 300), { from: 200, to: 500 });
});

test("requestRange pads the visible days by the given days on each side", () => {
  const range = requestRange({ from: 200, to: 500 }, 300);
  assert.deepEqual(range, { from: -100, to: 800 });
});

test("rangeCovers is true while the visible days stay inside the requested range", () => {
  assert.equal(rangeCovers({ from: 0, to: 800 }, { from: 100, to: 700 }), true);
});

test("rangeCovers is false once the visible days leave the requested range", () => {
  assert.equal(rangeCovers({ from: 0, to: 800 }, { from: 100, to: 900 }), false);
});

test("a secret Era is drawn hatched and an open Era solid", () => {
  assert.equal(eraBandStyle({ name: "Lost", startDay: 0, endDay: 10, secret: true }), "hatched");
  assert.equal(eraBandStyle({ name: "Open", startDay: 0, endDay: 10, secret: false }), "solid");
});
