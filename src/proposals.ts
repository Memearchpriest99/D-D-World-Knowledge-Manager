// Session Log proposals (ticket 29): the wire shapes the World Engine returns and the pure rules the
// Proposals section uses. No DOM or Tauri imports, so these run under node --test.

// The World Engine's session proposals, camelCase as the Tauri command returns them.
export interface NewEdgeProposal {
  fingerprint: string;
  sourceId: number;
  sourceTitle: string;
  targetId: number;
  targetTitle: string;
  suggestedPredicates: string[];
  // Every bullet that mentions the pair, in bullet order.
  evidence: ProposalEvidence[];
}

export interface ProposalEvidence {
  bulletIndex: number;
  bulletText: string;
}

export interface EndEdgeProposal {
  fingerprint: string;
  nodeId: number;
  nodeTitle: string;
  edgeId: number;
  predicate: string;
  certainty: "canon" | "rumor";
  // Which way the Edge points relative to the mentioned Node.
  direction: "outgoing" | "incoming";
  otherId: number;
  otherTitle: string;
}

export interface BulletProposals {
  bulletIndex: number;
  bulletText: string;
  newEdges: NewEdgeProposal[];
  endEdges: EndEdgeProposal[];
}

export interface ConvertProposal {
  fingerprint: string;
  title: string;
  mentionedCount: number;
}

export interface SessionProposals {
  sessionNodeId: number;
  bullets: BulletProposals[];
  convert: ConvertProposal | null;
}

// The mention token the engine stores in a bullet: @[Title](node:ID).
const MENTION = /@\[(.*?)\]\(node:\d+\)/g;

// A bullet's text with each mention token replaced by the title it shows.
export function plainBulletText(text: string): string {
  return text.replace(MENTION, "$1");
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

// The end-Edge line for a row: the mentioned Node's view of the Edge, in the Predicate's own direction.
export function endEdgeLine(edge: EndEdgeProposal): string {
  if (edge.direction === "outgoing") return `${edge.nodeTitle} · ${edge.predicate} ${edge.otherTitle}`;
  return `${edge.otherTitle} · ${edge.predicate} ${edge.nodeTitle}`;
}

export interface EndEdgeGroup {
  nodeId: number;
  nodeTitle: string;
  // One entry per Edge, even when several bullets raised it.
  edges: EndEdgeProposal[];
}

// The end-Edge proposals grouped under the Node they were raised for, in first-seen order.
export function endEdgeGroups(edges: EndEdgeProposal[]): EndEdgeGroup[] {
  const groups = new Map<number, EndEdgeGroup>();
  for (const edge of edges) {
    let group = groups.get(edge.nodeId);
    if (!group) {
      group = { nodeId: edge.nodeId, nodeTitle: edge.nodeTitle, edges: [] };
      groups.set(edge.nodeId, group);
    }
    if (!group.edges.some((e) => e.edgeId === edge.edgeId)) group.edges.push(edge);
  }
  return [...groups.values()];
}

// The new-Edge proposals as rows: one per Node pair, in bullet order. The engine already merges the bullets
// that mention a pair into one proposal, so this only flattens the bullets that carry them.
export function newEdgeRows(proposals: SessionProposals): NewEdgeProposal[] {
  return proposals.bullets.flatMap((b) => b.newEdges);
}

// Every fingerprint that raised one Edge, across bullets: dismissing the row hides all of them.
export function fingerprintsForEdge(proposals: SessionProposals, edgeId: number): string[] {
  return proposals.bullets.flatMap((b) => b.endEdges.filter((e) => e.edgeId === edgeId).map((e) => e.fingerprint));
}

// Labels that mark a Node as a Session Log. Matching ignores case, as the engine does.
export function isSessionLog(labels: { name: string }[]): boolean {
  return labels.some((l) => l.name.toLowerCase() === "session log");
}

// The number the section heading shows: new Edges, distinct end-Edge rows and the conversion.
export function proposalCount(proposals: SessionProposals): number {
  const newEdges = proposals.bullets.reduce((n, b) => n + b.newEdges.length, 0);
  const endEdges = uniqueEdgeIds(proposals.bullets.flatMap((b) => b.endEdges)).length;
  return newEdges + endEdges + (proposals.convert ? 1 : 0);
}

// The distinct Edge ids of some end-Edge proposals, in first-seen order.
export function uniqueEdgeIds(edges: EndEdgeProposal[]): number[] {
  return [...new Set(edges.map((e) => e.edgeId))];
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
  return proposals.bullets.some((b) => b.newEdges.length > 0 || b.endEdges.length > 0);
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

export function aiSuggestionsMessage(s: AiSessionSuggestions): string {
  if (s.predicates.length === 0 && s.flips.length === 0) return "AI had no suggestions.";
  return `AI suggested ${plural(s.predicates.length, "Predicate", "Predicates")} and ${plural(s.flips.length, "Edge", "Edges")} to end.`;
}
