import { test } from "node:test";
import assert from "node:assert/strict";
import {
  dateFieldDisplay,
  emptyDateForm,
  formFromDate,
  parseYearsAgo,
  yearsAgoEntry,
  entryFromForm,
  isBlankDateForm,
  emptyRepeatForm,
  repeatFormFrom,
  repeatFromForm,
  repeatSummary,
  type DateForm,
  type RepeatForm,
} from "../../src/inWorldDate.ts";

function form(overrides: Partial<DateForm>): DateForm {
  return { ...emptyDateForm(), ...overrides };
}

test("parseYearsAgo reads a plain count, a count with a thousands comma, and the full phrase", () => {
  assert.equal(parseYearsAgo("3000"), 3000);
  assert.equal(parseYearsAgo("3,000"), 3000);
  assert.equal(parseYearsAgo("about 3,000 years ago"), 3000);
  assert.equal(parseYearsAgo("  12 years ago "), 12);
});

test("parseYearsAgo refuses text that is not a whole number of years", () => {
  assert.equal(parseYearsAgo(""), null);
  assert.equal(parseYearsAgo("a long time ago"), null);
  assert.equal(parseYearsAgo("-5"), null);
  assert.equal(parseYearsAgo("2.5 years ago"), null);
});

test("yearsAgoEntry sends the count for the engine to resolve against the present date", () => {
  assert.deepEqual(yearsAgoEntry(3000), { kind: "yearsAgo", years: 3000 });
});

test("a day-precision form becomes an exact entry with its month and day", () => {
  const result = entryFromForm(form({ precision: "day", year: "1000", month: 3, day: "12" }));
  assert.deepEqual(result, {
    entry: { kind: "exact", year: 1000, month: 3, day: 12, precision: "day", about: false },
  });
});

test("an unknown year sends no year and keeps the month and day", () => {
  const result = entryFromForm(form({ precision: "day", unknownYear: true, month: 6, day: "1" }));
  assert.deepEqual(result, {
    entry: { kind: "exact", year: null, month: 6, day: 1, precision: "day", about: false },
  });
});

test("a year-precision form drops any month and day", () => {
  const result = entryFromForm(form({ precision: "year", year: "988", month: 4, day: "2", about: true }));
  assert.deepEqual(result, {
    entry: { kind: "exact", year: 988, month: null, day: null, precision: "year", about: true },
  });
});

test("a form asking for a day must have one, and the year must be a whole number unless unknown", () => {
  assert.match(
    (entryFromForm(form({ precision: "day", year: "1000", month: 3, day: "" })) as { message: string }).message,
    /day/,
  );
  assert.match(
    (entryFromForm(form({ precision: "year", year: "soon" })) as { message: string }).message,
    /year/,
  );
});

test("a stored date fills the form back in, so editing starts from what is saved", () => {
  const saved = formFromDate({ year: null, month: 6, day: 1, precision: "day", about: true });
  assert.equal(saved.unknownYear, true);
  assert.equal(saved.about, true);
  assert.equal(saved.month, 6);
  assert.equal(saved.day, "1");
});

test("the field shows the engine's display text, or says there is no date", () => {
  assert.equal(dateFieldDisplay(null), "No date set");
  assert.equal(
    dateFieldDisplay({ date: { year: 1000, month: 3, day: 12, precision: "day", about: false }, display: "12 March 1000" }),
    "12 March 1000",
  );
});

function repeatForm(overrides: Partial<RepeatForm>): RepeatForm {
  return { ...emptyRepeatForm(), ...overrides };
}

test("a repeat form defaults to no repeat, every 1 year, and no end", () => {
  const empty = emptyRepeatForm();
  assert.equal(empty.enabled, false);
  assert.equal(empty.every, "1");
  assert.equal(empty.untilEnabled, false);
});

test("a stored repeat fills the repeat form back in", () => {
  const form = repeatFormFrom({ everyYears: 3, until: { year: 1020, month: 6, day: 1 } });
  assert.equal(form.enabled, true);
  assert.equal(form.every, "3");
  assert.equal(form.untilEnabled, true);
  assert.equal(form.untilYear, "1020");
  assert.equal(form.untilMonth, 6);
  assert.equal(form.untilDay, "1");
  assert.equal(repeatFormFrom(null).enabled, false);
});

test("a repeat form becomes a repeat, with an end only when one is set", () => {
  const yearly = repeatFromForm(repeatForm({ enabled: true, every: "1" }));
  assert.deepEqual(yearly, { repeat: { everyYears: 1, until: null } });

  const bounded = repeatFromForm(
    repeatForm({ enabled: true, every: "2", untilEnabled: true, untilYear: "1020", untilMonth: 6, untilDay: "1" }),
  );
  assert.deepEqual(bounded, { repeat: { everyYears: 2, until: { year: 1020, month: 6, day: 1 } } });
});

test("a repeat form that is off stops the repeat, and a bad interval or end is refused", () => {
  assert.deepEqual(repeatFromForm(repeatForm({ enabled: false })), { repeat: null });
  assert.ok("message" in repeatFromForm(repeatForm({ enabled: true, every: "0" })));
  assert.ok("message" in repeatFromForm(repeatForm({ enabled: true, every: "two" })));
  assert.ok(
    "message" in
      repeatFromForm(repeatForm({ enabled: true, every: "1", untilEnabled: true, untilYear: "1020", untilMonth: null })),
  );
});

test("the repeat summary says what the Node does in plain words", () => {
  assert.equal(repeatSummary(null), "Does not repeat");
  assert.equal(repeatSummary({ everyYears: 1, until: null }), "Repeats every year");
  assert.equal(repeatSummary({ everyYears: 3, until: null }), "Repeats every 3 years");
  assert.equal(
    repeatSummary({ everyYears: 1, until: { year: 1020, month: 6, day: 1 } }, ["January", "February", "March", "April", "May", "June"]),
    "Repeats every year until 1 June 1020",
  );
});

test("a typed month name is sent as a named entry, so any name the month has had is accepted", () => {
  const result = entryFromForm(form({ precision: "day", year: "60", monthName: "Sextilis", day: "5" }));

  assert.deepEqual(result, {
    entry: { kind: "named", year: 60, monthName: "Sextilis", day: 5, precision: "day", about: false },
  });
});

test("a typed month name is trimmed and works at month precision", () => {
  const result = entryFromForm(form({ precision: "month", year: "60", monthName: "  August " }));

  assert.deepEqual(result, {
    entry: { kind: "named", year: 60, monthName: "August", day: null, precision: "month", about: false },
  });
});

test("a month picked and a month typed together are refused, so one is never silently dropped", () => {
  const result = entryFromForm(form({ precision: "day", year: "60", month: 8, monthName: "Sextilis", day: "5" }));

  assert.deepEqual(result, { message: "Pick a month or type its name, not both." });
});

test("a typed month name counts as the month for the day check", () => {
  const result = entryFromForm(form({ precision: "day", year: "60", monthName: "Sextilis", day: "" }));

  assert.deepEqual(result, { message: "A day-precision date needs a month and a day." });
});

test("a year-precision date ignores a typed month name", () => {
  const result = entryFromForm(form({ precision: "year", year: "60", monthName: "Sextilis" }));

  assert.deepEqual(result, {
    entry: { kind: "exact", year: 60, month: null, day: null, precision: "year", about: false },
  });
});

test("a typed month name alone makes the date form non-blank", () => {
  assert.equal(isBlankDateForm(form({ monthName: "Sextilis" })), false);
});
