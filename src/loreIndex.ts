// Words for lore search (ticket 04): the search index progress line and the keyword-fallback notice. The
// shell sends structured values (crates/embeddings); this file turns them into what the DM reads.
import type { LabelData } from "./Nodes";

/** The open World's search index, as the "embedding-progress" event and embedding_status send it. */
export interface IndexProgress {
  world: string;
  nodes: number;
  embedded: number;
  backfilling: boolean;
  aiReady: boolean;
}

export type FallbackReason = "aiUnavailable" | "notIndexed";

export interface LoreHit {
  id: number;
  title: string;
  hook: string;
  labels: LabelData[];
  /** Cosine similarity for a search by meaning; null for a keyword match. */
  score: number | null;
}

export interface LoreSearchResult {
  mode: "semantic" | "keyword";
  fallback: FallbackReason | null;
  includeSecrets: boolean;
  hits: LoreHit[];
}

function nodes(n: number): string {
  return n === 1 ? "1 Node" : `${n} Nodes`;
}

/** The progress for this World, or null when the progress is about another World (or there is none yet). */
export function progressFor(progress: IndexProgress | null, worldPath: string): IndexProgress | null {
  return progress && progress.world === worldPath ? progress : null;
}

/** The search index line under the lore search box. */
export function indexText(progress: IndexProgress | null): string {
  if (!progress) return "Checking the search index…";
  if (!progress.aiReady) {
    return "Search by meaning is off while AI is off. Searches use keywords in titles and hooks.";
  }
  if (progress.backfilling) {
    return `Indexing lore for search: ${progress.embedded} of ${nodes(progress.nodes)}`;
  }
  if (progress.embedded >= progress.nodes) {
    return `Search by meaning is ready: ${nodes(progress.nodes)} indexed.`;
  }
  return `Search by meaning covers ${progress.embedded} of ${nodes(progress.nodes)}. Edits are indexed a few seconds after you stop typing.`;
}

/** The notice above results that came from the keyword fallback, or null for a search by meaning. */
export function fallbackNotice(result: LoreSearchResult): string | null {
  switch (result.fallback) {
    case "aiUnavailable":
      return "AI is off, so these are keyword matches in titles and hooks, not a search by meaning.";
    case "notIndexed":
      return "The lore is not indexed yet, so these are keyword matches in titles and hooks.";
    default:
      return null;
  }
}

/** How closely a result matched, as a percentage, for a search by meaning. */
export function matchText(hit: LoreHit): string | null {
  return hit.score === null ? null : `${Math.round(Math.max(0, Math.min(1, hit.score)) * 100)}% match`;
}
