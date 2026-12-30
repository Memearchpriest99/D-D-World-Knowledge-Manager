// Session Log proposals (ticket 29): the wire shapes the World Engine returns and the pure rules the
// Proposals section uses. No DOM or Tauri imports, so these run under node --test.
import type { AudienceNode } from "./audiences.ts";
import { isPublic, type KnownBy as NodeKnownBy } from "./knownBy.ts";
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

// Who knows a suggested Edge with a Node that is not Public at one end: the Nodes the DM picked, or everyone (ADR 0034).
export interface KnownBy {
  audiences: AudienceNode[];
  everyone: boolean;
}

// A Node as the Session Log rules read it: its title and its Known by (from list_nodes). Known by is null only in an
// answer for an Audience, which the review never gets.
export interface KnownByNode {
  id: number;
  title: string;
  known_by: NodeKnownBy | null;
}

export const EVENT_KNOWN_BY_NOTE =
  "On: the Event is known to those who know this Session Log, and hidden if the log is. Off: everyone knows the Event.";

const NOBODY: KnownBy = { audiences: [], everyone: false };

// The Known by choice for a suggested Edge, or null when both ends are Public (nothing to choose). An end that is not in
// the loaded list may not be Public, so it counts as known to nobody. Between two Nodes that are not Public it starts
// with those who know both; with one, with that Node's knowers.
export function startingAudiences(draft: EdgeDraft, nodes: KnownByNode[]): AudienceNode[] | null {
  const ends = [draft.sourceId, draft.targetId].map((id) => nodes.find((n) => n.id === id));
  const limiting = ends.filter((n) => n === undefined || !isPublic(n.known_by));
  if (limiting.length === 0) return null;
  const lists = limiting.map((n) => n?.known_by?.knowers ?? []);
  return lists.reduce((common, list) => common.filter((k) => list.some((x) => x.id === k.id)), lists[0]);
}

// The choice in force: the DM's own once made, else the starting one. Null when there is nothing to choose.
export function currentKnownBy(choice: KnownBy | null, starting: AudienceNode[] | null): KnownBy | null {
  if (starting === null) return null;
  return choice ?? { audiences: starting, everyone: false };
}

// The DM picked these Nodes (in the order given); picking any Node takes the place of "everyone".
export function chooseAudiences(ids: number[], nodes: KnownByNode[]): KnownBy {
  const audiences = ids
    .map((id) => nodes.find((n) => n.id === id))
    .filter((n): n is KnownByNode => n !== undefined)
    .map((n) => ({ id: n.id, title: n.title }));
  return { audiences, everyone: false };
}

// Known by everyone takes the place of the picked Nodes; unticking it leaves nobody chosen.
export function chooseEveryone(on: boolean): KnownBy {
  return on ? { audiences: [], everyone: true } : { audiences: [], everyone: false };
}

// The line under the picker: who knows the Edge, or that it would otherwise be public.
export function knownByLine(knownBy: KnownBy): string {
  if (knownBy.everyone) return "Known to everyone.";
  if (knownBy.audiences.length === 0) {
    return "Pick who knows this Edge, or tick Known by everyone. The link would otherwise be public.";
  }
  return `Known by ${knownBy.audiences.map((a) => a.title).join(", ")}.`;
}

// Accept is enabled once the DM has typed or picked a Predicate, and, for a secret end, has chosen who knows the
// Edge. With no secret end (knownBy null) the Predicate alone decides.
export function canAccept(predicate: string, knownBy: KnownBy | null = null): boolean {
  if (predicate.trim() === "") return false;
  return knownBy === null || knownBy.everyone || knownBy.audiences.length > 0;
}

// The accept_session_edge_known_by arguments for a new-Edge row with a secret end.
export function acceptKnownByArgs(draft: EdgeDraft, predicate: string, knownBy: KnownBy) {
  return {
    source: draft.sourceId,
    target: draft.targetId,
    predicate: predicate.trim(),
    audienceIds: knownBy.audiences.map((a) => a.id),
    everyone: knownBy.everyone,
  };
}

// The review's warning when a line of the Session Log names a secret Node. A secret log gives none.
export function sessionLogWarning(
  session: { known_by: NodeKnownBy | null; traits: string[] },
  nodes: KnownByNode[],
): string | null {
  return publicMentionWarning(session.traits.join("\n"), { known_by: session.known_by }, nodes, null);
}

// The create_historical_event arguments: the title trimmed (null when blank, so the log's own is used), and the log's
// Known by kept only when the log is not Public and the switch is on.
export function createEventArgs(session: { id: number; known_by: NodeKnownBy | null }, title: string, keepKnownBy: boolean) {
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
