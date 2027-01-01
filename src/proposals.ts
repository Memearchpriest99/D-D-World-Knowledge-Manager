// Session Log proposals (ticket 29): the wire shapes the World Engine returns and the pure rules the
// Proposals section uses. No DOM or Tauri imports, so these run under node --test.
import type { AudienceNode } from "./audiences.ts";
import {
  contentOf,
  isComplete,
  isPublic,
  sameKnownBy,
  withKnower,
  withScope,
  type KnownBy,
  type KnownByContent,
} from "./knownBy.ts";
import { publicMentionWarning } from "./secretNodes.ts";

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
  // Who the Edge starts as known by: what both ends share (ADR 0034, amendment of 2026-12-30).
  knownBy: KnownBy;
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

// A Node as the Session Log rules read it: its title and its Known by (from list_nodes). Known by is null only in an
// answer for an Audience, which the review never gets.
export interface KnownByNode {
  id: number;
  title: string;
  known_by: KnownBy | null;
}

export const EVENT_KNOWN_BY_NOTE =
  "On: the Event is known to those who know this Session Log, and hidden if the log is. Off: everyone knows the Event.";

// The review's warning when a line of the Session Log names a Node that is not Public. A secret log gives none.
export function sessionLogWarning(
  session: { known_by: KnownBy | null; traits: string[] },
  nodes: KnownByNode[],
): string | null {
  return publicMentionWarning(session.traits.join("\n"), { known_by: session.known_by }, nodes, null);
}

// The create_historical_event arguments: the title trimmed (null when blank, so the log's own is used), and the log's
// Known by kept only when the log is not Public and the switch is on.
export function createEventArgs(session: { id: number; known_by: KnownBy | null }, title: string, keepKnownBy: boolean) {
  const named = title.trim();
  return {
    sessionNodeId: session.id,
    title: named === "" ? null : named,
    keepKnownBy: !isPublic(session.known_by) && keepKnownBy,
  };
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
  // The Known by the notes narrow the start to, when they name an Audience; null when they name none (ADR 0034).
  namedKnownBy: NamedKnownBy | null;
}

// An Audience the notes name, applied to the start of a suggested Edge (ADR 0034). `from` is the start it narrowed.
export interface NamedKnownBy {
  from: KnownBy;
  knownBy: KnownBy;
  // The title of a Node no one has yet: a knower the Accept makes as a Stub. Null when a Node has the title.
  newKnower: string | null;
}

// Stands for a knower no Node has yet, in the row's field only. It is never sent to the engine.
export const NEW_KNOWER_ID = -1;

// The Known by of a new-Edge row as the field shows it, with the title of a new knower when one is ticked or offered.
export interface RowKnownBy {
  content: KnownByContent;
  newKnower: string | null;
}

// The row's starting choice: the engine's start, with the notes' Audience when it still applies. The Audience applies
// only while the start is the one it was narrowed from; if an end changed since the model answered, it does not.
export function startingKnownBy(start: KnownBy, named: NamedKnownBy | null): RowKnownBy {
  if (named === null || !sameKnownBy(named.from, start)) return { content: contentOf(start), newKnower: null };
  const content = contentOf(named.knownBy);
  if (named.newKnower === null) return { content, newKnower: null };
  return { content: withKnower(content, NEW_KNOWER_ID), newKnower: named.newKnower };
}

// The row's choice checked against the World as it is now. A new knower that a Node has become is that Node. A knower
// that is gone is left out, and with none left the choice is Nobody. An unfinished choice is kept as it is.
export function currentKnownBy(row: RowKnownBy, nodes: AudienceNode[]): RowKnownBy {
  const { content, newKnower } = row;
  const title = newKnower?.toLowerCase();
  const made = title === undefined ? [] : nodes.filter((n) => n.title.toLowerCase() === title).map((n) => n.id);
  const left = made.length > 0 ? null : newKnower;
  if (content.knowerIds.length === 0) return { content, newKnower: left };
  const there = new Set(nodes.map((n) => n.id));
  const ids = content.knowerIds.flatMap((id) => {
    if (id === NEW_KNOWER_ID) return left === null ? made : [id];
    return there.has(id) ? [id] : [];
  });
  if (ids.length === 0) return { content: withScope(content, "nobody"), newKnower: left };
  return { content: { ...content, knowerIds: [...new Set(ids)].sort((a, b) => a - b) }, newKnower: left };
}

// The Nodes the field offers as knowers: a new knower first, when one is named, then the World's Nodes.
export function knowerChoices(nodes: AudienceNode[], newKnower: string | null): AudienceNode[] {
  if (newKnower === null) return nodes;
  return [{ id: NEW_KNOWER_ID, title: `${newKnower} (new Stub)` }, ...nodes];
}

// Accept is enabled once the DM has typed a Predicate and the choice is complete (Only these has a knower).
export function canAccept(predicate: string, content: KnownByContent): boolean {
  return predicate.trim() !== "" && isComplete(content);
}

// The accept_session_edge_known_by arguments for a new-Edge row: exactly what the row shows. The new knower goes by its
// title, and only while it is ticked; the id that stands for it is never sent.
export function acceptEdgeArgs(draft: EdgeDraft, predicate: string, row: RowKnownBy) {
  const { content, newKnower } = row;
  const newTicked = content.knowerIds.includes(NEW_KNOWER_ID);
  return {
    source: draft.sourceId,
    target: draft.targetId,
    predicate: predicate.trim(),
    knownBy: { ...content, knowerIds: content.knowerIds.filter((id) => id !== NEW_KNOWER_ID) },
    newKnower: newTicked ? newKnower : null,
  };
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

export function aiSuggestionsMessage(s: AiSessionSuggestions): string {
  if (s.predicates.length === 0 && s.flips.length === 0) return "AI had no suggestions.";
  return `AI suggested ${plural(s.predicates.length, "Predicate", "Predicates")} and ${plural(s.flips.length, "Edge", "Edges")} to end.`;
}
