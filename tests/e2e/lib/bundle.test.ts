import { test } from "node:test";
import assert from "node:assert/strict";
import { slugFor, escapeForGrep, buildReport, rerunCommand, FILE_NOTES, runFolderFor } from "./bundle.ts";

test("runFolderFor keeps run folders short, so Checkpoint paths stay under Windows MAX_PATH", () => {
  const long = "checkpoints e2e ts checkpoints closing the window with a change leaves a new checkpoint in the isolated data folder";
  const folder = runFolderFor(long);
  assert.ok(folder.length <= 49, folder);
  assert.equal(runFolderFor(long), folder);
  assert.notEqual(runFolderFor(long + " two"), folder);
});

test("slugFor makes a short, safe, stable folder name", () => {
  assert.equal(slugFor("graph.e2e.ts › Graph mode › labels: no overlap!"), "graph-e2e-ts-graph-mode-labels-no-overlap");
  assert.equal(slugFor("   "), "untitled");
  assert.ok(slugFor("x".repeat(300)).length <= 100);
});

test("escapeForGrep escapes regular expression characters in a test title", () => {
  assert.equal(escapeForGrep("Hop (1 to 3) [a+b]"), "Hop \\(1 to 3\\) \\[a\\+b\\]");
});

test("rerunCommand runs one test by its title", () => {
  assert.equal(rerunCommand("Graph mode > labels"), 'npm run e2e -- -g "Graph mode > labels"');
});

test("buildReport lists each failing test, its assertion, its source and its snapshot folder", () => {
  const report = buildReport({
    generatedAt: "2026-11-30T10:00:00.000Z",
    failures: [
      {
        title: "Graph mode > labels stay inside the canvas",
        path: "graph.e2e.ts > Graph mode > labels stay inside the canvas",
        file: "tests/e2e/graph.e2e.ts:12",
        source: "src/EgoGraph.tsx",
        messages: ["Expected no label problems\n  e1 overlaps Node 1"],
        slug: "graph-mode-labels-stay-inside-the-canvas",
        scenario: "graph",
        files: ["full-page.png", "geometry.json"],
      },
    ],
  });
  assert.match(report, /^E2E failure bundle/m);
  assert.match(report, /Failing tests: 1/);
  assert.match(report, /1\. Graph mode > labels stay inside the canvas/);
  assert.match(report, /File: tests\/e2e\/graph\.e2e\.ts:12/);
  assert.match(report, /Source: src\/EgoGraph\.tsx/);
  assert.match(report, /e1 overlaps Node 1/);
  assert.match(report, /Snapshot: graph-mode-labels-stay-inside-the-canvas\//);
  assert.match(report, /full-page\.png/);
  assert.match(report, /npm run e2e -- -g "Graph mode > labels stay inside the canvas"/);
});

test("buildReport says so when nothing failed", () => {
  const report = buildReport({ generatedAt: "t", failures: [] });
  assert.match(report, /Failing tests: 0/);
  assert.match(report, /No failing tests/);
});

test("FILE_NOTES describes every snapshot file the harness writes", () => {
  for (const name of ["full-page.png", "canvas.png", "page.html", "console.txt", "app.log", "geometry.json", "trace.zip", "failure.json"]) {
    assert.ok(FILE_NOTES[name], name);
  }
});
