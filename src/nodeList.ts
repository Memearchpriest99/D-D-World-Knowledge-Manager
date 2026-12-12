// What the Node list shows under the merged search (ticket 03): the Label chip, the query, the search mode and the
// results of each search, plus the empty message and the notices that apply. Pure logic: no React and no invoke,
// so node --test can pin it. The World Engine finds the matches; this file only decides what the DM sees.
import type { LoreSearchResult } from "./loreIndex";

export type SearchMode = "title" | "meaning";

/** The most matches the engine returns for one search by meaning (crates/embeddings/src/search.rs SEARCH_LIMIT). */
export const MEANING_LIMIT = 10;

/** The Node fields the list shows. Stub is optional because a search by meaning does not say it. */
export interface ListNode {
  id: number;
  title: string;
  hook: string;
  stub?: boolean;
  /** Cosine similarity for a result of a search by meaning; absent or null otherwise. */
  score?: number | null;
  labels: { id: number; name: string }[];
}

/** The title matches for one query and one Label chip, as the engine returned them (the engine applies the chip). */
export interface TitleSearch {
  query: string;
  labelId: number | null;
  hits: ListNode[];
}

/** The result of one search by meaning, for the query that was submitted with Enter. */
export interface MeaningSearch {
  query: string;
  result: LoreSearchResult;
}

export interface NodeListInput {
  /** Every Node in the World. */
  nodes: ListNode[];
  /** The Label chip that is on, or null for all Nodes. */
  labelId: number | null;
  /** What the DM typed in the search field. */
  query: string;
  mode: SearchMode;
  titleSearch: TitleSearch | null;
  meaningSearch: MeaningSearch | null;
}

export interface Notice {
  kind: "fallback" | "secrets" | "truncated";
  text: string;
}

export interface NodeListView {
  rows: ListNode[];
  /** True while the query is non-empty: the list shows results instead of the Nodes. */
  showingResults: boolean;
  /** The line shown instead of rows, or null when there is nothing to say. */
  emptyMessage: string | null;
  notices: Notice[];
}

// The notice above results that came from the keyword fallback, or null for a search by meaning.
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

const SECRETS_NOTICE = "These results searched DM Secrets too.";
const TRUNCATED_NOTICE = `Search by meaning returns at most ${MEANING_LIMIT} matches, and the Label filter only applies to those. Other matches with this Label may be missing.`;

function withLabel(rows: ListNode[], labelId: number | null): ListNode[] {
  return labelId === null ? rows : rows.filter((row) => row.labels.some((l) => l.id === labelId));
}

/** The Label filter after a refresh: a chip for a Label that no longer exists (an undone creation) is cleared. */
export function keepLabelFilter(labelId: number | null, labels: { id: number }[]): number | null {
  return labelId !== null && labels.some((l) => l.id === labelId) ? labelId : null;
}

/** The rows, empty message and notices for the Node list, given the chip, the query, the mode and the results. */
export function nodeListView(input: NodeListInput): NodeListView {
  const query = input.query.trim();
  const { labelId } = input;

  if (query === "") {
    const rows = withLabel(input.nodes, labelId);
    const emptyMessage =
      rows.length > 0 ? null : labelId === null ? "No Nodes yet." : "No Nodes with this Label.";
    return { rows, showingResults: false, emptyMessage, notices: [] };
  }

  if (input.mode === "title") {
    // Results for an older query or another Label chip are not shown: the list waits for the engine's answer to this one.
    if (input.titleSearch === null || input.titleSearch.query.trim() !== query || input.titleSearch.labelId !== labelId) {
      return { rows: [], showingResults: true, emptyMessage: null, notices: [] };
    }
    const rows = withLabel(input.titleSearch.hits, labelId);
    return {
      rows,
      showingResults: true,
      emptyMessage: rows.length > 0 ? null : "No Nodes match.",
      notices: [],
    };
  }

  // Meaning mode: results exist only for the query that was submitted with Enter.
  if (input.meaningSearch === null || input.meaningSearch.query.trim() !== query) {
    return {
      rows: [],
      showingResults: true,
      emptyMessage: "Press Enter to search by meaning.",
      notices: [],
    };
  }
  const { result } = input.meaningSearch;
  const rows = withLabel(result.hits, labelId);
  const notices: Notice[] = [];
  const fallback = fallbackNotice(result);
  if (fallback !== null) notices.push({ kind: "fallback", text: fallback });
  if (result.includeSecrets) notices.push({ kind: "secrets", text: SECRETS_NOTICE });
  // The engine cannot filter by Label, so the chip applies to its top matches only: say so when it may have cut some.
  if (labelId !== null && result.hits.length >= MEANING_LIMIT) notices.push({ kind: "truncated", text: TRUNCATED_NOTICE });
  return {
    rows,
    showingResults: true,
    emptyMessage: rows.length > 0 ? null : "Nothing in this World matches.",
    notices,
  };
}
