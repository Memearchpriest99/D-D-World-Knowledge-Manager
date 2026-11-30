// Pins the hop range options, custom hop validation, keyboard movement and batch merging.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  checkCustomHop,
  rangeOptions,
  moveRadioIndex,
  mergeBatches,
  hopLabel,
  CUSTOM_HOP_MIN,
  CUSTOM_HOP_MAX,
} from "../../src/hopRange.ts";

test("custom hop buttons are numbered 1 to 20", () => {
  assert.equal(CUSTOM_HOP_MIN, 1);
  assert.equal(CUSTOM_HOP_MAX, 20);
});

test("a number from 1 to 20 that is not saved yet is accepted, trimmed", () => {
  assert.deepEqual(checkCustomHop("4", []), { ok: true, value: 4 });
  assert.deepEqual(checkCustomHop("  20 ", [5]), { ok: true, value: 20 });
});

test("0 and 21 are refused as outside 1 to 20", () => {
  for (const input of ["0", "21", "99"]) {
    const result = checkCustomHop(input, []);
    assert.equal(result.ok, false, input);
    assert.match(result.ok ? "" : result.message, /1 to 20/);
  }
});

test("an empty box is refused with a message asking for a number", () => {
  const result = checkCustomHop("   ", []);
  assert.equal(result.ok, false);
  assert.match(result.ok ? "" : result.message, /number from 1 to 20/);
});

test("text, decimals and negative numbers are refused as not a whole number", () => {
  for (const input of ["two", "2.5", "-3", "1e1", "4 hops"]) {
    const result = checkCustomHop(input, []);
    assert.equal(result.ok, false, input);
    assert.match(result.ok ? "" : result.message, /whole number from 1 to 20/);
  }
});

test("1, 2 and 3 are refused because they are already built in", () => {
  for (const input of ["1", "2", "3"]) {
    const result = checkCustomHop(input, []);
    assert.equal(result.ok, false, input);
    assert.match(result.ok ? "" : result.message, /already built in/);
  }
});

test("a number already saved as a custom button is refused as a duplicate", () => {
  const result = checkCustomHop("7", [4, 7]);
  assert.equal(result.ok, false);
  assert.match(result.ok ? "" : result.message, /already a button/);
});

test("the range options are 1, 2, 3, All, then the saved custom buttons smallest first", () => {
  assert.deepEqual(rangeOptions([9, 4]), [1, 2, 3, "all", 4, 9]);
  assert.deepEqual(rangeOptions([]), [1, 2, 3, "all"]);
});

test("each range has a visible label", () => {
  assert.equal(hopLabel(1), "1");
  assert.equal(hopLabel("all"), "All");
  assert.equal(hopLabel(12), "12");
});

test("arrow keys, Home and End move between the options with wrap-around", () => {
  assert.equal(moveRadioIndex(0, 4, "ArrowRight"), 1);
  assert.equal(moveRadioIndex(0, 4, "ArrowDown"), 1);
  assert.equal(moveRadioIndex(3, 4, "ArrowRight"), 0, "wraps forward");
  assert.equal(moveRadioIndex(0, 4, "ArrowLeft"), 3, "wraps back");
  assert.equal(moveRadioIndex(2, 4, "ArrowUp"), 1);
  assert.equal(moveRadioIndex(2, 4, "Home"), 0);
  assert.equal(moveRadioIndex(1, 4, "End"), 3);
});

test("keys the range group does not use are left alone", () => {
  assert.equal(moveRadioIndex(1, 4, "Enter"), null);
  assert.equal(moveRadioIndex(1, 0, "ArrowRight"), null);
});

test("batches union by Node id and Edge id, keeping the first copy and the nearest-first order", () => {
  const first = {
    nodes: [{ node: { id: 1 }, hops: 0 }, { node: { id: 2 }, hops: 1 }],
    edges: [{ id: 10 }],
  };
  const second = {
    nodes: [{ node: { id: 2 }, hops: 1 }, { node: { id: 3 }, hops: 2 }],
    edges: [{ id: 10 }, { id: 11 }],
  };
  const merged = mergeBatches(first, second);
  assert.deepEqual(
    merged.nodes.map((n) => n.node.id),
    [1, 2, 3],
  );
  assert.deepEqual(
    merged.edges.map((e) => e.id),
    [10, 11],
  );
});
