// What the delete confirmation says about the facts that only the Node being deleted knows (ADR 0034). Once it is
// gone, those facts are known to Nobody. Pure logic: no React, no invoke, so node --test can pin it.

// The sentence for the facts that only this Node knows, which deleting it leaves known to nobody. Empty when there are none.
export function soleKnowerText(count: number): string {
  if (count === 0) return "";
  if (count === 1) return "1 fact that only this Node knows will be known to nobody.";
  return `${count} facts that only this Node knows will be known to nobody.`;
}
