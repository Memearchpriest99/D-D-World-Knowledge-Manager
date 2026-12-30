// Pure rules for tree mode: the Tier bands, the outline list, its keyboard movement, the waypoints that
// keep every containment link visible, and joining tree batches. No DOM, Cytoscape or Tauri here.

import { canvasTitle } from "./secretNodes.ts";
import type { KnownBy } from "./knownBy.ts";
import type { ViewAs } from "./viewAs";

// Band colour slot used for the neutral "No Tier" band (band-7). Tier colour slots run 0 to 6.
export const NO_TIER_SLOT = 7;
// Height of one Tier band on the canvas, in canvas units. Nodes sit at the middle of their band.
export const BAND_HEIGHT_PX = 120;
// How far above a band's Nodes a link that loops within one band is routed.
export const ABOVE_NODE_PX = 30;

export interface TierRef {
  id: number;
  name: string;
  position: number;
  colour_slot: number;
}

// One Node of a tree_view batch, as the World Engine returns it (only the fields tree mode reads).
export interface TreeItem {
  node: { id: number; title: string; known_by: KnownBy | null; secrets?: { id: number }[] };
  depth: number;
  tier: TierRef | null;
  inferred: boolean;
  parent_id: number | null;
  mismatch: boolean;
  // Every containment child of this Node in the World; the ones not loaded yet are "+N more".
  child_ids: number[];
}

// How many containment children of this Node are not among the loaded Nodes.
export function hiddenChildCount(item: TreeItem, loaded: ReadonlySet<number>): number {
  return item.child_ids.filter((id) => !loaded.has(id)).length;
}

// True when the tree has nothing to draw beyond a focus: no Nodes at all without a focus, or only the
// focused Node itself with one.
export function containsNothing(nodeIds: readonly number[], focusId: number | null): boolean {
  return focusId === null ? nodeIds.length === 0 : nodeIds.every((id) => id === focusId);
}

// The canvas label: the title (a Node that is not Public says so), a text marker for a lower-Tier container, and a count of the
// containment children not loaded yet.
export function treeLabel(item: TreeItem, loaded: ReadonlySet<number>, viewer?: ViewAs): string {
  let text = canvasTitle(item.node, viewer);
  if (item.mismatch) text += " (!)";
  const hidden = hiddenChildCount(item, loaded);
  if (hidden > 0) text += ` (+${hidden} more)`;
  return text;
}

// What the tree says in place of its canvas. A hidden focus is named first (the Audience does not know it); then an
// empty tree says why. Null while the answer is unread (nodeIds null) and the focus is shown, or when there is a tree.
export function treeNote(nodeIds: readonly number[] | null, focusId: number | null, hiddenFocusNote: string | null): string | null {
  if (hiddenFocusNote !== null) return hiddenFocusNote;
  if (nodeIds === null) return null;
  if (!containsNothing(nodeIds, focusId)) return null;
  return focusId === null ? "No containment links yet. Create a child under a Node to build the tree." : "This Node contains nothing yet.";
}

export function bandToken(slot: number): string {
  return `band-${slot}`;
}

export interface Band {
  key: string;
  name: string;
  colourSlot: number;
  position: number;
  nodeIds: number[];
}

// Groups the shown Nodes into bands: a No Tier band at the top when any Node has no Tier, then one
// band per Tier present, highest Tier (position 0) first. An inferred Tier is the Tier the engine gave.
export function buildBands(items: TreeItem[]): { bands: Band[]; bandIndexOf: Map<number, number> } {
  const untiered: number[] = [];
  const byTier = new Map<number, Band>();
  for (const item of items) {
    const tier = item.tier;
    if (tier === null) {
      untiered.push(item.node.id);
      continue;
    }
    let band = byTier.get(tier.id);
    if (!band) {
      band = {
        key: `tier-${tier.id}`,
        name: tier.name,
        colourSlot: tier.colour_slot % NO_TIER_SLOT,
        position: tier.position,
        nodeIds: [],
      };
      byTier.set(tier.id, band);
    }
    band.nodeIds.push(item.node.id);
  }
  const tierBands = [...byTier.values()].sort((a, b) => a.position - b.position);
  const bands: Band[] = untiered.length
    ? [{ key: "none", name: "No Tier", colourSlot: NO_TIER_SLOT, position: -1, nodeIds: untiered }, ...tierBands]
    : tierBands;
  const bandIndexOf = new Map<number, number>();
  bands.forEach((band, index) => band.nodeIds.forEach((id) => bandIndexOf.set(id, index)));
  return { bands, bandIndexOf };
}

export interface BandSpan {
  // The band's first row, counted from the top of the canvas, and how many rows it holds.
  first: number;
  count: number;
}

