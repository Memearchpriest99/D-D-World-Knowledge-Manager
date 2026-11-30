import { createContext, useContext, useEffect, useRef, type ReactNode } from "react";
import type { Flush, FlushRegistry } from "./flush";

// The app-wide flush registry (ticket 30). Cards register their pending save here; Undo, Redo, Restore,
// Close World and window close flush through it first. main.tsx creates the one registry.
const FlushContext = createContext<FlushRegistry | null>(null);

export function FlushProvider({ registry, children }: { registry: FlushRegistry; children: ReactNode }) {
  return <FlushContext.Provider value={registry}>{children}</FlushContext.Provider>;
}

export function useFlushRegistry(): FlushRegistry {
  const registry = useContext(FlushContext);
  if (registry === null) throw new Error("useFlushRegistry must be used inside FlushProvider");
  return registry;
}

// Registers a flusher for as long as the component is mounted. The newest function is the one that runs.
export function useRegisterFlush(flush: Flush) {
  const registry = useFlushRegistry();
  const latest = useRef(flush);
  latest.current = flush;
  useEffect(() => registry.register(() => latest.current()), [registry]);
}
