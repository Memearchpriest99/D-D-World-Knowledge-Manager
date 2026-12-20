// Guard: no test or UI file hard-codes the World schema version. Raising CURRENT_SCHEMA_VERSION
// (crates/world-engine/src/lib.rs) must not need edits to tests, only the new migration test.
// This is the UI half; crates/world-engine/tests/schema_guard.rs applies the same rules in Rust.
//
// A line may name an old version on purpose (a frozen World, a Checkpoint copy taken before an upgrade)
// when it carries the marker `schema-guard: frozen`, or when the file is named `schema_vN.rs`.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const MARKER = "schema-guard: frozen";
/** The files this file is, which quote the forms they look for. */
const SELF_NAMES = ["schemaGuard.test.ts", "schema_guard.rs"];
const EXTENSIONS = [".rs", ".ts", ".tsx", ".mjs"];

/**
 * The 1-based lines of `text` that hard-code a schema number. Three forms count: "schema 14" in prose, and a
 * schema read (`schema_version` or `schemaVersion`) that expects a literal, on its line or on the next line
 * when the call continues there. Mirrors `find_hard_coded_schema` in crates/world-engine/tests/schema_guard.rs.
 */
export function findHardCodedSchema(fileName: string, text: string): number[] {
  if (/^schema_v\d+\.rs$/.test(fileName)) return [];
  const lines = text.split(/\r?\n/);
  const found: number[] = [];
  lines.forEach((line, i) => {
    if (line.includes(MARKER)) return;
    if (/schema \d/i.test(line)) {
      found.push(i + 1);
      return;
    }
    const literal = schemaReadLiteral(lines, i);
    if (literal !== null) found.push(literal + 1);
  });
  return found;
}

/** The 0-based index of the line holding a literal expected from a schema read at line `i`, if any. */
function schemaReadLiteral(lines: string[], i: number): number | null {
  const line = lines[i];
  if (!/schema_?version/i.test(line)) return null;
  if (hasLiteral(line)) return i;
  const next = lines[i + 1];
  if (next !== undefined && /[,(=]\s*$/.test(line) && !next.includes(MARKER) && hasLiteral(next)) return i + 1;
  return null;
}

function hasLiteral(line: string): boolean {
  return /(["'])\d+\1/.test(line) || /(?:,|=|toBe\(|toEqual\()\s*\d+(?![A-Za-z0-9_])/.test(line);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(here, "..", "..");

function collectSources(dir: string, out: string[]): void {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (!["node_modules", "target", "dist"].includes(entry.name)) collectSources(full, out);
    } else if (EXTENSIONS.some((ext) => entry.name.endsWith(ext)) && !SELF_NAMES.includes(entry.name)) {
      out.push(full);
    }
  }
}

test("the detector flags a schema number in prose or in an expectation", () => {
  assert.deepEqual(findHardCodedSchema("e2e.ts", 'toContainText("upgrading it to schema 14")'), [1]);
  assert.deepEqual(findHardCodedSchema("e2e.ts", 'expect(schemaVersion(app.worldPath)).toBe("14");'), [1]);
  assert.deepEqual(findHardCodedSchema("x.rs", "assert_eq!(info.schema_version, 14);"), [1]);
});

test("the detector flags a literal on the line after a schema read that continues", () => {
  const text = 'assert_eq!(\n    support::meta(&copy, "schema_version"),\n    "7",\n);';
  assert.deepEqual(findHardCodedSchema("x.rs", text), [3]);
});

test("the detector passes the constant and unrelated numbers", () => {
  assert.deepEqual(findHardCodedSchema("x.rs", "assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);"), []);
  assert.deepEqual(findHardCodedSchema("x.rs", "let info = open(&p);\nassert_eq!(list.len(), 1);"), []);
});

test("the detector lets a frozen line or a frozen file name an old version", () => {
  assert.deepEqual(
    findHardCodedSchema("x.rs", `    support::meta(&copy, "schema_version"), // ${MARKER}\n    "7",`),
    [],
  );
  assert.deepEqual(findHardCodedSchema("schema_v7.rs", 'assert_eq!(x, "schema 7");'), []);
});

test("no test or UI file hard-codes the schema version", () => {
  const files: string[] = [];
  collectSources(path.join(REPO, "tests"), files);
  collectSources(path.join(REPO, "src"), files);
  files.sort();

  const failures: string[] = [];
  for (const file of files) {
    const text = readFileSync(file, "utf8");
    const relative = path.relative(REPO, file).split(path.sep).join("/");
    for (const line of findHardCodedSchema(path.basename(file), text)) {
      failures.push(`${relative}:${line}`);
    }
  }
  assert.deepEqual(
    failures,
    [],
    "hard-coded schema numbers; use CURRENT_SCHEMA_VERSION instead (the engine's pub const; the e2e suite " +
      "reads it with tests/e2e/lib/schemaVersion.ts), or mark a frozen World with `schema-guard: frozen`",
  );
});
