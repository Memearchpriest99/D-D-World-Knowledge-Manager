// The calendar edit refusal (ticket 08): the Nodes, Edges and Eras that a calendar change would break, as the engine's
// calendar_in_use refusal names them. Turning the calendar off is never refused (ticket 15). Pure logic: no React, no
// invoke, so node --test can pin it.

export interface CalendarRefusal {
  reason: string;
  nodeIds: number[];
  edgeIds: number[];
  eraNames: string[];
}

// The badge that marks a listed item, so the cue is text and not colour alone.
const BADGE = "[Blocks calendar edit]";

// The refusal the engine sent, or null for any other error (a message refusal, or an unknown error).
export function calendarRefusal(error: unknown): CalendarRefusal | null {
  if (typeof error !== "object" || error === null) return null;
  const e = error as { kind?: unknown; reason?: unknown; node_ids?: unknown; edge_ids?: unknown; era_names?: unknown };
  if (e.kind !== "calendar_in_use" || typeof e.reason !== "string") return null;
  const ids = (value: unknown) => (Array.isArray(value) ? value.filter((id): id is number => typeof id === "number") : []);
  const names = Array.isArray(e.era_names) ? e.era_names.filter((name): name is string => typeof name === "string") : [];
  return { reason: e.reason, nodeIds: ids(e.node_ids), edgeIds: ids(e.edge_ids), eraNames: names };
}

// The text shown for a refused calendar command: the refusal's reason and that nothing was saved, the engine's
// message, or the raw error.
export function calendarRefusalText(error: unknown): string {
  const refusal = calendarRefusal(error);
  if (refusal) return `${refusal.reason} Nothing was saved.`;
  if (typeof error === "object" && error !== null) {
    const e = error as { kind?: unknown; message?: unknown };
    if (e.kind === "message" && typeof e.message === "string") return e.message;
  }
  return String(error);
}

// The rows that list what the refusal blocks: each Node by its title (or its id when the title is not known), each Edge
// by its id, and each Era by its name. Every row carries the badge.
export function blockedRows(refusal: CalendarRefusal, nodeTitles: Map<number, string>): { key: string; text: string }[] {
  const nodes = refusal.nodeIds.map((id) => {
    const title = nodeTitles.get(id);
    return { key: `node-${id}`, text: `${title ? `Node: ${title}` : `Node ${id}`} ${BADGE}` };
  });
  const edges = refusal.edgeIds.map((id) => ({ key: `edge-${id}`, text: `Edge ${id} ${BADGE}` }));
  const eras = refusal.eraNames.map((name) => ({ key: `era-${name}`, text: `Era: ${name} ${BADGE}` }));
  return [...nodes, ...edges, ...eras];
}
