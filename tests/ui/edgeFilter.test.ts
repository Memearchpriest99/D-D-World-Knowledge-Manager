// Pins the default Edge filter (past hidden, rumors shown) and its query parameters.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_EDGE_FILTER, filterForWorld, filterParams, rememberFilter, setToggle } from "../../src/edgeFilter.ts";

test("the default filter hides past Edges and shows rumors", () => {
  assert.deepEqual(DEFAULT_EDGE_FILTER, { includePast: false, includeRumors: true });
});

test("the toggles map to the includePast and includeRumors query parameters", () => {
  assert.deepEqual(filterParams({ includePast: true, includeRumors: false }), { includePast: true, includeRumors: false });
  assert.deepEqual(filterParams(DEFAULT_EDGE_FILTER), { includePast: false, includeRumors: true });
});

test("changing one toggle keeps the other", () => {
  assert.deepEqual(setToggle(DEFAULT_EDGE_FILTER, "past", true), { includePast: true, includeRumors: true });
  assert.deepEqual(setToggle(DEFAULT_EDGE_FILTER, "rumors", false), { includePast: false, includeRumors: false });
});

test("each open World remembers its own filter, and an unseen World gets the default", () => {
  let memory = {};
  memory = rememberFilter(memory, "/a.world", { includePast: true, includeRumors: false });
  assert.deepEqual(filterForWorld(memory, "/a.world"), { includePast: true, includeRumors: false });
  assert.deepEqual(filterForWorld(memory, "/b.world"), DEFAULT_EDGE_FILTER);
  assert.deepEqual(memory, { "/a.world": { includePast: true, includeRumors: false } });
});
