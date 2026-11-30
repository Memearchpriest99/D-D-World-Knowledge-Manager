// Runs once before the suite: checks the app and seed tool are built, clears the last run's
// snapshots, and seeds each scenario again only when the seed tool is newer than its World file.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, statSync } from "node:fs";
import path from "node:path";
import { SCENARIOS } from "./scenarios";
import { APP_EXE, SEED_DIR, SEED_EXE, SNAPSHOT_DIR } from "./paths";
import { isStale } from "./lib/staleness";

function mtime(file: string): number | null {
  return existsSync(file) ? statSync(file).mtimeMs : null;
}

export default async function globalSetup(): Promise<void> {
  if (!existsSync(APP_EXE)) {
    throw new Error(`The app is not built: ${APP_EXE} is missing. Run npm run e2e:build.`);
  }
  if (!existsSync(SEED_EXE)) {
    throw new Error(`The seed tool is not built: ${SEED_EXE} is missing. Run npm run e2e:build.`);
  }
  rmSync(SNAPSHOT_DIR, { recursive: true, force: true });
  mkdirSync(SEED_DIR, { recursive: true });
  const seedTime = mtime(SEED_EXE) as number;
  for (const scenario of Object.keys(SCENARIOS)) {
    const out = path.join(SEED_DIR, `${scenario}.world`);
    if (!isStale(mtime(out), [seedTime])) continue;
    rmSync(out, { force: true });
    const result = spawnSync(SEED_EXE, [out, scenario], { encoding: "utf8" });
    if (result.status !== 0) {
      throw new Error(`Seeding ${scenario} failed: ${result.stderr}`);
    }
  }
}
