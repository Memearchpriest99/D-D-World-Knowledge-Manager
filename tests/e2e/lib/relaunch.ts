// What the harness does on each launch of the app. A first launch starts the test from a clean run folder and a new copy
// of the seeded World. A relaunch (AppSession.relaunch) keeps the same run folder, World file and log, so the new process
// reads back exactly what the last one saved. Kept apart from harness.ts so it can be tested without the app.

export type LaunchKind = "first" | "relaunch";

export interface LaunchPlan {
  /** Delete the test's run folder before launching. */
  wipeRunDir: boolean;
  /** Copy a fresh World from the seed into the run folder. */
  copySeed: boolean;
  /** How app.log is opened: truncated for a first launch, appended to on a relaunch. */
  logFlag: "w" | "a";
}

export function launchPlan(kind: LaunchKind): LaunchPlan {
  return kind === "first"
    ? { wipeRunDir: true, copySeed: true, logFlag: "w" }
    : { wipeRunDir: false, copySeed: false, logFlag: "a" };
}
