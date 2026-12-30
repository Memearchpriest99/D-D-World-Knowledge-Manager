// Launches the real app for one test and connects Playwright to its WebView2 over the DevTools
// Protocol. Each test gets its own data folder (DM_WORLD_DATA_DIR) with a copy of a seeded World, so
// no test reads or writes a person's real data. On failure it saves a snapshot to test-results/e2e/.
//
// Relaunch: session.relaunch() closes the app window as the X button does, waits for the process to exit, then starts a
// new app process on the same data folder, World file and WebView2 profile, as a person quitting and opening the app
// would. Nothing in memory survives it, so a test that reads something back after a relaunch proves it was saved in
// the World file or the data folder. It runs inside the same test, so it is still one app at a time on the debugging
// port, and npm run e2e still runs it on the hidden desktop (the child process inherits that desktop).
import { test as base, chromium, expect, type Browser, type BrowserContext, type Page, type TestInfo } from "@playwright/test";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { createServer } from "node:net";
import { createServer as createHttpServer } from "node:http";
import { appendFileSync, copyFileSync, createWriteStream, mkdirSync, rmSync, writeFileSync, type WriteStream } from "node:fs";
import path from "node:path";
import { SCENARIOS, type Scenario } from "./scenarios";
import { APP_EXE, DEBUG_PORT, REPO, RUN_DIR, SEED_DIR, SNAPSHOT_DIR } from "./paths";
import { runFolderFor, slugFor, type FailureRecord } from "./lib/bundle";
import { requestedWindowSize } from "./lib/launch";
import { stopLeftover } from "./lib/leftover";
import { launchPlan, type LaunchKind } from "./lib/relaunch";
import { teardownProblems, type Allowed } from "./lib/teardown";

export interface AppSession {
  page: Page;
  scenario: Scenario;
  worldName: string;
  /** The copy of the seeded World the app opens (inside this test's data folder). */
  worldPath: string;
  /** The data folder the app runs with (DM_WORLD_DATA_DIR). Checkpoints live in dataDir/checkpoints. */
  dataDir: string;
  /** Closes the window as the X button does (WM_CLOSE). Resolves true when the app has exited. */
  closeWindow(timeoutMs?: number): Promise<boolean>;
  /** Quits the app as a person would (closes its window and waits for the process to exit), then starts a new app
   * process on the same data folder and World file, and points `page` at its window. Settings and Checkpoints saved
   * by the first process are read back by the second. Throws if the first process does not exit in time. */
  relaunch(): Promise<void>;
  /** Console messages and uncaught page errors seen so far, across relaunches. */
  consoleLines: string[];
  /** By default a test fails on an uncaught page error, and when the app exits without the test closing it. A test
   * that expects one of them says so. */
  allowPageErrors(): void;
  allowAppExit(): void;
}

interface Run {
  session: AppSession;
  context: BrowserContext;
  child: ChildProcess;
  log: WriteStream;
  runDir: string;
  logPath: string;
  fakeAiPath: string;
  tracing: boolean;
  allowed: Allowed;
  unexpectedExits: string[];
  /** Processes the test closed itself, so their exit is expected. */
  closed: Set<ChildProcess>;
}

/** Records an app process that is gone before anything here asked it to stop. */
function noteExit(run: Run): void {
  if (!exited(run.child) || run.closed.has(run.child)) return;
  const note = `exit code ${run.child.exitCode ?? run.child.signalCode}, log: ${run.logPath}`;
  if (!run.unexpectedExits.includes(note)) run.unexpectedExits.push(note);
}

