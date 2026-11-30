// Pure rules for the World revision on the front end (ticket 14). No React here, so the node test runner can load it.

// The revision after a write. The engine's answer is used when it is available and never moves backwards.
// If reading the answer failed, the write still happened, so the revision moves on by one and views reload anyway.
export function revisionAfterWrite(previous: number, queried: number | null): number {
  return queried === null ? previous + 1 : Math.max(previous, queried);
}
