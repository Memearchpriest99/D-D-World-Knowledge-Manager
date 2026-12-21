// Runs once before the suite: checks the app and seed tool are built, clears the last run's
// snapshots, and seeds each scenario again only when the seed tool is newer than its World file.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, statSync } from "node:fs";
import path from "node:path";
import { SCENARIOS } from "./scenarios";
import { APP_EXE, SEED_DIR, SEED_EXE, SNAPSHOT_DIR } from "./paths";
import { isStale } from "./lib/staleness";
import { startedThroughLauncher } from "./lib/launch";

function mtime(file: string): number | null {
  return existsSync(file) ? statSync(file).mtimeMs : null;
}

export default async function globalSetup(): Promise<void> {
  // e2e runs are never seen on screen: npm run e2e runs the suite on a hidden desktop (scripts/lib/hidden-desktop.ps1),
  // and a CI runner (CI set) runs it on its own desktop. A suite started some other way would open its app windows on
  // the user's screen, so it stops here.
  if (!startedThroughLauncher(process.platform, process.env)) {
    throw new Error("Run the e2e suite with npm run e2e, which keeps its windows off screen. To watch a run, set E2E_SHOW_WINDOW=1.");
  }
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
