// Keeps a Cytoscape canvas's clicks, hovers, drags and wheel zooms on what is under the pointer after the canvas moves.
import type { Core } from "cytoscape";

// Cytoscape stores where its container is on the page, and refreshes that only on a resize, a window resize or a scroll
// of an ancestor. Anything else that moves the canvas (the Edge bar, a notice above it, a legend that wraps) leaves the
// stored place stale. Before every pointer or wheel step the stored place is dropped, so Cytoscape reads it again.
// Nothing is redrawn and the view is not refitted, panned or zoomed.
// The listeners sit in the capture phase on the container's parent, not on the container: Cytoscape listens on the
// container too, and listeners on one element run in registration order, so a container listener could run after
// Cytoscape has read the stale place. A capture listener on an ancestor runs before any listener on the container.
// invalidateContainerClientCoordsCache is internal to Cytoscape and not in its typings. If it goes away, the fallback is
// cy.resize(): clicks still land right, but every mouse move then redraws the canvas. tests/e2e/pane-scroll.e2e.ts
// would not fail on that, since it only checks where clicks land.
interface InternalRenderer {
  invalidateContainerClientCoordsCache?: () => void;
}

// Returns the cleanup that removes the listeners from the same element, for when the canvas is destroyed.
export function followCanvasPlacement(cy: Core): () => void {
  const container = cy.container();
  const host = container?.parentElement;
  if (!container || !host) return () => {};
  const renderer = (cy as unknown as { renderer(): InternalRenderer }).renderer();
  const invalidate = renderer.invalidateContainerClientCoordsCache;
  const refresh = invalidate ? () => invalidate.call(renderer) : () => cy.resize();
  const events = ["pointerdown", "pointermove", "wheel"] as const;
  for (const name of events) host.addEventListener(name, refresh, { capture: true, passive: true });
  return () => {
    for (const name of events) host.removeEventListener(name, refresh, { capture: true });
  };
}
