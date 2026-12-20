import assert from "node:assert/strict";
import { test } from "node:test";
import { CURRENT_SCHEMA_VERSION, readCurrentSchemaVersion } from "./schemaVersion.ts";

test("the schema version is read from the engine's CURRENT_SCHEMA_VERSION", () => {
  const version = 15;
  const source = `pub const CURRENT_SCHEMA_VERSION: u32 = ${version};\n`;
  assert.equal(readCurrentSchemaVersion(source), version);
});

test("a source without CURRENT_SCHEMA_VERSION is an error, not a guess", () => {
  const missing = /CURRENT_SCHEMA_VERSION/;
  const other = "pub const OTHER: u32 = 15;";
  assert.throws(() => readCurrentSchemaVersion(other), missing);
});

test("the version the suite uses is the engine's current one", () => {
  assert.ok(Number.isInteger(CURRENT_SCHEMA_VERSION));
  assert.ok(CURRENT_SCHEMA_VERSION > 0);
});
