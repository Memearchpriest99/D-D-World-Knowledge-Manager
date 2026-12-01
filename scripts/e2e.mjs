#!/usr/bin/env node
// Runs the end-to-end suite against the real app. Builds the app first when it is missing or older than
// its sources, then runs Playwright with one worker. Extra arguments go to Playwright, e.g.
//   npm run e2e -- -g "Show more"
// Failures leave snapshots in test-results/e2e/; npm run e2e:bundle gathers them for an agent.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const target = process.env.CARGO_TARGET_DIR || path.join(root, "target");
const exe = path.join(target, "debug", "dm-world-app.exe");
const seedExe = path.join(target, "debug", "examples", "seed_world.exe");
const { isStale } = await import(pathToFileURL(path.join(root, "tests", "e2e", "lib", "staleness.ts")).href);
const started = Date.now();

// Inputs the app and the seed tool are built from.
const inputs = ["src", "src-tauri/src", "crates/world-engine/src", "crates/diagnostics/src", "crates/inference/src", "crates/embeddings/src", "crates/model-delivery/src", "data/ai", "data/onboarding", "crates/world-engine/examples", "index.html", "vite.config.ts", "src-tauri/tauri.conf.json", "scripts/e2e-tauri-config.json", "Cargo.lock"];

function newestMtime(entry) {
  const full = path.join(root, entry);
  if (!existsSync(full)) return 0;
  const stat = statSync(full);
  if (!stat.isDirectory()) return stat.mtimeMs;
  let newest = 0;
  for (const name of readdirSync(full)) newest = Math.max(newest, newestMtime(path.join(entry, name)));
  return newest;
}

function mtimeOf(file) {
  return existsSync(file) ? statSync(file).mtimeMs : null;
}

const inputTime = Math.max(...inputs.map(newestMtime));
const stale = isStale(mtimeOf(exe), [inputTime]) || isStale(mtimeOf(seedExe), [inputTime]);
if (stale) {
  console.log("e2e: the app is missing or older than its sources; building it first");
  // process.execPath, not "node" under a shell: the repo path contains spaces.
  const build = spawnSync(process.execPath, [path.join(root, "scripts", "e2e-build.mjs")], { cwd: root, stdio: "inherit" });
  if (build.status !== 0) process.exit(build.status ?? 1);
} else {
  console.log("e2e: the app is up to date; skipping the build");
}

const args = ["playwright", "test", "-c", "playwright.e2e.config.ts", ...process.argv.slice(2)];
const suite = spawnSync("npx", args, { cwd: root, stdio: "inherit", shell: true });
console.log(`e2e: finished in ${Math.round((Date.now() - started) / 1000)} s (exit ${suite.status})`);
process.exit(suite.status ?? 1);
