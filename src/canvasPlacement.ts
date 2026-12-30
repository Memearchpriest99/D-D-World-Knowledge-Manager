// Keeps a Cytoscape canvas's clicks, hovers, drags and wheel zooms on what is under the pointer after the canvas moves.
import type { Core } from "cytoscape";

// Cytoscape stores where its container is on the page, and refreshes that only on a resize, a window resize or a scroll
// of an ancestor. Anything else that moves the canvas (the Edge bar, a notice above it, a legend that wraps) leaves the
// stored place stale. Before every pointer or wheel step the stored place is dropped, so Cytoscape reads it again.
// Nothing is redrawn and the view is not refitted, panned or zoomed.
// invalidateContainerClientCoordsCache is internal to Cytoscape and not in its typings: tests/e2e/pane-scroll.e2e.ts
// fails if it goes away. When it is missing, cy.resize() drops the stored place too, at the cost of a redraw.
interface InternalRenderer {
  invalidateContainerClientCoordsCache?: () => void;
}

// Returns the cleanup that removes the listeners, for when the canvas is destroyed.
export function followCanvasPlacement(cy: Core): () => void {
  const container = cy.container();
  if (!container) return () => {};
  const renderer = (cy as unknown as { renderer(): InternalRenderer }).renderer();
  const invalidate = renderer.invalidateContainerClientCoordsCache;
  const refresh = invalidate ? () => invalidate.call(renderer) : () => cy.resize();
  const events = ["pointerdown", "pointermove", "wheel"] as const;
  for (const name of events) container.addEventListener(name, refresh, { capture: true, passive: true });
  return () => {
    for (const name of events) container.removeEventListener(name, refresh, { capture: true });
  };
}
