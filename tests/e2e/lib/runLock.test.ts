import { test } from "node:test";
import assert from "node:assert/strict";
import { acquireRunLock } from "./runLock.ts";

test("only one holder of the run lock at a time, and it can be taken again after release", async () => {
  const name = `dm-world-e2e-test-${process.pid}`;
  const first = await acquireRunLock(name);
  assert.ok(first);
  assert.equal(await acquireRunLock(name), null);
  await first.release();
  const second = await acquireRunLock(name);
  assert.ok(second);
  await second.release();
});