/** A free local port: the given one when it is free (otherwise another, so the caller can tell), or any free one. */
function freePort(preferred = 0): Promise<number> {
  return new Promise((resolve, reject) => {
    const server = createServer();
    server.on("error", () => (preferred ? freePort(0).then(resolve, reject) : reject(new Error("no free port"))));
    server.listen(preferred, "127.0.0.1", () => {
      const address = server.address();
      const port = typeof address === "object" && address ? address.port : 0;
      server.close(() => resolve(port));
    });
  });
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function exited(child: ChildProcess): boolean {
  return child.exitCode !== null || child.signalCode !== null;
}

async function waitForExit(child: ChildProcess, timeoutMs: number): Promise<boolean> {
  const deadline = Date.now() + timeoutMs;
  while (!exited(child) && Date.now() < deadline) await sleep(100);
  return exited(child);
}

async function waitForDebugPort(port: number, child: ChildProcess, logPath: string): Promise<void> {
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    if (exited(child)) {
      throw new Error(`The app exited (code ${child.exitCode}) before its debugging port answered. Log: ${logPath}`);
    }
    try {
      const response = await fetch(`http://127.0.0.1:${port}/json/version`);
      if (response.ok) return;
    } catch {
      // Not listening yet.
    }
    await sleep(250);
  }
  throw new Error(`The app's debugging port ${port} did not answer within 30 seconds. Log: ${logPath}`);
}

async function firstAppPage(browser: Browser): Promise<Page> {
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    for (const context of browser.contexts()) {
      const page = context.pages().find((p) => p.url() !== "about:blank");
      if (page) return page;
    }
    await sleep(200);
  }
  throw new Error("No app page appeared on the debugging port within 30 seconds.");
}

