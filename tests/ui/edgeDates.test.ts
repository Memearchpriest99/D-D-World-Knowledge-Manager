import { test } from "node:test";
import assert from "node:assert/strict";
import { edgeDatesById, timeStateWarningText } from "../../src/edgeDates.ts";
import { edgeDateEntries, emptyDateForm, type DateForm } from "../../src/inWorldDate.ts";

function dayForm(year: string, month: number, day: string): DateForm {
  return { precision: "day", year, unknownYear: false, month, monthName: "", day, about: false };
}

test("a blank since and until are sent as no date", () => {
  const result = edgeDateEntries(emptyDateForm(), emptyDateForm());

  assert.deepEqual(result, { entries: { since: null, until: null } });
});

test("a filled since becomes an exact entry and a blank until stays empty", () => {
  const result = edgeDateEntries(dayForm("100", 3, "12"), emptyDateForm());

  assert.deepEqual(result, {
    entries: {
      since: { kind: "exact", year: 100, month: 3, day: 12, precision: "day", about: false },
      until: null,
    },
  });
});

test("an incomplete until is refused with the field named", () => {
  const result = edgeDateEntries(emptyDateForm(), dayForm("140", 4, ""));

  assert.deepEqual(result, { message: "Until: A day-precision date needs a month and a day." });
});

test("the warning is shown only when the engine flags a current Edge past its until", () => {
  assert.equal(timeStateWarningText(null), null);
  assert.equal(
    timeStateWarningText({ edgeId: 1, since: null, until: null, timeStateWarning: false }),
    null,
  );
  assert.match(
    timeStateWarningText({ edgeId: 1, since: null, until: null, timeStateWarning: true }) ?? "",
    /until date has passed/,
  );
});

test("each Edge finds its own dates in the batch the Node's list read", () => {
  const batch = [
    { edgeId: 7, since: null, until: null, timeStateWarning: false },
    { edgeId: 9, since: null, until: null, timeStateWarning: true },
  ];

  const byId = edgeDatesById(batch);

  assert.equal(byId.get(9)?.timeStateWarning, true);
  assert.equal(byId.get(7)?.edgeId, 7);
  assert.equal(byId.get(3), undefined);
});
