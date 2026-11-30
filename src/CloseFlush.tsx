import { useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useFlushRegistry } from "./FlushContext";

// Window close (ticket 30): the Tauri shell holds the window open, emits app-closing, and waits for
// close_flush_done before it takes the Checkpoint. So pending card typing is saved first. If this
// listener is gone (the UI has died), the shell's wait simply times out and closing goes on.
export function CloseFlush() {
  const registry = useFlushRegistry();
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    listen("app-closing", async () => {
      try {
        await registry.flushAll();
      } finally {
        await invoke("close_flush_done").catch(() => undefined);
      }
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [registry]);
  return null;
}
