// Pins flush ordering: flushers run in order, a failing one does not block the rest, and flushThen waits.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createFlushRegistry, flushThen } from "../../src/flush.ts";

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

test("flushAll runs the registered flushers in registration order, waiting for each", async () => {
  const log: string[] = [];
  const registry = createFlushRegistry();
  registry.register(async () => {
    log.push("a:start");
    await sleep(20);
    log.push("a:end");
  });
  registry.register(async () => {
    log.push("b:start");
    log.push("b:end");
  });
  await registry.flushAll();
  assert.deepEqual(log, ["a:start", "a:end", "b:start", "b:end"]);
});

test("a flusher whose registration was removed is not called", async () => {
  const log: string[] = [];
  const registry = createFlushRegistry();
  const unregister = registry.register(() => {
    log.push("card");
  });
  unregister();
  await registry.flushAll();
  assert.deepEqual(log, []);
});

test("a flusher that throws does not stop the others, and flushAll still resolves", async () => {
  const log: string[] = [];
  const registry = createFlushRegistry();
  registry.register(() => {
    throw new Error("save failed");
  });
  registry.register(() => {
    log.push("second");
  });
  const errors = await registry.flushAll();
  assert.deepEqual(log, ["second"]);
  assert.equal(errors.length, 1);
});

test("flushThen runs the action only after every pending flush has finished", async () => {
  const log: string[] = [];
  const registry = createFlushRegistry();
  registry.register(async () => {
    log.push("flush:start");
    await sleep(20);
    log.push("flush:end");
  });
  const result = await flushThen(registry, async () => {
    log.push("undo");
    return 7;
  });
  assert.deepEqual(log, ["flush:start", "flush:end", "undo"]);
  assert.equal(result, 7);
});
