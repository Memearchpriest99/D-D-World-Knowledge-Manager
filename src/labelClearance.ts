// Pure clearance check for graph-mode Predicate labels. The inputs are rendered canvas boxes, the same
// kind the end-to-end probe reads, so the app's check and the suite's check judge the same geometry.
// No DOM or Cytoscape here, so node --test can pin it.

export interface Box {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
}

function grow(b: Box, margin: number): Box {
  return { x1: b.x1 - margin, y1: b.y1 - margin, x2: b.x2 + margin, y2: b.y2 + margin };
}

// Boxes that only touch at an edge do not overlap.
function overlaps(a: Box, b: Box): boolean {
  return a.x1 < b.x2 && b.x1 < a.x2 && a.y1 < b.y2 && b.y1 < a.y2;
}

/**
 * True when no label box touches a box in `nodes` or another label box. `nodes` holds every Node body and
 * every Node title, since a title is drawn on the canvas like a label. Each box grows by `margin` first.
 */
export function labelsClear({ labels, nodes, margin }: { labels: Box[]; nodes: Box[]; margin: number }): boolean {
  const grownLabels = labels.map((b) => grow(b, margin));
  const grownNodes = nodes.map((b) => grow(b, margin));
  for (let i = 0; i < grownLabels.length; i++) {
    for (const node of grownNodes) if (overlaps(grownLabels[i], node)) return false;
    for (let j = i + 1; j < grownLabels.length; j++) if (overlaps(grownLabels[i], grownLabels[j])) return false;
  }
  return true;
}
