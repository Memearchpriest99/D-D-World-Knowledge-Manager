// Pins the calendar editor's pure logic (ticket 01): the derived weeks display, the weekday names the DM types,
// and the draft's month list.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  describeRename,
  meanYearDays,
  draftFromCalendar,
  draftWeeks,
  emptyRenameDraft,
  monthNumbers,
  parseWeekdays,
  renameFromDraft,
  weeksLabel,
  withoutMonth,
  type Calendar,
  type CalendarInput,
} from "../../src/calendar.ts";

const month = (weeks: number, leftoverDays: number, outsideWeek = false) => ({
  number: 1,
  name: "Frost",
  days: weeks * 7 + leftoverDays,
  outsideWeek,
  weeks,
  leftoverDays,
});

test("a month of whole weeks reads as its week count", () => {
  assert.equal(weeksLabel(month(4, 0)), "4 weeks");
  assert.equal(weeksLabel(month(1, 0)), "1 week");
});

test("a month that ends mid-week reads as its whole weeks and the days after", () => {
  assert.equal(weeksLabel(month(4, 3)), "4 weeks and 3 days");
  assert.equal(weeksLabel(month(1, 1)), "1 week and 1 day");
});

test("a month shorter than one week reads as its days", () => {
  assert.equal(weeksLabel(month(0, 3)), "3 days");
  assert.equal(weeksLabel(month(0, 1)), "1 day");
});

test("a month flagged outside the week takes no weeks", () => {
  assert.equal(weeksLabel(month(0, 1, true)), "Outside the week");
});

test("a draft month's weeks are its length over the week, with the remainder", () => {
  assert.deepEqual(draftWeeks(31, 7), { weeks: 4, leftoverDays: 3 });
  assert.deepEqual(draftWeeks(30, 6), { weeks: 5, leftoverDays: 0 });
  assert.deepEqual(draftWeeks(1, 7), { weeks: 0, leftoverDays: 1 });
});

test("a draft week of no days or a non-number shows no weeks rather than a wrong count", () => {
  assert.deepEqual(draftWeeks(10, 0), { weeks: 0, leftoverDays: 0 });
  assert.deepEqual(draftWeeks(Number.NaN, 7), { weeks: 0, leftoverDays: 0 });
});

test("typed weekday names split on commas and keep their order", () => {
  assert.deepEqual(parseWeekdays("Ash, Bone ,Cinder"), ["Ash", "Bone", "Cinder"]);
});

test("empty weekday text means no weekday names", () => {
  assert.deepEqual(parseWeekdays("   "), []);
});

test("a blank weekday entry is kept blank for the engine to refuse", () => {
  assert.deepEqual(parseWeekdays("Ash,,Cinder"), ["Ash", "", "Cinder"]);
});

test("a saved calendar becomes a draft with the same months, week and present date", () => {
  const saved: Calendar = {
    months: [
      { number: 1, name: "Frost", days: 10, outsideWeek: false, weeks: 1, leftoverDays: 3 },
      { number: 2, name: "Midwinter", days: 1, outsideWeek: true, weeks: 0, leftoverDays: 1 },
    ],
    weekdays: ["Ash", "Bone", "Cinder"],
    daysPerWeek: 3,
    leap: { every: 4, month: 1, days: 1 },
    present: { year: -3, month: 2, day: 1 },
  };

  const draft = draftFromCalendar(saved);

  assert.deepEqual(draft, {
    months: [
      { name: "Frost", days: 10, outsideWeek: false },
      { name: "Midwinter", days: 1, outsideWeek: true },
    ],
    weekdays: ["Ash", "Bone", "Cinder"],
    daysPerWeek: 3,
    leap: { every: 4, month: 1, days: 1 },
    present: { year: -3, month: 2, day: 1 },
  });
});

test("removing a month keeps the present date and the leap month within the calendar", () => {
  const draft: CalendarInput = {
    months: [
      { name: "Frost", days: 10, outsideWeek: false },
      { name: "Thaw", days: 10, outsideWeek: false },
    ],
    weekdays: [],
    daysPerWeek: 7,
    leap: { every: 4, month: 2, days: 1 },
    present: { year: 1, month: 2, day: 3 },
  };

  const after = withoutMonth(draft, 1);

  assert.equal(after.months.length, 1);
  assert.equal(after.present.month, 1);
  assert.equal(after.leap?.month, 1);
});

test("the month numbers offered for a calendar run from one to its length", () => {
  assert.deepEqual(monthNumbers(3), [1, 2, 3]);
  assert.deepEqual(monthNumbers(0), [1]);
});

test("a rename draft is sent with its numbers, a trimmed name and no note when it is blank", () => {
  const draft = { ...emptyRenameDraft(), kind: "month" as const, number: "8", name: "Augustus", year: "60", month: "1", day: "1", note: "  " };
  assert.deepEqual(renameFromDraft(draft), {
    kind: "month",
    number: 8,
    name: "Augustus",
    effective: { year: 60, month: 1, day: 1 },
    note: null,
  });
  assert.equal(renameFromDraft({ ...draft, note: " Augustus names it " }).note, "Augustus names it");
});

test("a rename lists the calendar's own name, the new name and the date it takes effect", () => {
  const line = describeRename(
    { id: 1, kind: "month", number: 8, name: "Augustus", effective: { year: 60, month: 1, day: 1 }, note: "by decree" },
    "August",
  );
  assert.equal(line, "Month 8 (August) is called Augustus from year 60, month 1, day 1 (by decree)");
});

test("the mean year is the normal months plus the leap days spread over the leap cycle", () => {
  const calendar = {
    months: [
      { number: 1, name: "A", days: 30 },
      { number: 2, name: "B", days: 20 },
    ],
    leap: { every: 4, month: 2, days: 2 },
  } as unknown as Calendar;

  assert.equal(meanYearDays(calendar), 50.5);
});

test("a calendar without a leap rule has a mean year of its months alone", () => {
  const calendar = { months: [{ number: 1, name: "A", days: 12 }], leap: null } as unknown as Calendar;

  assert.equal(meanYearDays(calendar), 12);
});
