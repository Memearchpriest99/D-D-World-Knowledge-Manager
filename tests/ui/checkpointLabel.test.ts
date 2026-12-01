// Pins the wording of Checkpoint times, change counts and restore messages.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  checkpointChanges,
  checkpointLabel,
  checkpointWhen,
  restoreChatsChoices,
  restoreConfirmText,
  restoredNotice,
} from "../../src/checkpointLabel.ts";

// The clock is local time: the tests build local dates so the wording does not depend on the zone.
const now = new Date(2026, 10, 30, 18, 0); // Monday 30 November 2026, 18:00
const utc = (y: number, mo: number, d: number, h: number, mi: number) =>
  new Date(y, mo, d, h, mi).toISOString().replace(/\.\d{3}Z$/, "Z");

test("a Checkpoint taken earlier today reads Today with its time", () => {
  assert.equal(checkpointWhen(utc(2026, 10, 30, 14, 32), now), "Today 14:32");
});

test("a Checkpoint taken yesterday reads Yesterday with its time", () => {
  assert.equal(checkpointWhen(utc(2026, 10, 29, 21, 5), now), "Yesterday 21:05");
});

test("an older Checkpoint reads weekday, day and month, then time", () => {
  assert.equal(checkpointWhen(utc(2026, 10, 27, 9, 12), now), "Friday 27 November, 09:12");
});

test("a Checkpoint from an earlier year also shows the year", () => {
  assert.equal(checkpointWhen(utc(2025, 11, 25, 8, 0), now), "Thursday 25 December 2025, 08:00");
});

test("a Checkpoint at midnight by the local clock is still Today, not yesterday", () => {
  assert.equal(checkpointWhen(utc(2026, 10, 30, 0, 0), now), "Today 00:00");
});

test("change counts are singular for one and plural otherwise", () => {
  assert.equal(checkpointChanges(1), "1 change");
  assert.equal(checkpointChanges(12), "12 changes");
  assert.equal(checkpointChanges(0), "0 changes");
});

test("a list entry is the time then the change count", () => {
  const entry = { id: "20261130-143205-r1234", taken_at: utc(2026, 10, 30, 14, 32), revision: 1234, changes: 12 };
  assert.equal(checkpointLabel(entry, now), "Today 14:32, 12 changes");
  assert.equal(checkpointLabel({ ...entry, taken_at: utc(2026, 10, 29, 21, 5), changes: 1 }, now), "Yesterday 21:05, 1 change");
});

test("the list entry never shows ids, file names or revision numbers", () => {
  const entry = { id: "20261130-143205-r1234", taken_at: utc(2026, 10, 30, 14, 32), revision: 1234, changes: 12 };
  const text = checkpointLabel(entry, now);
  assert.doesNotMatch(text, /1234|r1234|20261130|\.world/);
});

test("the restore confirmation names the version and promises a saved copy of current work", () => {
  assert.equal(
    restoreConfirmText("Today 14:32"),
    "Restore the version from Today 14:32? Your current work is saved as a version first, so you can come back.",
  );
});

test("the status after a restore names the version restored", () => {
  assert.equal(restoredNotice("Yesterday 21:05"), "Restored the version from Yesterday 21:05.");
});

test("the chats choice offers keeping the current chats first, as the default", () => {
  const [first, second] = restoreChatsChoices;
  assert.equal(restoreChatsChoices.length, 2);
  assert.equal(first.value, "keep_current");
  assert.equal(first.label, "Keep my current chats");
  assert.equal(second.value, "as_they_were");
  assert.equal(second.label, "Restore the chats as they were in that version");
});

test("restoring the chats as they were says newer chats are removed and deleted ones do not come back", () => {
  const asThen = restoreChatsChoices[1].detail;
  assert.match(asThen, /started since then are removed/);
  assert.match(asThen, /deleted .*do not come back/);
  assert.match(restoreChatsChoices[0].detail, /stay as they are now/);
});
