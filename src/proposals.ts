// Session Log proposals (ticket 29): the wire shapes the World Engine returns and the pure rules the
// Proposals section uses. No DOM or Tauri imports, so these run under node --test.

// The World Engine's session proposals view, camelCase as the Tauri command returns it. The engine decides
// every rule in it (the count, the rows, the groups, the plain text); the panel only shows it.
export interface SessionProposals {
  sessionNodeId: number;
  // What the Proposals heading shows.
  count: number;
  // True when there is a new-Edge or end-Edge row (not counting the conversion). The AI gating reads it.
  hasEdgeCandidates: boolean;
  newEdges: NewEdgeProposal[];
  endEdgeGroups: EndEdgeGroup[];
  convert: ConvertProposal | null;
}

export interface NewEdgeProposal {
  fingerprint: string;
  sourceId: number;
  sourceTitle: string;
  targetId: number;
  targetTitle: string;
  suggestedPredicates: string[];
  // Every bullet that mentions the pair, in bullet order, as plain text.
  evidence: ProposalEvidence[];
}

export interface ProposalEvidence {
  bulletIndex: number;
  bulletText: string;
}

export interface EndEdgeGroup {
  nodeId: number;
  nodeTitle: string;
  // The Edge ids of rows, each once: what Mark All Past ends.
  edgeIds: number[];
  rows: EndEdgeProposal[];
}

export interface EndEdgeProposal {
  edgeId: number;
  // The Edge's line in its own direction, built by the engine.
  line: string;
  certainty: "canon" | "rumor";
  // Every fingerprint that raised this Edge. Dismissing the row hides all of them.
  fingerprints: string[];
}

export interface ConvertProposal {
  fingerprint: string;
  title: string;
  mentionedCount: number;
}

// The two ends of a new-Edge proposal as the row shows them. The first is the source.
export interface EdgeDraft {
  sourceId: number;
  sourceTitle: string;
  targetId: number;
  targetTitle: string;
}

// The row's direction swapped: the source becomes the target and the other way round.
export function swapDirection(draft: EdgeDraft): EdgeDraft {
  return {
    sourceId: draft.targetId,
    sourceTitle: draft.targetTitle,
    targetId: draft.sourceId,
    targetTitle: draft.sourceTitle,
  };
}

// The create_edge arguments for accepting a new-Edge row: a plain Edge (not containment).
// Time State and Certainty take the engine defaults, current and canon.
export function createEdgeArgs(draft: EdgeDraft, predicate: string) {
  return { source: draft.sourceId, target: draft.targetId, predicate: predicate.trim(), containment: false };
}

// Accept is enabled only once the DM has typed or picked a Predicate.
export function canAccept(predicate: string): boolean {
  return predicate.trim() !== "";
}

export function edgeCreatedMessage(sourceTitle: string, predicate: string, targetTitle: string): string {
  return `Edge created: ${sourceTitle} ${predicate.trim()} ${targetTitle}`;
}

export function markedPastMessage(count: number): string {
  return count === 1 ? "Marked 1 Edge past" : `Marked ${count} Edges past`;
}

export function historicalEventMessage(title: string): string {
  return `Historical Event created: ${title}`;
}

// Model-assisted Session Log Proposals (ticket 09): the model's suggestions for the candidates above, as the
// ai_session_proposals command returns them. Every item is AI-suggested; the DM accepts or rejects each one.
export interface AiPredicateSuggestion {
  // The new-Edge candidates (one per bullet) this suggestion is for.
  fingerprints: string[];
  sourceId: number;
  sourceTitle: string;
  targetId: number;
  targetTitle: string;
  predicate: string;
  // The Audience title the notes name, shown in an editable field before the DM accepts; null when none.
  audience: string | null;
}

export interface AiFlipSuggestion {
  // The end-Edge candidates this suggestion is for.
  fingerprints: string[];
  edgeId: number;
}

export interface AiSessionSuggestions {
  sessionNodeId: number;
  predicates: AiPredicateSuggestion[];
  flips: AiFlipSuggestion[];
}

const isRejected = (fingerprints: string[], rejected: Set<string>) => fingerprints.some((f) => rejected.has(f));

// The AI Predicate for a new-Edge row, unless the DM rejected it.
export function aiPredicateFor(
  suggestions: AiSessionSuggestions | null,
  fingerprint: string,
  rejected: Set<string>,
): AiPredicateSuggestion | null {
  const found = suggestions?.predicates.find((s) => s.fingerprints.includes(fingerprint));
  return found && !isRejected(found.fingerprints, rejected) ? found : null;
}

// The AI flip for an end-Edge row, unless the DM rejected it.
export function aiFlipFor(
  suggestions: AiSessionSuggestions | null,
  edgeId: number,
  rejected: Set<string>,
): AiFlipSuggestion | null {
  const found = suggestions?.flips.find((s) => s.edgeId === edgeId);
  return found && !isRejected(found.fingerprints, rejected) ? found : null;
}

// The suggested Edge as a sentence, in the model's direction.
export function aiEdgeLine(s: AiPredicateSuggestion): string {
  return `${s.sourceTitle} ${s.predicate} ${s.targetTitle}`;
}

// "Suggest with AI" shows only when AI is on and there is an Edge candidate for the model to annotate.
// Without AI the section is exactly the mention-based one.
export function canAskAi(aiState: string | null, proposals: SessionProposals | null): boolean {
  if (aiState !== "ready" || !proposals) return false;
  return proposals.hasEdgeCandidates;
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

// The accept_session_edge arguments for an AI-suggested Edge: the review's Audience field, trimmed, or null when
// the DM cleared it (or never had one). A blank field makes a plain Edge, as the mention-based row does.
export function acceptSessionEdgeArgs(draft: EdgeDraft, predicate: string, audience: string) {
  const named = audience.trim();
  return {
    source: draft.sourceId,
    target: draft.targetId,
    predicate: predicate.trim(),
    audience: named === "" ? null : named,
  };
}

export function aiSuggestionsMessage(s: AiSessionSuggestions): string {
  if (s.predicates.length === 0 && s.flips.length === 0) return "AI had no suggestions.";
  return `AI suggested ${plural(s.predicates.length, "Predicate", "Predicates")} and ${plural(s.flips.length, "Edge", "Edges")} to end.`;
}