function stripAnsi(text: string): string {
  return text.replace(/\x1b\[[0-9;]*m/g, "");
}

/** The path every model download URL starts with in e2e runs. */
const MODEL_PATH = "e2e-models";

/** Where the e2e app downloads model files from: a local server that answers 404 to everything and records
 * what was asked, so no test ever reaches the real release (data/ai/model-assets.json baseUrl). One per
 * worker process, started on first use. */
const modelServer = (() => {
  const requests: string[] = [];
  let started: Promise<string> | null = null;
  return {
    requests,
    baseUrl(): Promise<string> {
      started ??= new Promise((resolve, reject) => {
        const server = createHttpServer((req, res) => {
          requests.push(req.url ?? "");
          res.statusCode = 404;
          res.end();
        });
        server.on("error", reject);
        server.listen(0, "127.0.0.1", () => {
          const address = server.address();
          const port = typeof address === "object" && address ? address.port : 0;
          server.unref();
          resolve(`http://127.0.0.1:${port}/${MODEL_PATH}`);
        });
      });
      return started;
    },
  };
})();

/** The request paths the e2e model server has seen in this worker, oldest first. */
export function modelDownloadRequests(): string[] {
  return [...modelServer.requests];
}

/** The fake AI backend the e2e app runs (crates/inference fake.rs): its GPUs and how it behaves. */
export interface FakeAi {
  devices: { name: string; totalMib: number; freeMib: number; integrated?: boolean }[];
  reply?: string;
  replyDelayMs?: number;
  /** Loads that crash before one works. */
  loadCrashes?: number;
  /** How long each embedding takes, so a backfill can be watched. */
  embedDelayMs?: number;
  /** Loads that report a missing model file before one works. */
  missingLoads?: number;
  /** A second backend id (such as `vulkan`) beside the primary `cuda` one. It is missing until a download writes
   * its engine, and a download writes placeholder files instead of fetching (ticket 35). */
  secondBackend?: string;
  /** Canned replies by request kind. */
  replies?: Record<string, string>;
  /** The lore assistant's weak-retrieval threshold, read by the e2e app (src-tauri lore.rs) to suit the fake's
   * word-overlap scores. */
  assistantMinScore?: number;
}

/** One discrete GPU with room for the largest tier: AI is on and no notice shows. */
export const DEFAULT_FAKE_AI: FakeAi = {
  devices: [{ name: "Fake Discrete GPU", totalMib: 8192, freeMib: 7600 }],
};

/** Starts one app process on the debugging port and connects Playwright to its window. Used by the first launch and
 * by every relaunch, so both get the same port guard, environment and console capture. */
async function startApp(
  kind: LaunchKind,
  dataDir: string,
  fakeAiPath: string,
  runDir: string,
  logPath: string,
  consoleLines: string[],
) {
  // The port is baked into the app at build time, so it must be free: a previous app still shutting down, or another
  // program on this port, would answer instead of this run's app.
  const port = DEBUG_PORT;
  // The previous app can still be releasing the port for a moment, so wait before calling it taken. After 2 seconds
  // its browser process is stopped, when that is what holds the port.
  for (let waited = 0; waited < 15_000 && (await freePort(port)) !== port; waited += 250) {
    if (waited % 4_000 === 2_000) {
      const stopped = stopLeftover(port);
      if (stopped) console.log(`[harness] ${stopped}`);
    }
    await sleep(250);
  }
  if ((await freePort(port)) !== port) {
    throw new Error(`Port ${port} is in use; the e2e app needs it for its debugging port. Close the program using it.`);
  }
  const log = createWriteStream(logPath, { flags: launchPlan(kind).logFlag });
  const child = spawn(APP_EXE, [], {
    env: {
      ...process.env,
      DM_WORLD_DATA_DIR: dataDir,
      DM_WORLD_FAKE_AI: fakeAiPath,
      // Overrides the release baseUrl the build carries (crates/model-delivery BASE_URL_ENV).
      DM_WORLD_MODEL_BASE_URL: await modelServer.baseUrl(),
      WEBVIEW2_USER_DATA_FOLDER: path.join(runDir, "webview"),
    },
    stdio: ["ignore", "pipe", "pipe"],
    windowsHide: true,
  });
  child.stdout?.pipe(log, { end: false });
  child.stderr?.pipe(log, { end: false });

  let page: Page;
  let context: BrowserContext;
  let tracing = false;
  try {
    await waitForDebugPort(port, child, logPath);
    const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 30_000 });
    page = await firstAppPage(browser);
    // Lays the page out at that size inside the app's window, which stays where and as large as it is.
    const size = requestedWindowSize(process.env);
    if (size) await page.setViewportSize(size);
    context = page.context();
    page.on("console", (m) => consoleLines.push(`[${m.type()}] ${m.text()}`));
    page.on("pageerror", (e) => consoleLines.push(`[pageerror] ${e.message}`));
    await context.tracing.start({ screenshots: true, snapshots: true }).then(
      () => (tracing = true),
      () => undefined,
    );
    await page.waitForSelector("main.start, .world", { timeout: 30_000 });
  } catch (error) {
    if (!exited(child)) spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { windowsHide: true });
    throw error;
  }
  return { child, log, page, context, tracing };
}

/** Closes the window of an app process as the X button does, and waits up to timeoutMs for it to exit. */
async function closeApp(child: ChildProcess, timeoutMs: number): Promise<boolean> {
  if (exited(child)) return true;
  const script = `$p = Get-Process -Id ${child.pid} -ErrorAction SilentlyContinue; if ($p) { [void]$p.CloseMainWindow() }`;
  spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], {
    windowsHide: true,
    timeout: 20_000,
  });
  return waitForExit(child, timeoutMs);
}

/** Quits the running app and starts a new process on the same data (see AppSession.relaunch). */
async function relaunch(run: Run): Promise<void> {
  noteExit(run);
  run.closed.add(run.child);
  if (!(await closeApp(run.child, 20_000))) {
    throw new Error(`The app did not exit within 20 seconds of its window closing, so it was not relaunched. Log: ${run.logPath}`);
  }
  // Let the old process's output reach the log before the new process appends to it.
  await new Promise<void>((resolve) => run.log.end(resolve));
  appendFileSync(run.logPath, "\n[harness] app stopped for a relaunch\n");
  // The old window's trace cannot be saved any more; stop it so its recording is not left running.
  if (run.tracing) await Promise.race([run.context.tracing.stop().catch(() => undefined), sleep(5_000)]);
  const { child, log, page, context, tracing } = await startApp(
    "relaunch",
    run.session.dataDir,
    run.fakeAiPath,
    run.runDir,
    run.logPath,
    run.session.consoleLines,
  );
  Object.assign(run, { child, log, context, tracing });
  run.session.page = page;
}

