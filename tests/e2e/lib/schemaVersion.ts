// The World schema version the engine writes: `CURRENT_SCHEMA_VERSION` in crates/world-engine/src/lib.rs.
// The e2e suite reads it from the source, so raising the version edits no e2e file.
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const ENGINE_LIB = path.resolve(here, "..", "..", "..", "crates", "world-engine", "src", "lib.rs");

/** The number in `pub const CURRENT_SCHEMA_VERSION: u32 = N;` in the engine source. */
export function readCurrentSchemaVersion(source: string = readFileSync(ENGINE_LIB, "utf8")): number {
  const match = /pub const CURRENT_SCHEMA_VERSION: u32 = (\d+);/.exec(source);
  if (!match) throw new Error(`No CURRENT_SCHEMA_VERSION in ${ENGINE_LIB}`);
  return Number(match[1]);
}

export const CURRENT_SCHEMA_VERSION: number = readCurrentSchemaVersion();
