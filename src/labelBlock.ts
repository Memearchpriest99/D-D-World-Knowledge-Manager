// The blocked-by-label highlight (ticket 04). A refused Label delete marks the Nodes the engine returned.
// Pure logic: no React or Cytoscape here, so node --test can pin it.

// The Nodes that stop a Label from being deleted, as the engine's label_in_use refusal names them.
export interface BlockedByLabel {
  labelName: string;
  count: number;
  nodeIds: number[];
}

// What can happen to the highlight: a refused delete, a dismissed message, a World revision change, or a delete that worked.
export type HighlightEvent =
  | { type: "refused"; error: unknown }
  | { type: "dismissed" }
  | { type: "revisionChanged" }
  | { type: "deleted" };

const BADGE = "[Blocks delete]";

// The highlight a refused delete_label call starts, or null when the refusal blocks no Node (a message refusal).
export function blockedFromRefusal(error: unknown): BlockedByLabel | null {
  if (typeof error !== "object" || error === null) return null;
  const e = error as { kind?: unknown; name?: unknown; count?: unknown; node_ids?: unknown };
  if (e.kind !== "label_in_use" || typeof e.name !== "string" || typeof e.count !== "number") return null;
  const nodeIds = Array.isArray(e.node_ids) ? e.node_ids.filter((id): id is number => typeof id === "number") : [];
  return { labelName: e.name, count: e.count, nodeIds };
}

// The Node list filter a refused delete sets: the Label being deleted when Nodes block it, or null to leave the filter alone.
export function filterForRefusal(error: unknown, labelId: number): number | null {
  return blockedFromRefusal(error) === null ? null : labelId;
}

// The next highlight after an event. A refusal sets it only when Nodes block the delete; every other event clears it.
export function nextHighlight(current: BlockedByLabel | null, event: HighlightEvent): BlockedByLabel | null {
  if (event.type === "refused") return blockedFromRefusal(event.error);
  return null;
}

// The message for a Label that Nodes still use: the count and what the DM does next.
export function blockedMessage(b: BlockedByLabel): string {
  const nodes = b.count === 1 ? "1 Node" : `${b.count} Nodes`;
  const that = b.count === 1 ? "that Node" : "those Nodes";
  return `${b.labelName} is still on ${nodes}. Relabel ${that}, then delete it again.`;
}

// The text the UI shows for a refused command: the engine's plain message, the blocked-Node message, or the raw error.
export function refusalText(error: unknown): string {
  if (typeof error === "object" && error !== null) {
    const e = error as { kind?: unknown; message?: unknown };
    if (e.kind === "message" && typeof e.message === "string") return e.message;
  }
  const blocked = blockedFromRefusal(error);
  if (blocked) return blockedMessage(blocked);
  return String(error);
}

// The Node ids the highlight marks. Empty when nothing is highlighted.
export function blockedNodeIds(b: BlockedByLabel | null): Set<number> {
  return new Set(b ? b.nodeIds : []);
}

// A Node's label text with the badge added when it is blocked, so the cue is text and not colour alone.
export function withBadge(text: string, blocked: boolean): string {
  return blocked ? `${text}\n${BADGE}` : text;
}
