// Where the e2e suite runs on Windows. A local run goes to the hidden desktop, so its app windows are never on screen.
// A CI runner (CI is set by GitHub Actions) runs the suite on its own desktop instead: nobody watches that machine,
// and since the hidden desktop was added (commit fcd2d00) the app has exited before its first test on the runner
// while the same build passed on the runner before it.

type Env = Record<string, string | undefined>;

/** True when npm run e2e must run the suite on the hidden desktop (scripts/lib/hidden-desktop.ps1). */
export function runsOnHiddenDesktop(platform: string, env: Env): boolean {
  return platform === "win32" && !env.E2E_SHOW_WINDOW && !env.CI;
}

/** True when the suite may start: through npm run e2e (which sets E2E_HIDDEN_DESKTOP), to be watched, or on CI. */
export function startedThroughLauncher(platform: string, env: Env): boolean {
  return platform !== "win32" || Boolean(env.E2E_HIDDEN_DESKTOP || env.E2E_SHOW_WINDOW || env.CI);
}

/** The page size E2E_WINDOW asks for ("1028x749", what a CI runner's small screen leaves the app), or null when it is
 * unset: the app then keeps the size of its own window. */
export function requestedWindowSize(env: Env): { width: number; height: number } | null {
  if (!env.E2E_WINDOW) return null;
  const size = /^([1-9]\d*)x([1-9]\d*)$/.exec(env.E2E_WINDOW);
  if (!size) throw new Error(`E2E_WINDOW is "${env.E2E_WINDOW}"; it must be a width and a height in pixels, such as 1028x749.`);
  return { width: Number(size[1]), height: Number(size[2]) };
}
