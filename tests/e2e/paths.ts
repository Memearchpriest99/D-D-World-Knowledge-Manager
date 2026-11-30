// Where the harness finds the built app, the seed tool, and where it writes its files.
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
export const REPO = path.resolve(here, "..", "..");
export const TARGET_DIR = process.env.CARGO_TARGET_DIR || path.join(REPO, "target");
export const APP_EXE = path.join(TARGET_DIR, "debug", "dm-world-app.exe");
export const SEED_EXE = path.join(TARGET_DIR, "debug", "examples", "seed_world.exe");
export const SEED_DIR = path.join(TARGET_DIR, "e2e", "seeds");
export const RUN_DIR = path.join(TARGET_DIR, "e2e", "runs");
/** Failure snapshots: test-results/e2e/<test>/. Read by npm run e2e:bundle. */
export const SNAPSHOT_DIR = path.join(REPO, "test-results", "e2e");
