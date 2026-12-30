// The app's WebView2 browser process can outlive a killed app for half a minute and keep the debugging port, so the
// next test, or the next run, could not start. This finds that process and stops it, and nothing else.
import { spawnSync } from "node:child_process";

/** The process that listens on the debugging port. */
export interface PortOwner {
  pid: number;
  name: string;
  commandLine: string;
  /** The name of its parent process, or null when the parent is gone. */
  parentName: string | null;
}

/** True only for the browser process of an e2e app that is gone: its profile lies in an e2e run folder, and its parent
 * is no longer the app. A person's own programs, and an e2e app still running, are never leftovers. */
export function isLeftover(owner: PortOwner): boolean {
  return (
    owner.name.toLowerCase() === "msedgewebview2.exe" &&
    /[\\/]e2e[\\/]runs[\\/]/i.test(owner.commandLine) &&
    owner.parentName?.toLowerCase() !== "dm-world-app.exe"
  );
}

function powershell(script: string): string {
  const result = spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], {
    windowsHide: true,
    timeout: 20_000,
    encoding: "utf8",
  });
  return (result.stdout ?? "").trim();
}

function ownerOf(port: number): PortOwner | null {
  const found = powershell(
    `$c = Get-NetTCPConnection -LocalPort ${port} -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1; ` +
      `if ($c) { $p = Get-CimInstance Win32_Process -Filter "ProcessId=$($c.OwningProcess)"; ` +
      `if ($p) { $q = Get-CimInstance Win32_Process -Filter "ProcessId=$($p.ParentProcessId)"; ` +
      `@{ pid = $p.ProcessId; name = $p.Name; commandLine = "$($p.CommandLine)"; parentName = $q.Name } | ConvertTo-Json -Compress } }`,
  );
  return found ? (JSON.parse(found) as PortOwner) : null;
}

/** Stops the leftover browser process that holds the port, if that is what holds it. Says what it did, or null. */
export function stopLeftover(port: number): string | null {
  if (process.platform !== "win32") return null;
  const owner = ownerOf(port);
  if (!owner || !isLeftover(owner)) return null;
  spawnSync("taskkill", ["/PID", String(owner.pid), "/T", "/F"], { windowsHide: true });
  return `stopped the browser process ${owner.pid} that a closed e2e app left on port ${port}`;
}
