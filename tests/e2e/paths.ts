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
/**
 * The e2e build bakes --remote-debugging-port=0 into the window config (scripts/e2e-tauri-config.json): each app picks a
 * free port and writes it to this file in its WebView2 profile. A fixed port failed: a killed app's browser process can
 * hold it for half a minute. The WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS environment variable is not used: on the GitHub
 * runner's WebView2 runtime the app's own additional browser arguments win and the variable is ignored.
 */
export const portFile = (webviewDir: string): string => path.join(webviewDir, "EBWebView", "DevToolsActivePort");
/** Failure snapshots: test-results/e2e/<test>/. Read by npm run e2e:bundle. */
export const SNAPSHOT_DIR = path.join(REPO, "test-results", "e2e");
