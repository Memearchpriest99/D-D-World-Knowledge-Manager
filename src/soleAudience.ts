// The sole-Audience delete refusal (ADR 0028): the Edges a Node's deletion would leave unknown to anyone else, as the
// engine's sole_audience refusal names them. Pure logic: no React, no invoke, so node --test can pin it.

export interface SoleAudienceRefusal {
  name: string;
  count: number;
  // The blocking Edges, in the order of edgeNames.
  edgeIds: number[];
  // Each blocking Edge as "Source —predicate→ Target".
  edgeNames: string[];
  // The engine's message, which names those Edges.
  message: string;
}

// The badge that marks a listed Edge, so the cue is text and not colour alone.
const BADGE = "[Blocks delete]";

// The refusal the engine sent, or null for any other error.
export function soleAudienceRefusal(error: unknown): SoleAudienceRefusal | null {
  if (typeof error !== "object" || error === null) return null;
  const e = error as {
    kind?: unknown;
    name?: unknown;
    count?: unknown;
    edge_ids?: unknown;
    edge_names?: unknown;
    message?: unknown;
  };
  if (e.kind !== "sole_audience" || typeof e.name !== "string" || typeof e.count !== "number") return null;
  const ids = Array.isArray(e.edge_ids) ? e.edge_ids.filter((id): id is number => typeof id === "number") : [];
  const names = Array.isArray(e.edge_names) ? e.edge_names.filter((s): s is string => typeof s === "string") : [];
  return {
    name: e.name,
    count: e.count,
    edgeIds: ids,
    edgeNames: names,
    message: typeof e.message === "string" ? e.message : "",
  };
}

// The text the DM reads for a refused delete: the engine's message, which names the Edges. Other refusals keep their text.
export function soleAudienceText(error: unknown): string {
  const refusal = soleAudienceRefusal(error);
  if (refusal) return refusal.message;
  if (typeof error === "object" && error !== null) {
    const e = error as { kind?: unknown; message?: unknown };
    if (e.kind === "message" && typeof e.message === "string") return e.message;
  }
  return String(error);
}

// One row per blocking Edge, each named and badged.
export function soleAudienceRows(refusal: SoleAudienceRefusal): { key: string; text: string }[] {
  return refusal.edgeIds.map((id, i) => ({
    key: `edge-${id}`,
    text: `Edge: ${refusal.edgeNames[i] ?? `${id}`} ${BADGE}`,
  }));
}

// The Edge ids a sole-Audience refusal marks in the Edge list. Empty when there is no refusal.
export function soleAudienceEdgeIds(refusal: SoleAudienceRefusal | null): Set<number> {
  return new Set(refusal ? refusal.edgeIds : []);
}
