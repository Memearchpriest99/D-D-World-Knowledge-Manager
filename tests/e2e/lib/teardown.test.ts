import { test } from "node:test";
import assert from "node:assert/strict";
import { teardownProblems } from "./teardown.ts";

const lines = ["[log] ready", "[pageerror] x is undefined", "[error] a logged error"];

test("a clean run has no problems", () => {
  assert.deepEqual(teardownProblems({ consoleLines: ["[error] logged only"], unexpectedExits: [] }, {}), []);
});

test("a page error and an unexpected exit are both problems", () => {
  const problems = teardownProblems({ consoleLines: lines, unexpectedExits: ["exit code 1"] }, {});
  assert.equal(problems.length, 2);
  assert.match(problems[0], /x is undefined/);
  assert.match(problems[1], /exit code 1/);
});

test("a test opts out of each kind on its own", () => {
  const seen = { consoleLines: lines, unexpectedExits: ["exit code 1"] };
  assert.equal(teardownProblems(seen, { pageErrors: true }).length, 1);
  assert.equal(teardownProblems(seen, { appExit: true }).length, 1);
  assert.deepEqual(teardownProblems(seen, { pageErrors: true, appExit: true }), []);
});