// Splits each band into sub-rows so that a container is drawn above what it contains (ADR 0018): a Node
// sits one row below the lowest of its containers in the same band. Links run child (source) to container
// (target). Nodes caught in a loop in damaged data stay where the walk left them, so it always ends.
export function layoutRows(
  bands: readonly Band[],
  links: readonly { source: number; target: number }[],
): { rowOf: Map<number, number>; spans: BandSpan[] } {
  const rowOf = new Map<number, number>();
  const spans: BandSpan[] = [];
  let first = 0;
  for (const band of bands) {
    const depth = new Map<number, number>(band.nodeIds.map((id) => [id, 0]));
    const children = new Map<number, number[]>();
    const waiting = new Map<number, number>();
    for (const { source, target } of links) {
      if (!depth.has(source) || !depth.has(target)) continue;
      children.set(target, [...(children.get(target) ?? []), source]);
      waiting.set(source, (waiting.get(source) ?? 0) + 1);
    }
    // A Node is placed once all its containers in this band are; the list grows as they are.
    const ready = band.nodeIds.filter((id) => !waiting.has(id));
    for (const id of ready) {
      for (const child of children.get(id) ?? []) {
        depth.set(child, Math.max(depth.get(child)!, depth.get(id)! + 1));
        waiting.set(child, waiting.get(child)! - 1);
        if (waiting.get(child) === 0) ready.push(child);
      }
    }
    let count = 1;
    for (const [id, row] of depth) {
      rowOf.set(id, first + row);
      count = Math.max(count, row + 1);
    }
    spans.push({ first, count });
    first += count;
  }
  return { rowOf, spans };
}

export interface OutlineRow {
  id: number;
  title: string;
  level: number;
  parentIndex: number | null;
  hasChildren: boolean;
  expanded: boolean;
  tierName: string | null;
  inferred: boolean;
  mismatch: boolean;
  hiddenChildren: number;
  posInSet: number;
  setSize: number;
}

// The visible rows of the outline, depth first. A Node whose parent is not in the response is a root.
// Children of a collapsed Node are left out. `keep` (ticket 08) leaves out the Nodes it does not hold, and their children
// still show in their place; the rows are built from every item, so no Node is said to have no children.
export function outlineRows(
  items: TreeItem[],
  collapsed: ReadonlySet<number>,
  viewer?: ViewAs,
  keep?: ReadonlySet<number> | null,
): OutlineRow[] {
  const ids = new Set(items.map((i) => i.node.id));
  const children = new Map<number, TreeItem[]>();
  const roots: TreeItem[] = [];
  for (const item of items) {
    const parent = item.parent_id;
    if (parent !== null && ids.has(parent)) {
      const list = children.get(parent) ?? [];
      list.push(item);
      children.set(parent, list);
    } else {
      roots.push(item);
    }
  }
  const rows: OutlineRow[] = [];
  const seen = new Set<number>();
  const visit = (siblings: TreeItem[], level: number, parentIndex: number | null) => {
    siblings.forEach((item, k) => {
      if (seen.has(item.node.id)) return;
      seen.add(item.node.id);
      const kids = children.get(item.node.id) ?? [];
      const expanded = kids.length > 0 && !collapsed.has(item.node.id);
      // A Node the filter leaves out has no row, so its children are always visited, collapsed or not.
      if (keep && !keep.has(item.node.id)) {
        visit(kids, level, parentIndex);
        return;
      }
      const index = rows.length;
      rows.push({
        id: item.node.id,
        title: canvasTitle(item.node, viewer),
        level,
        parentIndex,
        hasChildren: kids.length > 0,
        expanded,
        tierName: item.tier ? item.tier.name : null,
        inferred: item.inferred,
        mismatch: item.mismatch,
        hiddenChildren: hiddenChildCount(item, ids),
        posInSet: k + 1,
        setSize: siblings.length,
      });
      if (expanded) visit(kids, level + 1, index);
    });
  };
  visit(roots, 1, null);
  return rows;
}

export type OutlineAction =
  | { type: "focus"; index: number }
  | { type: "expand"; id: number }
  | { type: "collapse"; id: number }
  | { type: "select"; id: number }
  | { type: "none" };

interface KeyRow {
  id: number;
  hasChildren: boolean;
  expanded: boolean;
  parentIndex: number | null;
}

// What a key does in the outline (WAI tree pattern): Up and Down move, Right opens or enters,
// Left closes or goes to the parent, Home and End jump, Enter selects.
export function outlineKeyAction(rows: readonly KeyRow[], index: number, key: string): OutlineAction {
  const n = rows.length;
  const row = rows[index];
  if (n === 0 || !row) return { type: "none" };
  switch (key) {
    case "ArrowDown":
      return { type: "focus", index: Math.min(index + 1, n - 1) };
    case "ArrowUp":
      return { type: "focus", index: Math.max(index - 1, 0) };
    case "Home":
      return { type: "focus", index: 0 };
    case "End":
      return { type: "focus", index: n - 1 };
    case "ArrowRight":
      if (row.hasChildren && !row.expanded) return { type: "expand", id: row.id };
      if (row.expanded) return { type: "focus", index: index + 1 };
      return { type: "none" };
    case "ArrowLeft":
      if (row.expanded) return { type: "collapse", id: row.id };
      if (row.parentIndex !== null) return { type: "focus", index: row.parentIndex };
      return { type: "none" };
    case "Enter":
      return { type: "select", id: row.id };
    default:
      return { type: "none" };
  }
}

