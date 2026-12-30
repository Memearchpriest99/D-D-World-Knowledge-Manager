// What the Node list shows under the merged search (ticket 03) and its filters: the Label chip, the level (known-by ticket
// 07), the has secrets filter, the query, the search mode and the results of each search, plus the empty message and the
// notices that apply. Pure logic: no React and no invoke, so node --test can pin it. The World Engine finds the matches;
// this file only decides what the DM sees.
import { levelWords, type KnownBy, type KnownByLevel } from "./knownBy.ts";
import type { LoreSearchResult } from "./loreIndex";
import type { ViewAs } from "./viewAs.ts";

export type SearchMode = "title" | "meaning";

/** The most matches the engine returns for one search by meaning (crates/embeddings/src/search.rs SEARCH_LIMIT). */
export const MEANING_LIMIT = 10;

/** The Node fields the list shows. Stub is optional because a search by meaning does not say it. */
export interface ListNode {
  id: number;
  title: string;
  hook: string;
  stub?: boolean;
  /** The Node's saved DM Secrets, when the World's Nodes carry them (the filter reads them from there). */
  secrets?: readonly unknown[];
  /** The Node's Known by, when the World's Nodes carry it (the level filter reads it from there). */
  known_by?: KnownBy | null;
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
  /** The has secrets filter (ticket 08): only Nodes holding a saved DM Secret are listed. Read from `nodes`, since a search result does not carry its secrets. */
  secretsOnly?: boolean;
  /** The level filter (known-by ticket 07): only Nodes at this level are listed, or every level when null. Read from `nodes`, since a search result does not carry its level. */
  level?: KnownByLevel | null;
  /** What the DM typed in the search field. */
  query: string;
  mode: SearchMode;
  titleSearch: TitleSearch | null;
  meaningSearch: MeaningSearch | null;
}

export interface Notice {
  kind: "fallback" | "truncated";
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

// The most matches the engine returns for one title search (crates/world-engine/src/search.rs SEARCH_LIMIT).
export const TITLE_LIMIT = 20;

/** Joins names as a list: "A", "A and B", "A, B and C". */
function joinNames(names: string[]): string {
  if (names.length <= 1) return names.join("");
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

/** The notice for a search the engine cut short: the filters that only saw what it returned, and that others may be missing. */
function cutShortNotice(head: string, names: string[]): string {
  const one = names.length === 1;
  return `${head}, and the ${joinNames(names)} ${one ? "filter" : "filters"} only ${one ? "applies" : "apply"} to those. Other matches may be missing.`;
}

function withLabel(rows: ListNode[], labelId: number | null): ListNode[] {
  return labelId === null ? rows : rows.filter((row) => row.labels.some((l) => l.id === labelId));
}

/** The Label filter after a refresh: a chip for a Label that no longer exists (an undone creation) is cleared. */
export function keepLabelFilter(labelId: number | null, labels: { id: number }[]): number | null {
  return labelId !== null && labels.some((l) => l.id === labelId) ? labelId : null;
}

/** The level filter that applies: none during View as, since the level would tell an Audience who knows what (ADR 0034). */
export function levelFilterFor(level: KnownByLevel | null, viewer: ViewAs): KnownByLevel | null {
  return viewer === null ? level : null;
}

/**
 * The level filter after a Node's card is opened: kept when the Node is at that level, else cleared. Undefined: not
 * loaded yet, so its level is not known and the filter is cleared.
 */
export function keepLevelFilter(level: KnownByLevel | null, node: { known_by?: KnownBy | null } | undefined): KnownByLevel | null {
  if (level === null || node === undefined) return null;
  return node.known_by?.level === level ? level : null;
}

/** The rows, empty message and notices for the Node list, given the chip, the filters, the query, the mode and the results. */
export function nodeListView(input: NodeListInput): NodeListView {
  const query = input.query.trim();
  const { labelId } = input;
  const level = input.level ?? null;
  const secretsOnly = input.secretsOnly === true;
  const holding = new Set(input.nodes.filter((n) => (n.secrets?.length ?? 0) > 0).map((n) => n.id));
  const levelOf = new Map(input.nodes.map((n) => [n.id, n.known_by?.level ?? null]));
  // A Node whose level is not said (null) is at no level, not even Public.
  const withLevel = (rows: ListNode[]): ListNode[] => (level === null ? rows : rows.filter((r) => levelOf.get(r.id) === level));
  const withSecrets = (rows: ListNode[]): ListNode[] => (secretsOnly ? rows.filter((r) => holding.has(r.id)) : rows);
  const narrow = (rows: ListNode[]): ListNode[] => withSecrets(withLevel(rows));
  // The filters that are on, as the empty message names them: the Label (when asked), the level and the secret text.
  const parts = (withLabelPart: boolean): string[] => [
    ...(withLabelPart && labelId !== null ? ["this Label"] : []),
    ...(level !== null ? [`the level ${levelWords(level)}`] : []),
    ...(secretsOnly ? ["a secret text"] : []),
  ];
  // The names a cut-short notice gives to the filters that saw only the engine's matches.
  const names = (withLabelName: boolean): string[] => [
    ...(withLabelName && labelId !== null ? ["Label"] : []),
    ...(level !== null ? ["level"] : []),
    ...(secretsOnly ? ["secret text"] : []),
  ];

  if (query === "") {
    const rows = narrow(withLabel(input.nodes, labelId));
    let emptyMessage: string | null = null;
    if (rows.length === 0) {
      const named = parts(true);
      emptyMessage = named.length === 0 ? "No Nodes yet." : `No Nodes with ${joinNames(named)}.`;
    }
    return { rows, showingResults: false, emptyMessage, notices: [] };
  }

  if (input.mode === "title") {
    // Results for an older query or another Label chip are not shown: the list waits for the engine's answer to this one.
    if (input.titleSearch === null || input.titleSearch.query.trim() !== query || input.titleSearch.labelId !== labelId) {
      return { rows: [], showingResults: true, emptyMessage: null, notices: [] };
    }
    const hits = input.titleSearch.hits;
    const labelled = withLabel(hits, labelId);
    const rows = narrow(labelled);
    // The engine applies the Label chip itself, so only the level and the secret text can have cut matches the filter keeps.
    const notices: Notice[] =
      (level !== null || secretsOnly) && hits.length >= TITLE_LIMIT
        ? [{ kind: "truncated", text: cutShortNotice(`Title search returns at most ${TITLE_LIMIT} matches`, names(false)) }]
        : [];
    let emptyMessage: string | null = null;
    if (rows.length === 0) {
      emptyMessage = labelled.length > 0 ? `No Nodes with ${joinNames(parts(false))} match.` : "No Nodes match.";
    }
    return { rows, showingResults: true, emptyMessage, notices };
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
  const labelled = withLabel(result.hits, labelId);
  const rows = narrow(labelled);
  const notices: Notice[] = [];
  const fallback = fallbackNotice(result);
  if (fallback !== null) notices.push({ kind: "fallback", text: fallback });
  // The engine cannot filter by Label, level or secret text, so they apply to its top matches only: say so when it may have cut some.
  if ((labelId !== null || level !== null || secretsOnly) && result.hits.length >= MEANING_LIMIT) {
    notices.push({ kind: "truncated", text: cutShortNotice(`Search by meaning returns at most ${MEANING_LIMIT} matches`, names(true)) });
  }
  let emptyMessage: string | null = null;
  if (rows.length === 0) {
    emptyMessage = labelled.length > 0 ? `No Nodes with ${joinNames(parts(false))} match.` : "Nothing in this World matches.";
  }
  return { rows, showingResults: true, emptyMessage, notices };
}
