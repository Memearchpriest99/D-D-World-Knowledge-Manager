import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { diffBase, globToRegExp, selectE2eSpecs, type AffectedTable } from "./affected.ts";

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

test("changes to docs and tickets only run no e2e file, and say so (ticket 12)", () => {
  const ignoring: AffectedTable = { ...table, ignore: ["docs/**", ".scratch/**", "**/*.md"] };
  const selection = selectE2eSpecs(["docs/agents/implementer.md", ".scratch/x/issues/01.md", "README.md"], ignoring, allSpecs);
  assert.equal(selection.runAll, false);
  assert.deepEqual(selection.files, []);
  assert.deepEqual(
    selection.reasons.map((reason) => reason.ignored),
    [true, true, true],
  );
});

test("an ignored path does not widen a selection, and an unnamed path still runs the whole suite", () => {
  const ignoring: AffectedTable = { ...table, ignore: ["docs/**"] };
  const picked = selectE2eSpecs(["docs/a.md", "src/Edges.tsx"], ignoring, allSpecs);
  assert.equal(picked.runAll, false);
  assert.deepEqual(picked.files, ["edges.e2e.ts"]);
  const unnamed = selectE2eSpecs(["docs/a.md", "src-tauri/src/main.rs"], ignoring, allSpecs);
  assert.equal(unnamed.runAll, true);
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

test("the committed table ignores docs, tickets and markdown", () => {
  const data: AffectedTable = JSON.parse(readFileSync(new URL("../affected.json", import.meta.url), "utf8"));
  const ignore = data.ignore ?? [];
  for (const path of ["docs/agents/implementer.md", ".scratch/process-retro/issues/12.md", "README.md"]) {
    const selection = selectE2eSpecs([path], data, allSpecs);
    assert.equal(selection.files.length, 0, `${path} runs no e2e file`);
    assert.ok(ignore.length > 0 && selection.reasons[0]?.ignored === true, `${path} is ignored`);
  }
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

const committed: AffectedTable = JSON.parse(readFileSync(new URL("../affected.json", import.meta.url), "utf8"));

test("the files everything runs through select the whole suite", () => {
  for (const path of ["crates/world-engine/src/lib.rs", "crates/world-engine/src/undo.rs", "src/App.tsx"]) {
    assert.equal(selectE2eSpecs([path], committed, allSpecs).runAll, true, path);
  }
});

test("the tree view runs the View as spec", () => {
  assert.ok(selectE2eSpecs(["src/TreeMode.tsx"], committed, allSpecs).files.includes("view-as.e2e.ts"));
});

test("the diff base is E2E_AFFECTED_BASE, else INTEGRATION, else main", () => {
  assert.equal(diffBase({ E2E_AFFECTED_BASE: "a", INTEGRATION: "b" }), "a");
  assert.equal(diffBase({ INTEGRATION: "b" }), "b");
  assert.equal(diffBase({}), "main");
});
