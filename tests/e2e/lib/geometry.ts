// Pure geometry for the end-to-end canvas checks. Boxes are rendered canvas pixels, y grows downwards.
// No DOM, no Cytoscape: the probe in src/e2eProbe.ts measures, these functions judge.

export interface Box {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
}

export interface Point {
  x: number;
  y: number;
}

export interface ProbeNode {
  id: string;
  title: string;
  label?: string;
  classes: string[];
  band: number | null;
  box: Box;
}

export interface ProbeEdge {
  id: string;
  source: string;
  target: string;
  label: string;
  classes: string[];
  box: Box;
  labelBox: Box | null;
}

export interface ProbeCanvas {
  width: number;
  height: number;
  zoom: number;
  pan: Point;
  /** True while the viewport or a Node is mid-animation. */
  animating: boolean;
  nodes: ProbeNode[];
  edges: ProbeEdge[];
}

/** True when the boxes share area. Boxes that only touch at an edge do not overlap. */
export function overlaps(a: Box, b: Box): boolean {
  return a.x1 < b.x2 && b.x1 < a.x2 && a.y1 < b.y2 && b.y1 < a.y2;
}

/** True when the box lies wholly inside a canvas of the given size. */
export function inside(box: Box, viewport: { width: number; height: number }): boolean {
  return box.x1 >= 0 && box.y1 >= 0 && box.x2 <= viewport.width && box.y2 <= viewport.height;
}

/** True when the inner box lies wholly inside the outer one. */
export function contains(outer: Box, inner: Box): boolean {
  return inner.x1 >= outer.x1 && inner.y1 >= outer.y1 && inner.x2 <= outer.x2 && inner.y2 <= outer.y2;
}

/**
 * Why a mouse step at a page point would miss, or null when it would not: the point, or where the pointer goes from it,
 * is outside the window, or another element (`covered`, null when none) lies over the point.
 */
export function pointProblem(
  point: Point,
  reach: Point,
  window: { width: number; height: number },
  covered: string | null,
): string | null {
  for (const p of [point, { x: point.x + reach.x, y: point.y + reach.y }]) {
    if (p.x < 0 || p.y < 0 || p.x >= window.width || p.y >= window.height) {
      return `the point (${Math.round(p.x)}, ${Math.round(p.y)}) is outside the ${window.width} x ${window.height} window, even after scrolling to it`;
    }
  }
  return covered === null ? null : `the point (${Math.round(point.x)}, ${Math.round(point.y)}) is covered by ${covered}`;
}

/** True when the straight segment from p to q passes through the box (Liang-Barsky clipping). */
export function segmentCrossesBox(p: Point, q: Point, box: Box): boolean {
  const dx = q.x - p.x;
  const dy = q.y - p.y;
  const edges: [number, number][] = [
    [-dx, p.x - box.x1],
    [dx, box.x2 - p.x],
    [-dy, p.y - box.y1],
    [dy, box.y2 - p.y],
  ];
  let t0 = 0;
  let t1 = 1;
  for (const [pp, qq] of edges) {
    if (pp === 0) {
      if (qq < 0) return false;
      continue;
    }
    const r = qq / pp;
    if (pp < 0) {
      if (r > t1) return false;
      if (r > t0) t0 = r;
    } else {
      if (r < t0) return false;
      if (r < t1) t1 = r;
    }
  }
  return true;
}

/**
 * Every problem with the Predicate labels on a canvas: a label outside the canvas, a label over a
 * Node box, and a label over another label. Each pair is reported once.
 */
export function labelProblems(canvas: ProbeCanvas): string[] {
  const problems: string[] = [];
  const labelled = canvas.edges.filter((e): e is ProbeEdge & { labelBox: Box } => e.labelBox !== null);
  for (const edge of labelled) {
    if (!inside(edge.labelBox, canvas)) {
      problems.push(`${edge.id} "${edge.label}" label is outside the canvas`);
    }
    for (const node of canvas.nodes) {
      if (overlaps(edge.labelBox, node.box)) {
        problems.push(`${edge.id} "${edge.label}" overlaps Node ${node.id}`);
      }
    }
  }
  for (let i = 0; i < labelled.length; i++) {
    for (let j = i + 1; j < labelled.length; j++) {
      if (overlaps(labelled[i].labelBox, labelled[j].labelBox)) {
        problems.push(`${labelled[i].id} overlaps ${labelled[j].id}`);
      }
    }
  }
  return problems;
}