// "1 unplaced Node", "12 unplaced Nodes".
export function unplacedLabel(count: number): string {
  return count === 1 ? "1 unplaced Node" : `${count} unplaced Nodes`;
}

// Pushes Nodes apart along one band so no two are closer than minGap. Returns the x of each input
// in the caller's order.
export function spreadBand(xs: readonly number[], minGap: number): number[] {
  const order = xs.map((_, i) => i).sort((a, b) => xs[a] - xs[b]);
  const out = new Array<number>(xs.length);
  let prev: number | null = null;
  for (const i of order) {
    const x: number = prev === null ? xs[i] : Math.max(xs[i], prev + minGap);
    out[i] = x;
    prev = x;
  }
  return out;
}

// The x nearest to desired that is at least clearance away from every occupied x. If none is free,
// desired itself is returned.
export function laneX(desired: number, occupied: readonly number[], clearance: number): number {
  const candidates = [desired, ...occupied.flatMap((o) => [o - clearance, o + clearance])];
  const valid = candidates.filter((c) => occupied.every((o) => Math.abs(c - o) >= clearance));
  if (valid.length === 0) return desired;
  return valid.reduce((best, c) => (Math.abs(c - desired) < Math.abs(best - desired) ? c : best));
}

export interface Point {
  x: number;
  y: number;
}

// The bend points of a link drawn from one Node to another. Adjacent bands need none. A link across
// bands gets one point in each band it passes, at a free x. A link within one band goes above its Nodes.
export function routeWaypoints(route: {
  from: { x: number; band: number };
  to: { x: number; band: number };
  bandY: (band: number) => number;
  occupied: (band: number) => number[];
  clearance: number;
}): Point[] {
  const { from, to, bandY, occupied, clearance } = route;
  if (from.band === to.band) {
    return [{ x: (from.x + to.x) / 2, y: bandY(from.band) - ABOVE_NODE_PX }];
  }
  const step = to.band > from.band ? 1 : -1;
  const span = to.band - from.band;
  const points: Point[] = [];
  for (let band = from.band + step; band !== to.band; band += step) {
    const fraction = (band - from.band) / span;
    const desired = from.x + (to.x - from.x) * fraction;
    points.push({ x: laneX(desired, occupied(band), clearance), y: bandY(band) });
  }
  return points;
}

function fmt(v: number): string {
  return String(Number(v.toFixed(3)));
}

// Cytoscape's segments curve style places a bend point as a weight along the line from source to
// target (0 at the source, 1 at the target) and a distance perpendicular to it. This works those out
// for each bend point.
export function segmentParams(p0: Point, p1: Point, points: readonly Point[]): { weights: string; distances: string } {
  if (points.length === 0) return { weights: "", distances: "" };
  const dx = p1.x - p0.x;
  const dy = p1.y - p0.y;
  const len2 = dx * dx + dy * dy;
  const len = Math.sqrt(len2);
  const nx = len === 0 ? 0 : -dy / len;
  const ny = len === 0 ? 0 : dx / len;
  const weights: string[] = [];
  const distances: string[] = [];
  for (const p of points) {
    const px = p.x - p0.x;
    const py = p.y - p0.y;
    const w = len2 === 0 ? 0 : (px * dx + py * dy) / len2;
    const rx = px - w * dx;
    const ry = py - w * dy;
    weights.push(fmt(w));
    distances.push(fmt(rx * nx + ry * ny));
  }
  return { weights: weights.join(" "), distances: distances.join(" ") };
}

// Joins a later tree batch onto those loaded: Nodes and Edges unique by id, first occurrence kept.
export function mergeTreeBatches<N extends { node: { id: number } }, E extends { id: number }>(
  loaded: { nodes: N[]; edges: E[] },
  next: { nodes: N[]; edges: E[] },
): { nodes: N[]; edges: E[] } {
  const seenNodes = new Set<number>();
  const nodes: N[] = [];
  for (const n of [...loaded.nodes, ...next.nodes]) {
    if (seenNodes.has(n.node.id)) continue;
    seenNodes.add(n.node.id);
    nodes.push(n);
  }
  const seenEdges = new Set<number>();
  const edges: E[] = [];
  for (const e of [...loaded.edges, ...next.edges]) {
    if (seenEdges.has(e.id)) continue;
    seenEdges.add(e.id);
    edges.push(e);
  }
  return { nodes, edges };
}
