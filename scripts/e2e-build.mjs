#!/usr/bin/env node
// Builds what the end-to-end suite runs: the frontend with VITE_E2E=1 (which adds window.__e2e), the debug
// app that embeds it, and the seed tool. Output goes to the Cargo target directory (CARGO_TARGET_DIR when set).
// Usage: npm run e2e:build
import { spawnSync } from "node:child_process";
import { readFileSync, rmSync, utimesSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const started = Date.now();
const { recordBuild, rustSources, sourceStamp } = await import(pathToFileURL(path.join(root, "tests", "e2e", "lib", "buildStamp.ts")).href);
const debugDir = path.join(process.env.CARGO_TARGET_DIR || path.join(root, "target"), "debug");
const exe = path.join(debugDir, "dm-world-app.exe");
const seedExe = path.join(debugDir, "examples", "seed_world.exe");
const stampFile = `${exe}.stamp.json`;

function run(label, command, args, env = {}) {
  console.log(`e2e:build: ${label}`);
  const result = spawnSync(command, args, { cwd: root, stdio: "inherit", shell: true, env: { ...process.env, ...env } });
  if (result.status !== 0) {
    console.error(`e2e:build: ${label} failed (exit ${result.status})`);
    process.exit(result.status ?? 1);
  }
}

// Taken before the build, so an edit made while it runs is rebuilt next time. A failed build leaves no stamp.
const source = sourceStamp(root);
rmSync(stampFile, { force: true });

// 1. The frontend with the probe. dist/ is overwritten: npm run build puts the production frontend back.
run("frontend with VITE_E2E=1", "npm", ["run", "build"], { VITE_E2E: "1" });
// 2. Touch every Rust source of this worktree. Cargo compares mtimes, so another worktree's newer artifacts in the
//    shared target folder would otherwise pass as fresh. It also does not notice dist/ changing: touching main.rs makes
//    the app crate embed the frontend that was just built.
const now = new Date();
for (const file of rustSources(root)) utimesSync(file, now, now);
// TAURI_CONFIG is merged into tauri.conf.json at compile time: it gives the e2e window its debugging port, and browser
// arguments that stop WebView2 from slowing the window down. The window never takes focus, and npm run e2e opens it on
// a hidden desktop (scripts/lib/hidden-desktop.ps1), so a run is never seen on screen.
const e2eConfigObject = JSON.parse(readFileSync(path.join(root, "scripts", "e2e-tauri-config.json"), "utf8"));
for (const window of e2eConfigObject.app.windows) window.focus = false;
const e2eConfig = JSON.stringify(e2eConfigObject);
run("debug app (custom-protocol, e2e frontend, debugging port)", "cargo", ["build", "-p", "dm-world-app", "--features", "tauri/custom-protocol"], { TAURI_CONFIG: e2eConfig });
// 3. The seed tool the suite runs before its tests.
run("seed tool", "cargo", ["build", "-p", "world-engine", "--example", "seed_world"]);
recordBuild(stampFile, source, [exe, seedExe]);

console.log(`e2e:build: done in ${Math.round((Date.now() - started) / 1000)} s (debug build, e2e frontend)`);
