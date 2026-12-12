#!/usr/bin/env node
// Builds what the end-to-end suite runs: the frontend with VITE_E2E=1 (which adds window.__e2e), the debug
// app that embeds it, and the seed tool. Output goes to the Cargo target directory (CARGO_TARGET_DIR when set).
// Usage: npm run e2e:build
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, utimesSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const started = Date.now();

function run(label, command, args, env = {}) {
  console.log(`e2e:build: ${label}`);
  const result = spawnSync(command, args, { cwd: root, stdio: "inherit", shell: true, env: { ...process.env, ...env } });
  if (result.status !== 0) {
    console.error(`e2e:build: ${label} failed (exit ${result.status})`);
    process.exit(result.status ?? 1);
  }
}

// 1. The frontend with the probe. dist/ is overwritten: npm run build puts the production frontend back.
run("frontend with VITE_E2E=1", "npm", ["run", "build"], { VITE_E2E: "1" });
// 2. The app embeds dist/ at compile time, and cargo does not notice dist/ changing. Touching main.rs
//    forces the app crate to rebuild and embed the frontend that was just built.
const main = path.join(root, "src-tauri", "src", "main.rs");
const now = new Date();
utimesSync(main, now, now);
// TAURI_CONFIG is merged into tauri.conf.json at compile time: it gives the e2e window its debugging port, and browser
// arguments that stop WebView2 from slowing the window down. The window never takes focus, and npm run e2e opens it on
// a hidden desktop (scripts/lib/hidden-desktop.ps1), so a run is never seen on screen.
const e2eConfigObject = JSON.parse(readFileSync(path.join(root, "scripts", "e2e-tauri-config.json"), "utf8"));
for (const window of e2eConfigObject.app.windows) window.focus = false;
const e2eConfig = JSON.stringify(e2eConfigObject);
run("debug app (custom-protocol, e2e frontend, debugging port)", "cargo", ["build", "-p", "dm-world-app", "--features", "tauri/custom-protocol"], { TAURI_CONFIG: e2eConfig });
// 3. The seed tool the suite runs before its tests.
run("seed tool", "cargo", ["build", "-p", "world-engine", "--example", "seed_world"]);
// Cargo leaves the seed tool alone when nothing it uses changed, so it would stay older than the main.rs touched above
// and every `npm run e2e` would rebuild everything. Mark it as built now.
const seedExe = path.join(process.env.CARGO_TARGET_DIR ?? path.join(root, "target"), "debug", "examples", "seed_world.exe");
if (existsSync(seedExe)) utimesSync(seedExe, new Date(), new Date());

console.log(`e2e:build: done in ${Math.round((Date.now() - started) / 1000)} s (debug build, e2e frontend)`);
