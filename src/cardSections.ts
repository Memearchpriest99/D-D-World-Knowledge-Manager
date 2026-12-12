// The index card's section order, the Edges and Labels collapse state, and the Label chip rules (ticket 05).
// Pure logic: no React, so node --test can pin it.

export type CardSection = "title" | "hook" | "traits" | "nudge" | "sessionLog" | "edges" | "labels" | "secrets" | "delete";

// The card from top to bottom. The Session Log section appears only on Session Log Nodes.
export function cardSectionOrder(sessionLog: boolean): CardSection[] {
  const order: CardSection[] = ["title", "hook", "traits", "nudge", "sessionLog", "edges", "labels", "secrets", "delete"];
  return sessionLog ? order : order.filter((s) => s !== "sessionLog");
}

// The sections the DM can fold. They keep their state while the DM moves between Nodes in a session.
export interface CollapseState {
  edges: boolean;
  labels: boolean;
}

export const DEFAULT_COLLAPSE: CollapseState = { edges: true, labels: true };

// Flips one section between open and closed.
export function toggleCollapse(state: CollapseState, section: keyof CollapseState): CollapseState {
  return { ...state, [section]: !state[section] };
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
