// What fails a test after its body has passed: an uncaught page error, or the app exiting when the test did not
// close it. A test that expects either calls app.allowPageErrors() or app.allowAppExit().

export interface Seen {
  consoleLines: string[];
  /** One description per app process that exited by itself. */
  unexpectedExits: string[];
}

export interface Allowed {
  pageErrors?: boolean;
  appExit?: boolean;
}

export function teardownProblems(seen: Seen, allowed: Allowed): string[] {
  const problems: string[] = [];
  const errors = seen.consoleLines.filter((line) => line.startsWith("[pageerror]"));
  if (errors.length > 0 && !allowed.pageErrors) problems.push(`The page threw uncaught errors:\n${errors.join("\n")}`);
  if (seen.unexpectedExits.length > 0 && !allowed.appExit) {
    problems.push(`The app exited by itself: ${seen.unexpectedExits.join("; ")}`);
  }
  return problems;
}
