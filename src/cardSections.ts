// The Edges and Labels open state, the Label chip rules and the focus after a removal (ticket 05).
// Pure logic: no React, so node --test can pin it.

// The sections the DM can fold. They keep their open state while the DM moves between Nodes in a session.
export interface OpenState {
  edges: boolean;
  labels: boolean;
}

export const DEFAULT_OPEN: OpenState = { edges: true, labels: true };

// Flips one section between open and closed.
export function toggleOpen(state: OpenState, section: keyof OpenState): OpenState {
  return { ...state, [section]: !state[section] };
}

// Where focus goes after a Label chip is removed: the chip that takes its place, else the one before it, else
// the Add label button when no chip is left.
export type RemoveFocus = { kind: "chip"; index: number } | { kind: "add" };

export function focusAfterRemove(removedIndex: number, remaining: number): RemoveFocus {
  if (remaining === 0) return { kind: "add" };
  return { kind: "chip", index: Math.min(removedIndex, remaining - 1) };
}

export interface LabelRef {
  id: number;
  name: string;
  builtin: boolean;
}

// The built-in Unsorted Label's id, or null when the World has none.
export function unsortedLabelId(labels: LabelRef[]): number | null {
  const found = labels.find((l) => l.builtin && l.name === "Unsorted");
  return found ? found.id : null;
}

// The Node's Label ids after adding one. The set never repeats an id.
export function labelIdsAfterAdd(onNode: number[], addId: number): number[] {
  return onNode.includes(addId) ? [...onNode] : [...onNode, addId];
}

// The Node's Label ids after removing one. A Node that would lose its last Label falls back to Unsorted,
// since the engine refuses an empty set. With no Unsorted to fall back to, the empty set is returned.
export function labelIdsAfterRemove(onNode: number[], removeId: number, unsorted: number | null): number[] {
  const remaining = onNode.filter((id) => id !== removeId);
  if (remaining.length === 0 && unsorted !== null) return [unsorted];
  return remaining;
}

// The Labels the Add label popover lists: every Label the Node does not have yet, in the World's order.
export function addableLabels<T extends { id: number }>(labels: T[], onNode: number[]): T[] {
  return labels.filter((l) => !onNode.includes(l.id));
}
