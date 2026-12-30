// Runs once before the suite: checks the app and seed tool are built, clears the last run's
// snapshots, and seeds the scenarios again when the build stamp differs from the one the seeds were made from.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { SCENARIOS } from "./scenarios";
import { APP_EXE, SEED_DIR, SEED_EXE, SNAPSHOT_DIR } from "./paths";
import { requestedWindowSize, startedThroughLauncher } from "./lib/launch";

function textOf(file: string): string | null {
  return existsSync(file) ? readFileSync(file, "utf8") : null;
}

export default async function globalSetup(): Promise<void> {
  // e2e runs are never seen on screen: npm run e2e runs the suite on a hidden desktop (scripts/lib/hidden-desktop.ps1),
  // and a CI runner (CI set) runs it on its own desktop. A suite started some other way would open its app windows on
  // the user's screen, so it stops here.
  if (!startedThroughLauncher(process.platform, process.env)) {
    throw new Error("Run the e2e suite with npm run e2e, which keeps its windows off screen. To watch a run, set E2E_SHOW_WINDOW=1.");
  }
  const size = requestedWindowSize(process.env);
  if (size) console.log(`e2e: the page is ${size.width} x ${size.height} in every test (E2E_WINDOW)`);
  if (!existsSync(APP_EXE)) {
    throw new Error(`The app is not built: ${APP_EXE} is missing. Run npm run e2e:build.`);
  }
  if (!existsSync(SEED_EXE)) {
    throw new Error(`The seed tool is not built: ${SEED_EXE} is missing. Run npm run e2e:build.`);
  }
  rmSync(SNAPSHOT_DIR, { recursive: true, force: true });
  // The seed folder is shared between worktrees, so seeds are reused only for the build they were made by.
  const buildStamp = textOf(`${APP_EXE}.stamp.json`);
  const seedStampFile = path.join(SEED_DIR, "build.stamp.json");
  if (buildStamp === null || textOf(seedStampFile) !== buildStamp) rmSync(SEED_DIR, { recursive: true, force: true });
  mkdirSync(SEED_DIR, { recursive: true });
  for (const scenario of Object.keys(SCENARIOS)) {
    const out = path.join(SEED_DIR, `${scenario}.world`);
    if (existsSync(out)) continue;
    rmSync(out, { force: true });
    const result = spawnSync(SEED_EXE, [out, scenario], { encoding: "utf8" });
    if (result.status !== 0) {
      rmSync(out, { force: true });
      throw new Error(`Seeding ${scenario} failed: ${result.stderr}`);
    }
  }
  if (buildStamp !== null) writeFileSync(seedStampFile, buildStamp);
}