async function launch(scenario: Scenario, testInfo: TestInfo, previousRunCrashed: boolean, fakeAi: FakeAi): Promise<Run> {
  const plan = launchPlan("first");
  const runDir = path.join(RUN_DIR, runFolderFor(testInfo.titlePath.filter(Boolean).join(" ")));
  // A repeat reuses the folder of the one before it. The app's WebView2 processes can still hold files in it for a moment
  // after the app is stopped, so the wipe retries those lock errors (EPERM, ENOTEMPTY, EBUSY) for up to about 5 seconds.
  if (plan.wipeRunDir) rmSync(runDir, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
  const dataDir = path.join(runDir, "data");
  const worldsDir = path.join(dataDir, "worlds");
  mkdirSync(worldsDir, { recursive: true });
  const worldName = SCENARIOS[scenario].worldName;
  const worldPath = path.join(worldsDir, `${scenario}.world`);
  if (plan.copySeed) copyFileSync(path.join(SEED_DIR, `${scenario}.world`), worldPath);
  writeFileSync(
    path.join(dataDir, "recent-worlds.json"),
    JSON.stringify([{ path: worldPath, name: worldName }], null, 2),
  );

  // A run that never ended cleanly leaves this marker in the log folder (crates/diagnostics session.rs).
  if (previousRunCrashed) {
    mkdirSync(path.join(dataDir, "logs"), { recursive: true });
    writeFileSync(path.join(dataDir, "logs", "running.marker"), "pid 1 since an earlier run\n");
  }

  // The e2e app never touches a real GPU: debug builds run the fake AI backend this file describes.
  const fakeAiPath = path.join(dataDir, "fake-ai.json");
  writeFileSync(fakeAiPath, JSON.stringify(fakeAi, null, 2));

  const logPath = path.join(runDir, "app.log");
  const consoleLines: string[] = [];
  const attached = await startApp("first", dataDir, fakeAiPath, runDir, logPath, consoleLines);

  const session: AppSession = {
    page: attached.page,
    scenario,
    worldName,
    worldPath,
    dataDir,
    closeWindow: (timeoutMs = 20_000) => {
      noteExit(run);
      run.closed.add(run.child);
      return closeApp(run.child, timeoutMs);
    },
    relaunch: () => relaunch(run),
    consoleLines,
    allowPageErrors: () => void (run.allowed.pageErrors = true),
    allowAppExit: () => void (run.allowed.appExit = true),
  };
  const run: Run = {
    session,
    context: attached.context,
    child: attached.child,
    log: attached.log,
    runDir,
    logPath,
    fakeAiPath,
    tracing: attached.tracing,
    allowed: {},
    unexpectedExits: [],
    closed: new Set(),
  };
  return run;
}

/** Saves what an agent needs to fix a failing test, into test-results/e2e/<slug>/. */
async function saveFailureSnapshot(run: Run, testInfo: TestInfo, teardown: string[]): Promise<void> {
  const slug = slugFor(testInfo.titlePath.filter(Boolean).join(" "));
  const dir = path.join(SNAPSHOT_DIR, slug);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const files: string[] = [];
  const problems: string[] = [];
  const attempt = async (name: string, step: () => Promise<unknown>) => {
    try {
      await step();
      files.push(name);
    } catch (error) {
      problems.push(`${name}: ${error instanceof Error ? error.message : String(error)}`);
    }
  };
  const page = run.session.page;

  await attempt("full-page.png", () => page.screenshot({ path: path.join(dir, "full-page.png"), fullPage: true, timeout: 10_000 }));
  await attempt("canvas.png", () =>
    page.locator(".graph-section").first().screenshot({ path: path.join(dir, "canvas.png"), timeout: 10_000 }),
  );
  await attempt("page.html", async () => writeFileSync(path.join(dir, "page.html"), await page.content()));
  writeFileSync(path.join(dir, "console.txt"), run.session.consoleLines.join("\n") + "\n");
  files.push("console.txt");
  await attempt("app.log", async () => copyFileSync(run.logPath, path.join(dir, "app.log")));
  await attempt("geometry.json", async () => {
    const geometry = await page.evaluate(() => ({
      graph: window.__e2e?.canvas("graph") ?? null,
      tree: window.__e2e?.canvas("tree") ?? null,
    }));
    writeFileSync(path.join(dir, "geometry.json"), JSON.stringify(geometry, null, 2));
  });
  if (run.tracing) {
    await attempt("trace.zip", () => run.context.tracing.stop({ path: path.join(dir, "trace.zip") }));
  }
  const source = testInfo.annotations.find((a) => a.type === "source")?.description ?? null;
  const messages = [...testInfo.errors.map((e) => stripAnsi(e.message ?? e.stack ?? String(e.value ?? ""))), ...teardown];
  if (problems.length > 0) writeFileSync(path.join(dir, "snapshot-errors.txt"), problems.join("\n") + "\n");
  const record: FailureRecord = {
    title: testInfo.title,
    path: testInfo.titlePath.filter(Boolean).join(" › "),
    file: `${path.relative(REPO, testInfo.file).split(path.sep).join("/")}:${testInfo.line}`,
    source,
    messages,
    slug,
    scenario: run.session.scenario,
    files: [...files, "failure.json", ...(problems.length > 0 ? ["snapshot-errors.txt"] : [])],
  };
  writeFileSync(path.join(dir, "failure.json"), JSON.stringify(record, null, 2) + "\n");
}

export const test = base.extend<{ scenario: Scenario; previousRunCrashed: boolean; fakeAi: FakeAi; app: AppSession }>({
  scenario: ["hierarchy", { option: true }],
  /** Start the app as if its last run had been killed: the next launch should offer a diagnostic bundle. */
  previousRunCrashed: [false, { option: true }],
  /** The fake GPUs and AI behaviour for this test. */
  fakeAi: [DEFAULT_FAKE_AI, { option: true }],
  app: async ({ scenario, previousRunCrashed, fakeAi }, use, testInfo) => {
    const run = await launch(scenario, testInfo, previousRunCrashed, fakeAi);
    try {
      await use(run.session);
    } finally {
      noteExit(run);
      const problems = teardownProblems(
        { consoleLines: run.session.consoleLines, unexpectedExits: run.unexpectedExits },
        run.allowed,
      );
      const failed = testInfo.status !== testInfo.expectedStatus || testInfo.errors.length > 0 || problems.length > 0;
      if (failed) await saveFailureSnapshot(run, testInfo, problems);
      else if (run.tracing) await run.context.tracing.stop().catch(() => undefined);
      // Nothing is asserted about how the app ends here, so it is killed: closing its window started a PowerShell
      // process and waited for a clean exit after every test. Tests of closing use closeWindow or relaunch.
      if (!exited(run.child)) {
        spawnSync("taskkill", ["/PID", String(run.child.pid), "/T", "/F"], { windowsHide: true });
        await waitForExit(run.child, 5_000);
      }
      appendFileSync(run.logPath, "\n[harness] app stopped\n");
      if (problems.length > 0) throw new Error(problems.join("\n\n"));
    }
  },
});

export { expect };

/** Opens the seeded World from the start screen's recent list. */
export async function openSeededWorld(app: AppSession): Promise<void> {
  const { page, worldName } = app;
  await page.waitForSelector("main.start, .world", { timeout: 30_000 });
  if ((await page.locator(".world").count()) > 0) return;
  await page.getByRole("button", { name: worldName, exact: true }).click();
  await page.waitForSelector(".world", { timeout: 30_000 });
}
