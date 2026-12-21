// The calendar edit refusal (ticket 08): the Nodes, Edges and Eras that a calendar change would break, as the engine's
// calendar_in_use refusal names them. Turning the calendar off is never refused (ticket 15). Pure logic: no React, no
// invoke, so node --test can pin it.

export interface CalendarRefusal {
  reason: string;
  nodeIds: number[];
  edgeIds: number[];
  // Each blocking Edge as "Source —predicate→ Target", in the order of edgeIds.
  edgeNames: string[];
  eraNames: string[];
  // Each dated month rename that the edit would strand.
  renameNames: string[];
}

// The badge that marks a listed item, so the cue is text and not colour alone.
const BADGE = "[Blocks calendar edit]";

// The refusal the engine sent, or null for any other error (a message refusal, or an unknown error).
export function calendarRefusal(error: unknown): CalendarRefusal | null {
  if (typeof error !== "object" || error === null) return null;
  const e = error as {
    kind?: unknown;
    reason?: unknown;
    node_ids?: unknown;
    edge_ids?: unknown;
    edge_names?: unknown;
    era_names?: unknown;
    rename_names?: unknown;
  };
  if (e.kind !== "calendar_in_use" || typeof e.reason !== "string") return null;
  const ids = (value: unknown) => (Array.isArray(value) ? value.filter((id): id is number => typeof id === "number") : []);
  const strings = (value: unknown) => (Array.isArray(value) ? value.filter((s): s is string => typeof s === "string") : []);
  return {
    reason: e.reason,
    nodeIds: ids(e.node_ids),
    edgeIds: ids(e.edge_ids),
    edgeNames: strings(e.edge_names),
    eraNames: strings(e.era_names),
    renameNames: strings(e.rename_names),
  };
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
// by its name (source, predicate, target), each Era and rename by its name. Every row carries the badge.
export function blockedRows(refusal: CalendarRefusal, nodeTitles: Map<number, string>): { key: string; text: string }[] {
  const nodes = refusal.nodeIds.map((id) => {
    const title = nodeTitles.get(id);
    return { key: `node-${id}`, text: `${title ? `Node: ${title}` : `Node ${id}`} ${BADGE}` };
  });
  const edges = refusal.edgeIds.map((id, i) => {
    const name = refusal.edgeNames[i];
    return { key: `edge-${id}`, text: `Edge: ${name ?? `${id}`} ${BADGE}` };
  });
  const eras = refusal.eraNames.map((name) => ({ key: `era-${name}`, text: `Era: ${name} ${BADGE}` }));
  const renames = refusal.renameNames.map((name) => ({ key: `rename-${name}`, text: `Rename: ${name} ${BADGE}` }));
  return [...nodes, ...edges, ...eras, ...renames];
}

// The Node ids a calendar refusal marks on the canvas and in the Node list. Empty when there is no refusal.
export function blockedNodeIds(refusal: CalendarRefusal | null): Set<number> {
  return new Set(refusal ? refusal.nodeIds : []);
}

// The Edge ids a calendar refusal marks in the Edge list. Empty when there is no refusal.
export function blockedEdgeIds(refusal: CalendarRefusal | null): Set<number> {
  return new Set(refusal ? refusal.edgeIds : []);
}
