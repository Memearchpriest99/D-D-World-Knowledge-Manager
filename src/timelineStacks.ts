// Stacking on the Timeline (ADR 0031, ticket 11). Nodes whose markers sit within STACK_PX of each other form one
// stack, shown as a count badge that lists its Nodes on click. Past about 2 px a year each Node takes its own lane.
// Pure logic: no DOM.

export const STACK_PX = 6;
// Above this many pixels a year the Timeline stops stacking and gives every Node its own lane (the prototype's answer).
export const LANES_PX_PER_YEAR = 2;

export interface StackInput {
  id: number;
  x: number;
}

export interface Stack {
  x: number;
  ids: number[];
}

// Groups markers into stacks. Markers are taken in x order; a marker joins the open stack when it is within STACK_PX
// of the stack's last marker. A stack sits at its first marker's x. Markers keep their arrival order inside a stack.
export function stackByX(items: StackInput[], gapPx: number = STACK_PX): Stack[] {
  const ordered = items.map((item, index) => ({ ...item, index })).sort((a, b) => a.x - b.x || a.index - b.index);
  const stacks: Stack[] = [];
  let last = -Infinity;
  for (const item of ordered) {
    const open = stacks[stacks.length - 1];
    if (open && item.x - last <= gapPx) {
      open.ids.push(item.id);
    } else {
      stacks.push({ x: item.x, ids: [item.id] });
    }
    last = item.x;
  }
  return stacks;
}

export type StackMode = "badge" | "lanes";

// Badges below and at 2 px a year, lanes above it.
export function stackMode(pxPerYear: number): StackMode {
  return pxPerYear > LANES_PX_PER_YEAR ? "lanes" : "badge";
}
