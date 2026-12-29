// Draws semantic zoom (ADR 0015) on the graph canvas as the zoom changes. Node positions never move: folded
// Nodes are only hidden, and stand-in lines are added. The rules are in collapse.ts.
import type { Core } from "cytoscape";
import { containmentTree, foldLabel, foldLevel, fullCollapseRatio, planFold } from "./collapse";

// The canvas's usual minimum zoom, and the one that never gets in the way of a fit.
const MIN_ZOOM = 0.2;
export const OPEN_MIN_ZOOM = 0.001;
const AS_IF_ALL = ["far", "as-of-ghost"];

export interface CollapseHandle {
  /** Unfolds everything and stops following the zoom, so a re-layout and fit see the whole graph. */
  expand: () => void;
  /** Takes the current zoom as the fitted one and follows the zoom from here. */
  fitted: () => void;
  /** Follows the zoom again without a new fit (the fit was interrupted). */
  resume: () => void;
}

// Call with the canvas fitted and expanded. containerOf is each Node's first container, as the engine names it.
export function attachCollapse(
  cy: Core,
  focusId: number | null,
  containerOf: ReadonlyMap<number, number | null>,
  onFold: () => void,
  // Every loaded Node id, when the canvas draws fewer (the secrets filter, ticket 08): containment reads the whole answer.
  loadedIds?: number[],
): CollapseHandle {
  const tree = containmentTree(loadedIds ?? cy.nodes().map((n) => Number(n.id())), containerOf);
  const edges = cy.edges().map((e) => ({ id: e.data("edgeId") as number, source: Number(e.source().id()), target: Number(e.target().id()) }));
  let fittedZoom = cy.zoom();
  let level = 0;
  let paused = false;

  const draw = () => {
    const plan = planFold({ tree, edges, focusId, level });
    cy.batch(() => {
      cy.edges(".fold-line").remove();
      cy.nodes().forEach((n) => {
        const id = Number(n.id());
        const count = plan.counts.get(id);
        n.toggleClass("folded", plan.folded.has(id));
        n.toggleClass("hub", count !== undefined);
        if (count === undefined) n.removeData("foldLabel");
        else n.data("foldLabel", foldLabel(n.data("label"), count));
      });
      cy.edges().forEach((e) => {
        e.toggleClass("folded", e.source().hasClass("folded") || e.target().hasClass("folded"));
      });
      for (const line of plan.lines) {
        // Dimmed or ghosted only when every Edge it stands for is.
        const classes = AS_IF_ALL.filter((c) => line.edgeIds.every((id) => cy.getElementById(`e${id}`).hasClass(c)));
        cy.add({
          group: "edges",
          data: { id: `fold-${line.a}-${line.b}`, source: String(line.a), target: String(line.b), label: "" },
          classes: ["fold-line", ...classes].join(" "),
          selectable: false,
        });
      }
    });
    onFold();
  };

  const follow = () => {
    if (paused) return;
    const next = foldLevel(cy.zoom() / fittedZoom, level, tree.maxDepth);
    if (next === level) return;
    level = next;
    draw();
  };
  // The minimum zoom must let the deepest graph fold completely, however low it was fitted.
  const limitZoom = () => cy.minZoom(Math.min(MIN_ZOOM, fittedZoom * fullCollapseRatio(tree.maxDepth)));

  cy.on("zoom", follow);
  limitZoom();

  return {
    expand: () => {
      paused = true;
      cy.minZoom(OPEN_MIN_ZOOM);
      if (level === 0) return;
      level = 0;
      draw();
    },
    fitted: () => {
      paused = false;
      fittedZoom = cy.zoom();
      limitZoom();
    },
    resume: () => {
      if (!paused) return;
      paused = false;
      limitZoom();
      follow();
    },
  };
}
