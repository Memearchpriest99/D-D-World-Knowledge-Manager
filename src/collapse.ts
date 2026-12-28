// Semantic zoom (ADR 0015): zooming out folds contained Nodes into their parent hub, one level at a time.
// Pure: no DOM or Cytoscape, so node --test can pin it.

// How far below the fitted zoom each further level folds: level k folds under FOLD_STEP ** k of it.
const FOLD_STEP = 0.75;
// A folded level unfolds only this far back above its threshold, so it does not flicker there.
const HYSTERESIS = 1.05;

export interface ContainmentTree {
  /** The parent hub of each Node that has one on the canvas. */
  parent: ReadonlyMap<number, number>;
  /** 0 for a top-level hub. */
  depth: ReadonlyMap<number, number>;
  maxDepth: number;
}

export interface FoldEdge {
  id: number;
  source: number;
  target: number;
}

export interface FoldPlan {
  /** Each folded Node and the visible hub it is folded into. */
  folded: Map<number, number>;
  /** How many Nodes are folded into each hub. */
  counts: Map<number, number>;
  /** The stand-in lines: one per pair of visible Nodes, with the Edges each one stands for. */
  lines: { a: number; b: number; edgeIds: number[] }[];
}

// containerOf is each Node's first container over the whole World, as the engine names it. A container that is not
// loaded places nothing: there is no fallback to a second one. A loop (damaged data) is cut at its lowest id.
export function containmentTree(nodeIds: number[], containerOf: ReadonlyMap<number, number | null>): ContainmentTree {
  const loaded = new Set(nodeIds);
  const parent = new Map<number, number>();
  for (const id of nodeIds) {
    const container = containerOf.get(id);
    if (container != null && loaded.has(container)) parent.set(id, container);
  }
  const depth = new Map<number, number>();
  let maxDepth = 0;
  for (const start of nodeIds) {
    const path: number[] = [];
    const onPath = new Set<number>();
    let id: number | undefined = start;
    while (id !== undefined && !depth.has(id)) {
      if (onPath.has(id)) {
        const hub = Math.min(...path.slice(path.indexOf(id)));
        parent.delete(hub);
        path.length = 0;
        onPath.clear();
        id = start;
        continue;
      }
      path.push(id);
      onPath.add(id);
      id = parent.get(id);
    }
    let level = id === undefined ? -1 : depth.get(id)!;
    for (let i = path.length - 1; i >= 0; i--) depth.set(path[i], ++level);
    maxDepth = Math.max(maxDepth, level);
  }
  return { parent, depth, maxDepth };
}

// How many levels are folded at `ratio` (zoom over fitted zoom), given the level folded now.
export function foldLevel(ratio: number, current: number, maxDepth: number): number {
  let level = Math.min(current, maxDepth);
  while (level < maxDepth && ratio < FOLD_STEP ** (level + 1)) level++;
  while (level > 0 && ratio > FOLD_STEP ** level * HYSTERESIS) level--;
  return level;
}

// A ratio low enough to fold every level, for the canvas's minimum zoom.
export function fullCollapseRatio(maxDepth: number): number {
  return FOLD_STEP ** maxDepth * 0.9;
}

export function planFold({
  tree,
  edges,
  focusId,
  level,
}: {
  tree: ContainmentTree;
  edges: FoldEdge[];
  focusId: number | null;
  level: number;
}): FoldPlan {
  // Top-level hubs never fold, whatever level is asked for.
  const deepest = Math.max(0, tree.maxDepth - level);
  const visible = (id: number) => id === focusId || tree.depth.get(id)! <= deepest;
  const folded = new Map<number, number>();
  const counts = new Map<number, number>();
  for (const id of tree.depth.keys()) {
    if (visible(id)) continue;
    let hub = tree.parent.get(id)!;
    while (!visible(hub)) hub = tree.parent.get(hub)!;
    folded.set(id, hub);
    counts.set(hub, (counts.get(hub) ?? 0) + 1);
  }

  const pair = (x: number, y: number) => (x < y ? `${x}-${y}` : `${y}-${x}`);
  const joined = new Set(edges.filter((e) => !folded.has(e.source) && !folded.has(e.target)).map((e) => pair(e.source, e.target)));
  const lines = new Map<string, FoldPlan["lines"][number]>();
  for (const e of edges) {
    const a = folded.get(e.source) ?? e.source;
    const b = folded.get(e.target) ?? e.target;
    const key = pair(a, b);
    if (a === b || joined.has(key)) continue;
    const line = lines.get(key);
    if (line) line.edgeIds.push(e.id);
    else lines.set(key, { a: Math.min(a, b), b: Math.max(a, b), edgeIds: [e.id] });
  }
  return { folded, counts, lines: [...lines.values()] };
}

// The count is text, so it does not rely on colour.
export function foldLabel(title: string, count: number): string {
  return `${title}\n(+${count} inside)`;
}
