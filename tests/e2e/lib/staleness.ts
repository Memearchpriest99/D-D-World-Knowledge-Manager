// Whether a build output must be rebuilt: it is missing, or an input is newer than it.

export function isStale(outputMtimeMs: number | null, inputMtimesMs: number[]): boolean {
  if (outputMtimeMs === null) return true;
  return inputMtimesMs.some((t) => t > outputMtimeMs);
}
