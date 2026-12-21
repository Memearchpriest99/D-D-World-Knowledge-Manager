#!/usr/bin/env node
// Runs the end-to-end suite against the real app. Builds the app first when it is missing or older than
// its sources, then runs Playwright with one worker. Extra arguments go to Playwright, e.g.
//   npm run e2e -- -g "Show more"
// Failures leave snapshots in test-results/e2e/; npm run e2e:bundle gathers them for an agent.
//   npm run e2e -- --affected            runs only the files the changed paths need (tests/e2e/affected.json)
//   npm run e2e -- --affected --dry-run  prints that choice and stops; nothing is built or started
// The changes are those since the merge base with the base branch: E2E_AFFECTED_BASE, else $INTEGRATION, else the
// current branch's upstream, else main. Plus uncommitted and new files. A change of only ignored paths (docs,
// tickets, markdown: tests/e2e/affected.json "ignore") runs nothing and says so.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import net from "node:net";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const target = process.env.CARGO_TARGET_DIR || path.join(root, "target");
const exe = path.join(target, "debug", "dm-world-app.exe");
const seedExe = path.join(target, "debug", "examples", "seed_world.exe");
const { isStale } = await import(pathToFileURL(path.join(root, "tests", "e2e", "lib", "staleness.ts")).href);
const { runsOnHiddenDesktop } = await import(pathToFileURL(path.join(root, "tests", "e2e", "lib", "launch.ts")).href);
const started = Date.now();

const affectedMode = process.argv.includes("--affected");
const dryRun = process.argv.includes("--dry-run");
const passThrough = process.argv.slice(2).filter((arg) => arg !== "--affected" && arg !== "--dry-run");
if (dryRun && !affectedMode) {
  console.error("e2e: --dry-run only applies with --affected");
  process.exit(2);
}

/** The repo paths changed since the merge base, including uncommitted and untracked files. */
function changedPaths(base) {
  const git = (args) => spawnSync("git", args, { cwd: root, encoding: "utf8" });
  const mergeBase = git(["merge-base", "HEAD", base]);
  if (mergeBase.status !== 0) {
    console.error(`e2e: --affected cannot find the merge base of HEAD and ${base} (set E2E_AFFECTED_BASE): ${mergeBase.stderr.trim()}`);
    process.exit(2);
  }
  const diff = git(["diff", "--name-only", mergeBase.stdout.trim()]);
  const untracked = git(["ls-files", "--others", "--exclude-standard"]);
  return [...diff.stdout.split("\n"), ...untracked.stdout.split("\n")].map((line) => line.trim()).filter(Boolean);
}

/** The current branch's upstream branch, or null when it has none. */
function upstreamBranch() {
  const upstream = spawnSync("git", ["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"], { cwd: root, encoding: "utf8" });
  return upstream.status === 0 ? upstream.stdout.trim() || null : null;
}

/** True when something already listens on the app's fixed debugging port: another e2e run, or an app left open. */
function debugPortBusy(port) {
  return new Promise((resolve) => {
    const socket = net.connect({ host: "127.0.0.1", port });
    socket.setTimeout(1000);
    socket.once("connect", () => (socket.destroy(), resolve(true)));
    socket.once("timeout", () => (socket.destroy(), resolve(false)));
    socket.once("error", () => resolve(false));
  });
}

