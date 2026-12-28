// End-to-end probe for the harness (npm run e2e). It is live only in a VITE_E2E build: every call site
// is guarded by E2E, so a normal production bundle contains none of this (scripts/e2e.mjs checks that).
// It is read-only: window.__e2e reports what the canvas draws and never changes it.
import type { Core } from "cytoscape";

export const E2E = import.meta.env.VITE_E2E === "1";

export type CanvasKind = "graph" | "tree";

export interface Box {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
}

export interface NodeProbe {
  id: string;
  title: string;
  /** The text drawn under the Node. */
  label: string;
  classes: string[];
  /** The Tier band index in tree mode; null in graph mode. */
  band: number | null;
  /** Rendered box in canvas pixels, relative to the canvas element. */
  box: Box;
}

export interface EdgeProbe {
  id: string;
  source: string;
  target: string;
  /** The Predicate text as drawn (wrapped lines joined by newlines); empty when no label is set. */
  label: string;
  classes: string[];
  /** The Edge line and its Nodes' gap, without the label. */
  box: Box;
  /** The label's box when the label is visible, else null. */
  labelBox: Box | null;
}

export interface CanvasProbe {
  width: number;
  height: number;
  zoom: number;
  pan: { x: number; y: number };
  /** True while the viewport or a Node is mid-animation. Reduced motion must leave this false. */
  animating: boolean;
  nodes: NodeProbe[];
  edges: EdgeProbe[];
}

declare global {
  interface Window {
    __e2e?: { canvas: (kind: CanvasKind) => CanvasProbe | null };
  }
}

const live: Partial<Record<CanvasKind, Core | null>> = {};
const bandOfNode: Partial<Record<CanvasKind, Map<number, number> | null>> = {};

function boxOf(b: { x1: number; y1: number; x2: number; y2: number }): Box {
  return { x1: b.x1, y1: b.y1, x2: b.x2, y2: b.y2 };
}

function measure(cy: Core, bandOf: Map<number, number> | null): CanvasProbe {
  return {
    width: cy.width(),
    height: cy.height(),
    zoom: cy.zoom(),
    pan: { x: cy.pan().x, y: cy.pan().y },
    animating: cy.animated() || cy.nodes().filter((n) => n.animated()).length > 0,
    nodes: cy.nodes().map((n) => ({
      id: n.id(),
      title: String(n.data("title") ?? ""),
      label: String(n.style("label") ?? ""),
      classes: n.classes(),
      band: bandOf?.get(Number(n.id())) ?? null,
      box: boxOf(n.renderedBoundingBox({ includeLabels: false, includeOverlays: false })),
    })),
    edges: cy.edges().map((e) => {
      const label = String(e.data("label") ?? "");
      const shown = label !== "" && Number(e.style("text-opacity")) > 0;
      return {
        id: e.id(),
        source: e.source().id(),
        target: e.target().id(),
        label,
        classes: e.classes(),
        box: boxOf(e.renderedBoundingBox({ includeLabels: false, includeOverlays: false })),
        labelBox: shown
          ? boxOf(e.renderedBoundingBox({ includeNodes: false, includeEdges: false, includeLabels: true, includeOverlays: false }))
          : null,
      };
    }),
  };
}

/** Points the probe at the live canvas of a kind, or at none (null) when it is torn down. */
/** bandOf maps a Node id to its Tier band (tree mode), so a test can check where each Node sits. */
export function setCanvasProbe(kind: CanvasKind, cy: Core | null, bandOf?: Map<number, number>): void {
  live[kind] = cy;
  bandOfNode[kind] = bandOf ?? null;
}

if (E2E) {
  window.__e2e = {
    canvas: (kind) => {
      const cy = live[kind];
      return cy ? measure(cy, bandOfNode[kind] ?? null) : null;
    },
  };
}
