// Pure rules for the hop-range switcher: the range the DM picks (1, 2, 3, All or a saved N), the
// custom N they can add, the keyboard movement of the radio group, and joining Neighbourhood batches.
// No DOM or Tauri here, so they can be tested with node --test.

// A hop range as the Neighbourhood command takes it: a number of hops, or "all".
export type HopRange = number | "all";

// The ranges every World has. Custom N buttons are saved in the World file.
export const BUILT_IN_HOPS: readonly number[] = [1, 2, 3];
export const CUSTOM_HOP_MIN = 1;
export const CUSTOM_HOP_MAX = 20;

export type HopCheck = { ok: true; value: number } | { ok: false; message: string };

// Validates what the DM typed for a new custom hop button. Nothing is saved unless this is ok.
export function checkCustomHop(input: string, saved: readonly number[]): HopCheck {
  const text = input.trim();
  if (text === "") return { ok: false, message: `Type a number from ${CUSTOM_HOP_MIN} to ${CUSTOM_HOP_MAX}.` };
  if (!/^\d+$/.test(text)) {
    return { ok: false, message: `Type a whole number from ${CUSTOM_HOP_MIN} to ${CUSTOM_HOP_MAX}.` };
  }
  const value = Number(text);
  if (value < CUSTOM_HOP_MIN || value > CUSTOM_HOP_MAX) {
    return { ok: false, message: `${value} is outside ${CUSTOM_HOP_MIN} to ${CUSTOM_HOP_MAX}.` };
  }
  if (BUILT_IN_HOPS.includes(value)) return { ok: false, message: `${value} is already built in.` };
  if (saved.includes(value)) return { ok: false, message: `${value} hops is already a button.` };
  return { ok: true, value };
}

// The options of the range group in order: 1, 2, 3, All, then the saved custom buttons smallest first.
export function rangeOptions(saved: readonly number[]): HopRange[] {
  return [...BUILT_IN_HOPS, "all", ...[...saved].sort((a, b) => a - b)];
}

export function hopLabel(range: HopRange): string {
  return range === "all" ? "All" : String(range);
}

// The option a radio group moves to for a key, with wrap-around; null for keys it does not use.
export function moveRadioIndex(current: number, count: number, key: string): number | null {
  if (count <= 0) return null;
  switch (key) {
    case "ArrowRight":
    case "ArrowDown":
      return (current + 1) % count;
    case "ArrowLeft":
    case "ArrowUp":
      return (current - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

interface Batch<N, E> {
  nodes: N[];
  edges: E[];
}

// Joins a later batch onto the batches already loaded. Nodes keep the nearest-first order and are
// unique by node id; Edges are unique by id, since the engine returns each Edge once.
export function mergeBatches<N extends { node: { id: number } }, E extends { id: number }>(
  loaded: Batch<N, E>,
  next: Batch<N, E>,
): Batch<N, E> {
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
