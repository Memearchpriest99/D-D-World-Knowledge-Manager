// Needs detail (ADR 0030): the list of provisional Nodes beside the Stubs list, and the note the lore assistant shows
// when an answer rests on one. Pure logic: no invoke here, so tests/ui can pin the wording.

/** A Node the list shows: its id and title, as the engine's list_needs_detail returns them. */
export interface NeedsDetailItem {
  id: number;
  title: string;
}

/** What the list shows: the rows, or the empty message in plain words when no Node is marked. */
export interface NeedsDetailView {
  items: NeedsDetailItem[];
  emptyMessage: string | null;
}

/** The list view for the Nodes that carry the Needs detail Label, oldest first. */
export function needsDetailView(nodes: NeedsDetailItem[]): NeedsDetailView {
  if (nodes.length === 0) {
    return { items: [], emptyMessage: "Nothing is marked Needs detail." };
  }
  return { items: nodes, emptyMessage: null };
}

/**
 * The note under an answer that rests on retrieved Nodes marked Needs detail, or null when it rests on none. The
 * list names them so the DM knows the guess may be behind the answer.
 */
export function provisionalNote(provisional: NeedsDetailItem[]): string | null {
  if (provisional.length === 0) return null;
  const names = provisional.map((node) => node.title).join(", ");
  return provisional.length === 1
    ? `This answer rests on ${names}, which is marked Needs detail: a provisional entry, not settled lore.`
    : `This answer rests on ${names}, which are marked Needs detail: provisional entries, not settled lore.`;
}
