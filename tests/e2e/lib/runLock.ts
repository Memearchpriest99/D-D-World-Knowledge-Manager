// One e2e run at a time on this machine: worktrees can share the build folder, and a busy machine makes waits time out.
// The lock is a named pipe (a socket file off Windows), so the operating system releases it when its holder dies.
import net from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";

export interface RunLock {
  release(): Promise<void>;
}

/** The lock, or null when another process (or this one) holds it. It does not keep the process alive. */
export function acquireRunLock(name = "dm-world-e2e"): Promise<RunLock | null> {
  const address = process.platform === "win32" ? `\\\\.\\pipe\\${name}` : path.join(tmpdir(), `${name}.sock`);
  return new Promise((resolve, reject) => {
    const server = net.createServer((socket) => socket.destroy());
    server.once("error", (error: NodeJS.ErrnoException) => (error.code === "EADDRINUSE" ? resolve(null) : reject(error)));
    server.listen(address, () => {
      server.unref();
      resolve({ release: () => new Promise((done) => server.close(() => done())) });
    });
  });
}
