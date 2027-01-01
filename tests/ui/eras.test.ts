// Pins the Eras editor's pure logic (ticket 02): the drafts the editor holds, what it sends the engine, and the
// rules the editor shows without asking the engine (a blank label means the default, the first Era takes no start).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  draftsToInput,
  draftsFromEras,
  newEraDraft,
  parseWhole,
  withoutEra,
  type Era,
} from "../../src/eras.ts";

const saved: Era[] = [
  { position: 1, name: "Age of Ash", start: null, epoch: null, primary: "after", hook: null, secret: false, dmSecret: null },
  {
    position: 2,
    name: "Reign of Iron",
    start: { year: 5, month: 1, day: 1 },
    epoch: { beforeLabel: "BE1", afterLabel: "AE1", yearZero: true },
    primary: "before",
    hook: null,
    secret: false,
    dmSecret: null,
  },
];

test("a saved Era becomes a draft that keeps its start, Epoch and primary notation", () => {
  const [first, second] = draftsFromEras(saved);

  assert.equal(first.name, "Age of Ash");
  assert.equal(first.epoch, false);
  assert.equal(second.year, "5");
  assert.equal(second.month, "1");
  assert.equal(second.day, "1");
  assert.equal(second.epoch, true);
  assert.equal(second.afterLabel, "AE1");
  assert.equal(second.yearZero, true);
  assert.equal(second.primary, "before");
});

test("the first Era is sent with no start and no Epoch, whatever the draft holds", () => {
  const drafts = draftsFromEras(saved);
  drafts[0] = { ...drafts[0], year: "3", epoch: true };

  const [first] = draftsToInput(drafts);

  assert.equal(first.start, null);
  assert.equal(first.epoch, null);
});

test("a year alone is sent as a boundary with the month and day left out", () => {
  const drafts = [newEraDraft(1), { ...newEraDraft(2), year: "12", month: "", day: "" }];

  const [, second] = draftsToInput(drafts);

  assert.deepEqual(second.start, { year: 12, month: null, day: null });
});

test("a blank Epoch label is sent as null so the engine gives the default", () => {
  const drafts = [newEraDraft(1), { ...newEraDraft(2), year: "1", epoch: true, beforeLabel: " ", afterLabel: "Sundering" }];

  const [, second] = draftsToInput(drafts);

  assert.deepEqual(second.epoch, { beforeLabel: null, afterLabel: "Sundering", yearZero: false });
});

test("deleting a draft leaves the others in their order", () => {
  const drafts = draftsFromEras(saved);

  const left = withoutEra(drafts, 0);

  assert.deepEqual(left.map((d) => d.name), ["Reign of Iron"]);
});

test("a typed whole number is read and anything else is not a year", () => {
  assert.equal(parseWhole("-300"), -300);
  assert.equal(parseWhole(" 42 "), 42);
  assert.equal(parseWhole(""), null);
  assert.equal(parseWhole("3.5"), null);
  assert.equal(parseWhole("about 300"), null);
});

test("a secret Era keeps its hook, its secret flag and its secret text through the draft", () => {
  const lost: Era = {
    position: 2,
    name: "The Lost Century",
    start: { year: 5, month: 1, day: 1 },
    epoch: null,
    primary: "after",
    hook: "A century nobody wrote down",
    secret: true,
    dmSecret: "The empire fell in its third winter.",
  };

  const [draft] = draftsFromEras([lost]);
  const [payload] = draftsToInput([draft]);

  assert.equal(draft.hook, "A century nobody wrote down");
  assert.equal(draft.secret, true);
  assert.equal(draft.dmSecret, "The empire fell in its third winter.");
  assert.equal(payload.hook, "A century nobody wrote down");
  assert.equal(payload.secret, true);
  assert.equal(payload.dmSecret, "The empire fell in its third winter.");
});

test("a blank hook or secret text is sent as null, and a new Era is not secret", () => {
  const drafts = [newEraDraft(1), { ...newEraDraft(2), year: "3", hook: "  ", dmSecret: "" }];

  assert.equal(newEraDraft(2).secret, false);
  const [, second] = draftsToInput(drafts);

  assert.equal(second.hook, null);
  assert.equal(second.dmSecret, null);
  assert.equal(second.secret, false);
});
