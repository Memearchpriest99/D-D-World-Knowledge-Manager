// Keeps a Cytoscape canvas's clicks, hovers, drags and wheel zooms on what is under the pointer after the canvas moves.
import type { Core } from "cytoscape";

// Cytoscape caches where its container is on the page, and refreshes it only on a resize, a window resize or a scroll
// of an ancestor. Anything else that moves the canvas (the Edge bar, a notice above it, a legend that wraps) leaves the
// cache stale. Every pointer or wheel step starts with a refresh, so the cache is read again before Cytoscape uses it.
// cy.resize() only refreshes the cache and resizes the drawing surface to match: it does not refit, pan or zoom.
// Returns the cleanup that removes the listeners, for when the canvas is destroyed.
export function followCanvasPlacement(cy: Core): () => void {
  const container = cy.container();
  if (!container) return () => {};
  const refresh = () => cy.resize();
  const events = ["pointerdown", "pointermove", "wheel"] as const;
  for (const name of events) container.addEventListener(name, refresh, { capture: true, passive: true });
  return () => {
    for (const name of events) container.removeEventListener(name, refresh, { capture: true });
  };
}
