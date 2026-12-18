import { test } from "node:test";
import assert from "node:assert/strict";
import { launchPlan } from "./relaunch.ts";

test("a first launch starts from an empty run folder with a fresh World copy and a new log", () => {
  assert.deepEqual(launchPlan("first"), { wipeRunDir: true, copySeed: true, logFlag: "w" });
});

test("a relaunch keeps the run folder, the World file and the log, so the same data is read back", () => {
  assert.deepEqual(launchPlan("relaunch"), { wipeRunDir: false, copySeed: false, logFlag: "a" });
});
