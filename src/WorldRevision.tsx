import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { revisionAfterWrite } from "./revision";

export interface WorldRevisionValue {
  // The World's current revision. Every view lists it as an effect dependency and reloads when it moves.
  revision: number;
  // Runs a writing command against this World, then moves the revision on. Every write goes through here.
  mutate: <T = unknown>(command: string, args?: Record<string, unknown>) => Promise<T>;
}

const WorldRevisionContext = createContext<WorldRevisionValue | null>(null);

// One revision for the open World. Writes go through mutate; reads are views that reload on revision.
export function WorldRevisionProvider({ worldPath, children }: { worldPath: string; children: ReactNode }) {
  const [revision, setRevision] = useState(0);

  useEffect(() => {
    let current = true;
    invoke<number>("world_revision", { worldPath })
      .then((found) => {
        if (current) setRevision((previous) => Math.max(previous, found));
      })
      .catch(() => {
        // The views read the World themselves and show their own errors if it cannot be read.
      });
    return () => {
      current = false;
    };
  }, [worldPath]);

  const mutate = useCallback(
    async <T,>(command: string, args: Record<string, unknown> = {}): Promise<T> => {
      const result = await invoke<T>(command, { worldPath, ...args });
      // The write is committed. Read the revision it left behind; if that read fails, revisionAfterWrite still moves on.
      const queried = await invoke<number>("world_revision", { worldPath }).catch(() => null);
      setRevision((previous) => revisionAfterWrite(previous, queried));
      return result;
    },
    [worldPath],
  );

  const value = useMemo(() => ({ revision, mutate }), [revision, mutate]);
  return <WorldRevisionContext.Provider value={value}>{children}</WorldRevisionContext.Provider>;
}

export function useWorldRevision(): WorldRevisionValue {
  const value = useContext(WorldRevisionContext);
  if (value === null) throw new Error("useWorldRevision must be used inside WorldRevisionProvider");
  return value;
}
