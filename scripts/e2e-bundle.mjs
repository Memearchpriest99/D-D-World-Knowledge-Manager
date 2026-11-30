#!/usr/bin/env node
// Gathers the failing end-to-end tests from the last run into test-results/e2e-failure-bundle/, with a
// REPORT.txt that names each failure, its assertion, its source file and how to rerun it.
// Usage: npm run e2e:bundle
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { buildReport } from "../tests/e2e/lib/bundle.ts";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const snapshots = path.join(root, "test-results", "e2e");
const bundle = path.join(root, "test-results", "e2e-failure-bundle");

rmSync(bundle, { recursive: true, force: true });
mkdirSync(bundle, { recursive: true });

const failures = [];
if (existsSync(snapshots)) {
  for (const folder of readdirSync(snapshots).sort()) {
    const record = path.join(snapshots, folder, "failure.json");
    if (!existsSync(record)) continue;
    failures.push(JSON.parse(readFileSync(record, "utf8")));
    cpSync(path.join(snapshots, folder), path.join(bundle, folder), { recursive: true });
  }
}

writeFileSync(
  path.join(bundle, "REPORT.txt"),
  buildReport({ generatedAt: new Date().toISOString(), failures }),
);
if (failures.length === 0 && !existsSync(snapshots)) {
  console.log("e2e:bundle: no snapshots yet; run npm run e2e first");
}
console.log(`e2e:bundle: ${failures.length} failing test(s); see ${path.join(bundle, "REPORT.txt")}`);
