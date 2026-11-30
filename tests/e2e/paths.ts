// Where the harness finds the built app, the seed tool, and where it writes its files.
import path from "node:path";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
export const REPO = path.resolve(here, "..", "..");
export const TARGET_DIR = process.env.CARGO_TARGET_DIR || path.join(REPO, "target");
export const APP_EXE = path.join(TARGET_DIR, "debug", "dm-world-app.exe");
export const SEED_EXE = path.join(TARGET_DIR, "debug", "examples", "seed_world.exe");
export const SEED_DIR = path.join(TARGET_DIR, "e2e", "seeds");
export const RUN_DIR = path.join(TARGET_DIR, "e2e", "runs");
/**
 * The e2e build bakes the WebView2 debugging port into the window config (scripts/e2e-tauri-config.json). The
 * WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS environment variable is not used: on the GitHub runner's WebView2 runtime the
 * app's own additional browser arguments win and the variable is ignored, so the port never opened.
 */
export const E2E_TAURI_CONFIG = path.join(REPO, "scripts", "e2e-tauri-config.json");
export const DEBUG_PORT: number = (() => {
  const config = JSON.parse(readFileSync(E2E_TAURI_CONFIG, "utf8"));
  const args: string = config.app.windows[0].additionalBrowserArgs;
  const match = /--remote-debugging-port=(\d+)/.exec(args);
  if (!match) throw new Error(`No --remote-debugging-port in ${E2E_TAURI_CONFIG}`);
  return Number(match[1]);
})();
/** Failure snapshots: test-results/e2e/<test>/. Read by npm run e2e:bundle. */
export const SNAPSHOT_DIR = path.join(REPO, "test-results", "e2e");