/** The spec files --affected runs, as paths for Playwright. An empty list means the whole suite. */
let affectedFiles = [];
if (affectedMode) {
  const testsDir = path.join(root, "tests", "e2e");
  const { selectE2eSpecs } = await import(pathToFileURL(path.join(testsDir, "lib", "affected.ts")).href);
  const { DEBUG_PORT } = await import(pathToFileURL(path.join(testsDir, "paths.ts")).href);
  const table = JSON.parse(readFileSync(path.join(testsDir, "affected.json"), "utf8"));
  const allSpecs = readdirSync(testsDir).filter((name) => name.endsWith(".e2e.ts")).sort();
  const base = process.env.E2E_AFFECTED_BASE || process.env.INTEGRATION || upstreamBranch() || "main";
  const selection = selectE2eSpecs(changedPaths(base), table, allSpecs);
  const unnamed = selection.reasons.filter((reason) => reason.specs === null).map((reason) => reason.path);
  for (const reason of selection.reasons.filter((reason) => reason.specs !== null && !reason.ignored)) {
    console.log(`e2e: ${reason.path} -> ${reason.specs.join(", ")}`);
  }
  const ignoredPaths = selection.reasons.filter((reason) => reason.ignored).map((reason) => reason.path);
  if (ignoredPaths.length > 0) {
    console.log(`e2e: ${ignoredPaths.length} changed path(s) need no e2e file (docs, tickets, markdown): ${ignoredPaths.slice(0, 5).join(", ")}${ignoredPaths.length > 5 ? ", ..." : ""}`);
  }
  if (unnamed.length > 0) {
    const shown = unnamed.slice(0, 5).join(", ");
    console.log(`e2e: ${unnamed.length} changed path(s) no rule names, so the whole suite runs: ${shown}${unnamed.length > 5 ? ", ..." : ""}`);
  }
  if (selection.runAll) {
    console.log(`e2e: running the whole suite (${allSpecs.length} files)`);
  } else if (selection.files.length === 0) {
    // Nothing a spec exercises changed: say so and run nothing. Never falls through to the whole suite.
    console.log("e2e: no changed path needs an e2e file, so nothing runs");
    process.exit(0);
  } else {
    console.log(`e2e: running ${selection.files.length} of ${allSpecs.length} files: ${selection.files.join(", ")}`);
    affectedFiles = selection.files.map((file) => `tests/e2e/${file}`);
  }
  if (dryRun) process.exit(0);
  if (await debugPortBusy(DEBUG_PORT)) {
    console.error(`e2e: port ${DEBUG_PORT} is in use, so another e2e run or an open app holds it. Not starting. Wait for it to finish, then rerun.`);
    process.exit(1);
  }
}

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

const args = ["playwright", "test", "-c", "playwright.e2e.config.ts", ...affectedFiles, ...passThrough];
/** Quotes one argument for cmd.exe, so a `-g "two words"` filter stays one argument. */
const quote = (arg) => (/^[\w./:=@-]+$/.test(arg) ? arg : `"${arg.replace(/"/g, '\\"')}"`);
let suite;
if (runsOnHiddenDesktop(process.platform, process.env)) {
  // The suite runs on a separate desktop that is never displayed: the app windows the tests open are never seen,
  // never in the taskbar and never take focus. E2E_SHOW_WINDOW=1 runs it on the user's desktop to watch it.
  // On a CI runner (CI set) the suite runs on the runner's own desktop; see tests/e2e/lib/launch.ts.
  const commandLine = `cmd.exe /d /s /c "npx ${args.map(quote).join(" ")}"`;
  const launcher = path.join(root, "scripts", "lib", "hidden-desktop.ps1");
  suite = spawnSync(
    "powershell.exe",
    ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", launcher, "-CommandLine", commandLine, "-Cwd", root],
    { cwd: root, stdio: "inherit", windowsHide: true, env: { ...process.env, E2E_HIDDEN_DESKTOP: "1" } },
  );
} else {
  suite = spawnSync("npx", args.map(quote), { cwd: root, stdio: "inherit", shell: true });
}
// Trim build artifacts nobody has used for two weeks, so the target folder cannot grow without bound. It is
// never fatal: a missing cargo-sweep (cargo install cargo-sweep) or a failed sweep only prints a note.
const sweep = spawnSync("cargo", ["sweep", "--time", "14"], { cwd: root, stdio: "inherit", shell: true });
if (sweep.status !== 0) console.log("e2e: cargo sweep skipped (install it with: cargo install cargo-sweep)");

console.log(`e2e: finished in ${Math.round((Date.now() - started) / 1000)} s (exit ${suite.status})`);
process.exit(suite.status ?? 1);
