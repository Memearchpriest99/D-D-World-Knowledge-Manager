#!/usr/bin/env node
// Builds what the end-to-end suite runs: the frontend with VITE_E2E=1 (which adds window.__e2e), the debug
// app that embeds it, and the seed tool. Output goes to the Cargo target directory (CARGO_TARGET_DIR when set).
// Usage: npm run e2e:build
import { spawnSync } from "node:child_process";
import { readFileSync, utimesSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const started = Date.now();

/** Top-left corner of the leftmost screen, or null when it cannot be read (the window then opens where Windows puts it). */
function leftmostScreenOrigin() {
  const script =
    "Add-Type -AssemblyName System.Windows.Forms; $s = [System.Windows.Forms.Screen]::AllScreens | Sort-Object { $_.Bounds.X } | Select-Object -First 1; \"$($s.Bounds.X),$($s.Bounds.Y)\"";
  const result = spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], { encoding: "utf8", windowsHide: true });
  const match = /^(-?\d+),(-?\d+)/.exec((result.stdout ?? "").trim());
  return match ? { x: Number(match[1]), y: Number(match[2]) } : null;
}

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
// TAURI_CONFIG is merged into tauri.conf.json at compile time: it gives the e2e window its debugging port.
const e2eConfigObject = JSON.parse(readFileSync(path.join(root, "scripts", "e2e-tauri-config.json"), "utf8"));
// The e2e window opens on the leftmost screen and without taking focus, so a test run never covers or interrupts
// the user's work. The position is read from the screens attached when the app is built.
const leftmost = leftmostScreenOrigin();
for (const window of e2eConfigObject.app.windows) {
  window.focus = false;
  if (leftmost) Object.assign(window, { x: leftmost.x + 40, y: leftmost.y + 40 });
}
const e2eConfig = JSON.stringify(e2eConfigObject);
run("debug app (custom-protocol, e2e frontend, debugging port)", "cargo", ["build", "-p", "dm-world-app", "--features", "tauri/custom-protocol"], { TAURI_CONFIG: e2eConfig });
// 3. The seed tool the suite runs before its tests.
run("seed tool", "cargo", ["build", "-p", "world-engine", "--example", "seed_world"]);

console.log(`e2e:build: done in ${Math.round((Date.now() - started) / 1000)} s (debug build, e2e frontend)`);
