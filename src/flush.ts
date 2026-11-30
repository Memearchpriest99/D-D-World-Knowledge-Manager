// The flush registry (ticket 30): every card with unsaved typing registers a flush, and the actions that
// must not run ahead of that typing (Undo, Redo, Restore, Close World, closing the window) wait for
// all of them first. Flushers run one after another in registration order, so each save lands
// before the next starts. Pure: the React wiring lives in FlushContext.tsx.

export type Flush = () => Promise<void> | void;

export interface FlushRegistry {
  // Adds a flusher. The returned function removes it again.
  register(flush: Flush): () => void;
  // Runs every registered flusher in order and waits for each. A flusher that throws is collected,
  // not rethrown, so one failed save never stops the others; the collected errors are returned.
  flushAll(): Promise<unknown[]>;
}

export function createFlushRegistry(): FlushRegistry {
  const flushers: Flush[] = [];
  return {
    register(flush) {
      flushers.push(flush);
      return () => {
        const at = flushers.indexOf(flush);
        if (at !== -1) flushers.splice(at, 1);
      };
    },
    async flushAll() {
      const errors: unknown[] = [];
      for (const flush of [...flushers]) {
        try {
          await flush();
        } catch (e) {
          errors.push(e);
        }
      }
      return errors;
    },
  };
}

// Runs an action only after every pending flush has finished, so the action sees the saved text.
export async function flushThen<T>(registry: FlushRegistry, action: () => Promise<T> | T): Promise<T> {
  await registry.flushAll();
  return action();
}
