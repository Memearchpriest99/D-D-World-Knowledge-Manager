import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { globToRegExp, selectE2eSpecs, type AffectedTable } from "./affected.ts";

const specsDir = fileURLToPath(new URL("..", import.meta.url));
const allSpecs = readdirSync(specsDir)
  .filter((name) => name.endsWith(".e2e.ts"))
  .sort();

const table: AffectedTable = {
  rules: [
    { paths: ["src/Nodes.tsx"], specs: ["card.e2e.ts", "empty.e2e.ts"] },
    { paths: ["src/Edges.tsx"], specs: ["edges.e2e.ts"] },
    { paths: ["crates/model-delivery/src/**"], specs: ["delivery.e2e.ts", "ai.e2e.ts"] },
  ],
};

test("a glob star stays inside one path segment", () => {
  assert.equal(globToRegExp("src/*.tsx").test("src/Nodes.tsx"), true);
  assert.equal(globToRegExp("src/*.tsx").test("src/deep/Nodes.tsx"), false);
});

test("a double star crosses folders, and matches the folder itself", () => {
  const schema = globToRegExp("crates/world-engine/src/**/*schema*");
  assert.equal(schema.test("crates/world-engine/src/db/schema.rs"), true);
  assert.equal(schema.test("crates/world-engine/src/schema.rs"), true);
  assert.equal(schema.test("crates/world-engine/src/lib.rs"), false);
  assert.equal(globToRegExp("crates/model-delivery/src/**").test("crates/model-delivery/src/plan.rs"), true);
});

test("a glob's dots are literal", () => {
  assert.equal(globToRegExp("src/Nodes.tsx").test("src/NodesXtsx"), false);
});

test("a changed path that a rule names selects that rule's specs in suite order", () => {
  const selection = selectE2eSpecs(["src/Nodes.tsx"], table, allSpecs);
  assert.equal(selection.runAll, false);
  assert.deepEqual(selection.files, ["card.e2e.ts", "empty.e2e.ts"]);
  assert.deepEqual(selection.reasons, [{ path: "src/Nodes.tsx", specs: ["card.e2e.ts", "empty.e2e.ts"] }]);
});

test("several changed paths select the union, once each", () => {
  const selection = selectE2eSpecs(["src/Edges.tsx", "src/Nodes.tsx"], table, allSpecs);
  assert.equal(selection.runAll, false);
  assert.deepEqual(selection.files, ["card.e2e.ts", "edges.e2e.ts", "empty.e2e.ts"]);
});

test("a changed path no rule names runs the whole suite and says why", () => {
  const selection = selectE2eSpecs(["src/Nodes.tsx", "src-tauri/src/main.rs"], table, allSpecs);
  assert.equal(selection.runAll, true);
  assert.deepEqual(selection.files, allSpecs);
  assert.deepEqual(selection.reasons[1], { path: "src-tauri/src/main.rs", specs: null });
});

test("no changed paths runs the whole suite", () => {
  const selection = selectE2eSpecs([], table, allSpecs);
  assert.equal(selection.runAll, true);
  assert.deepEqual(selection.files, allSpecs);
});

test("Windows-style separators and a leading ./ match the same rules", () => {
  const selection = selectE2eSpecs(["./src\\Edges.tsx"], table, allSpecs);
  assert.equal(selection.runAll, false);
  assert.deepEqual(selection.files, ["edges.e2e.ts"]);
});

test("the committed table names real specs and reaches every e2e file", () => {
  const data: AffectedTable = JSON.parse(readFileSync(new URL("../affected.json", import.meta.url), "utf8"));
  assert.ok(Array.isArray(data.rules) && data.rules.length > 0, "the table has rules");
  const named = new Set<string>();
  for (const [index, rule] of data.rules.entries()) {
    assert.ok(rule.paths.length > 0, `rule ${index} names at least one path`);
    assert.ok(rule.specs.length > 0, `rule ${index} names at least one spec`);
    for (const spec of rule.specs) {
      assert.ok(allSpecs.includes(spec), `rule ${index} names ${spec}, which is not a file in tests/e2e/`);
      named.add(spec);
    }
  }
  const unreachable = allSpecs.filter((spec) => !named.has(spec));
  assert.deepEqual(unreachable, [], "every e2e file is reachable from at least one rule");
});

test("every literal path in the committed table is a real file or folder", () => {
  const repo = fileURLToPath(new URL("../../..", import.meta.url));
  const data: AffectedTable = JSON.parse(readFileSync(new URL("../affected.json", import.meta.url), "utf8"));
  const missing = data.rules
    .flatMap((rule) => rule.paths)
    .filter((glob) => !/[*?]/.test(glob))
    .filter((path) => !existsSync(join(repo, path)));
  assert.deepEqual(missing, [], "each path a rule names exists in the repo");
});
