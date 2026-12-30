// From the engine's dated Nodes, Eras, renames and occurrences to positioned Timeline items (ADR 0031, ticket 10).
// Expected days come from the calendar arithmetic worked out by hand (360-day years, twelve 30-day months).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  timelineItems,
  buildAxisEras,
  epochMarkers,
  renameMarkers,
  tickSpans,
  tickSpansByItem,
} from "../../src/timelineAxis.ts";
import type { AxisCalendar } from "../../src/timelineAxis.ts";

const cal: AxisCalendar = { months: Array.from({ length: 12 }, () => ({ days: 30 })), leap: null };
const YEAR = 360;

test("an Event is a marker on its day", () => {
  const items = timelineItems(cal, [
    {
      nodeId: 1,
      title: "Founding",
      kind: "event",
      repeat: null,
      start: { date: { year: 2, month: 3, day: 5, precision: "day", about: false, }, display: "" },
      end: null,
    },
  ]);
  assert.deepEqual(items, [{ id: 1, title: "Founding", kind: "event", startDay: 2 * YEAR + 60 + 4, endDay: 2 * YEAR + 60 + 5 }]);
});

test("a Period spans from its start day to the end of its end day", () => {
  const items = timelineItems(cal, [
    {
      nodeId: 2,
      title: "War",
      kind: "period",
      repeat: null,
      start: { date: { year: 1, month: 1, day: 1, precision: "day", about: false }, display: "" },
      end: { date: { year: 1, month: 1, day: 10, precision: "day", about: false }, display: "" },
    },
  ]);
  assert.equal(items[0].kind, "period");
  assert.equal(items[0].startDay, YEAR);
  assert.equal(items[0].endDay, YEAR + 10);
});

test("a month or year precision covers the whole month or year", () => {
  const items = timelineItems(cal, [
    {
      nodeId: 3,
      title: "Winter",
      kind: "period",
      repeat: null,
      start: { date: { year: 1, month: 2, day: null, precision: "month", about: false }, display: "" },
      end: { date: { year: 3, month: null, day: null, precision: "year", about: false }, display: "" },
    },
  ]);
  assert.equal(items[0].startDay, YEAR + 30);
  assert.equal(items[0].endDay, 4 * YEAR);
});

test("an undated year is left out until the tray takes it", () => {
  const items = timelineItems(cal, [
    {
      nodeId: 4,
      title: "Somewhen",
      kind: "event",
      repeat: null,
      start: { date: { year: null, month: 1, day: 1, precision: "day", about: false }, display: "" },
      end: null,
    },
  ]);
  assert.deepEqual(items, []);
});

test("the first Era opens at the earliest item and each Era runs to the next", () => {
  const eras = buildAxisEras(
    cal,
    [
      { name: "Dawn", start: null, secret: false },
      { name: "Sundering", start: { year: 500, month: 1, day: 1 }, secret: true },
    ],
    [{ startDay: 100 * YEAR, endDay: 100 * YEAR + 1 }],
    { year: 520, month: 1, day: 1 },
  );
  assert.equal(eras.length, 2);
  assert.equal(eras[0].startDay, 100 * YEAR);
  assert.equal(eras[0].endDay, 500 * YEAR);
  assert.equal(eras[1].startDay, 500 * YEAR);
  assert.equal(eras[1].secret, true);
  // The last Era runs at least to the present date.
  assert.equal(eras[1].endDay, 520 * YEAR);
});

test("an Epoch is a marker where its Era begins", () => {
  const markers = epochMarkers(cal, [
    { name: "Dawn", start: null, epoch: null },
    {
      name: "Sundering",
      start: { year: 500, month: 1, day: 1 },
      epoch: { beforeLabel: "BE", afterLabel: "AE", yearZero: false },
    },
  ]);
  assert.deepEqual(markers, [{ day: 500 * YEAR, label: "Epoch AE" }]);
});

test("a month rename is a marker on its effective day, a weekday rename is not", () => {
  const markers = renameMarkers(cal, [
    { kind: "month", number: 8, name: "Harvest", effective: { year: 300, month: 2, day: 1 } },
    { kind: "weekday", number: 1, name: "Sunday", effective: { year: 300, month: 2, day: 1 } },
  ]);
  assert.deepEqual(markers, [{ day: 300 * YEAR + 30, label: "Month 8 is Harvest" }]);
});

test("a repeat tick is every occurrence except the Node's own first day", () => {
  const own = 10 * YEAR;
  const spans = tickSpans(
    cal,
    [
      { start: { year: 10, month: 1, day: 1 }, end: null },
      { start: { year: 11, month: 1, day: 1 }, end: null },
      { start: { year: 12, month: 1, day: 1 }, end: { year: 12, month: 1, day: 3 } },
    ],
    own,
  );
  assert.deepEqual(spans, [
    { startDay: 11 * YEAR, endDay: 11 * YEAR + 1 },
    { startDay: 12 * YEAR, endDay: 12 * YEAR + 3 },
  ]);
});

test("the bulk answer gives each repeating item its own ticks, and leaves out an item not on the axis", () => {
  const items = [
    { id: 7, title: "Festival", kind: "event" as const, startDay: 10 * YEAR, endDay: 10 * YEAR + 1 },
  ];
  const spans = tickSpansByItem(
    cal,
    items,
    [
      {
        nodeId: 7,
        occurrences: [
          { start: { year: 10, month: 1, day: 1 }, end: null },
          { start: { year: 11, month: 1, day: 1 }, end: null },
        ],
      },
      { nodeId: 99, occurrences: [{ start: { year: 11, month: 1, day: 1 }, end: null }] },
    ],
  );
  assert.deepEqual([...spans.keys()], [7]);
  assert.deepEqual(spans.get(7), [{ startDay: 11 * YEAR, endDay: 11 * YEAR + 1 }]);
});
