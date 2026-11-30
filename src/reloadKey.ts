// The React key for a World's whole UI (ticket 30). A restore changes the counter, which remounts
// everything under the World (revision context, selection, canvas, hop state) so no stale state survives.
export function reloadKey(worldPath: string, restores: number): string {
  return `${worldPath}#${restores}`;
}
