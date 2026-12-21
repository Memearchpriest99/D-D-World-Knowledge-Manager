// Pins the "as of a date" view's pure rules: the preference default, what the engine is asked for, and month steps.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  asOfKey,
  asOfParam,
  DEFAULT_AS_OF_PREFERENCE,
  ghostClass,
  ghostSet,
  parseAsOfPreference,
  presentAsOf,
  stepMonth,
} from "../../src/asOf.ts";
import type { Calendar } from "../../src/calendar.ts";

const calendar: Calendar = {
  months: [
    { number: 1, name: "January", days: 31, outsideWeek: false, weeks: 4, leftoverDays: 3 },
    { number: 2, name: "February", days: 28, outsideWeek: false, weeks: 4, leftoverDays: 0 },
    { number: 3, name: "March", days: 31, outsideWeek: false, weeks: 4, leftoverDays: 3 },
  ],
  weekdays: [],
  daysPerWeek: 7,
  leap: null,
  present: { year: 1000, month: 6, day: 1 },
};

test("the as-of preference defaults to hidden, and anything but ghosted reads as hidden", () => {
  assert.equal(DEFAULT_AS_OF_PREFERENCE, "hidden");
  assert.equal(parseAsOfPreference(null), "hidden");
  assert.equal(parseAsOfPreference("nonsense"), "hidden");
  assert.equal(parseAsOfPreference("ghosted"), "ghosted");
});

test("a hidden view asks the engine for the date, and a ghosted view asks for everything", () => {
  const date = { year: 500, month: 2, day: 3 };
  assert.deepEqual(asOfParam(date, "hidden"), date);
  assert.equal(asOfParam(date, "ghosted"), null);
  assert.equal(asOfParam(null, "hidden"), null);
});

test("the request key changes with the date and with the preference", () => {
  const date = { year: 500, month: 2, day: 3 };
  assert.notEqual(asOfKey(date, "hidden"), asOfKey(null, "hidden"));
  assert.notEqual(asOfKey(date, "hidden"), asOfKey(date, "ghosted"));
});

test("the scrubber starts at the World's present date", () => {
  assert.deepEqual(presentAsOf(calendar), { year: 1000, month: 6, day: 1 });
});

test("stepping a month keeps the day where the month is long enough", () => {
  assert.deepEqual(stepMonth(calendar, { year: 500, month: 1, day: 20 }, 1), { year: 500, month: 2, day: 20 });
});

test("stepping a month clamps the day to a shorter month", () => {
  assert.deepEqual(stepMonth(calendar, { year: 500, month: 1, day: 31 }, 1), { year: 500, month: 2, day: 28 });
});

test("stepping a month wraps the year forwards and backwards", () => {
  assert.deepEqual(stepMonth(calendar, { year: 500, month: 3, day: 1 }, 1), { year: 501, month: 1, day: 1 });
  assert.deepEqual(stepMonth(calendar, { year: 500, month: 1, day: 1 }, -1), { year: 499, month: 3, day: 1 });
});

test("a ghosted node or edge is marked, and one that is not outside the date is not", () => {
  const ghost = ghostSet({ node_ids: [7], edge_ids: [3] });
  assert.equal(ghostClass(ghost, 7, "nodes"), "as-of-ghost");
  assert.equal(ghostClass(ghost, 3, "edges"), "as-of-ghost");
  assert.equal(ghostClass(ghost, 8, "nodes"), "");
  assert.equal(ghostClass(null, 7, "nodes"), "");
});
