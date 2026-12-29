// Audiences on Edges (ADR 0028, ticket 01). Pure: no DOM, no Tauri. The engine decides who knows an Edge; this module
// reads the engine's batch into a lookup, words the badge, and works out the picker's choices.

/** A Node named as an Audience, as the engine returns it. Only the fields the picker needs. */
export interface AudienceNode {
  id: number;
  title: string;
}

/** One Edge that has Audiences, as the engine returns it in a single batch for a Node's Edges. */
export interface EdgeAudiences {
  edgeId: number;
  audiences: AudienceNode[];
}

/** How many Nodes the picker lists at most, so a large World stays usable. Selected Nodes always show. */
export const PICKER_LIMIT = 50;

/** The batch keyed by Edge id, so each Edge row finds its own Audiences. An Edge absent here is known to everyone. */
export function audiencesById(list: EdgeAudiences[]): Map<number, AudienceNode[]> {
  return new Map(list.map((entry) => [entry.edgeId, entry.audiences]));
}

/** The badge text for an Edge with Audiences, or null when it is known to everyone. */
export function knownByBadge(audiences: AudienceNode[]): string | null {
  if (audiences.length === 0) return null;
  if (audiences.length === 1) return `Known by ${audiences[0].title}`;
  return `Known by ${audiences.length} Nodes`;
}

/**
 * What the Edges list says about who knows an Edge (ADR 0034). A secret link has its secret's badge and its knowers as
 * text, with nobody to pick, and an empty list is nobody, never everyone. An ordinary Edge keeps its badge and its picker.
 */
export function edgeKnownBy(
  edge: { secret: boolean },
  audiences: AudienceNode[],
): { badge: string | null; knowers: string | null; editable: boolean } {
  if (!edge.secret) return { badge: knownByBadge(audiences), knowers: null, editable: true };
  const knowers =
    audiences.length === 0
      ? "Known by nobody in the World. Only you know this."
      : `Known by ${audiences.map((a) => a.title).join(", ")}.`;
  return { badge: "Known by its secret", knowers, editable: false };
}

/** The sentence under the picker: who knows the Edge, or that everyone does. */
export function knownBySummary(audiences: AudienceNode[]): string {
  if (audiences.length === 0) return "Known to everyone. Pick Nodes to limit who knows it.";
  return `Known by ${audiences.map((a) => a.title).join(", ")}.`;
}

/** The Audience ids after one Node is checked or unchecked: sorted, each id once. */
export function toggleAudience(selected: number[], id: number): number[] {
  const next = selected.includes(id) ? selected.filter((x) => x !== id) : [...selected, id];
  return [...new Set(next)].sort((a, b) => a - b);
}

/**
 * The Nodes the picker lists: the selected ones first (in the order given), then the rest whose title contains the
 * query, ignoring case, until the limit. The selected Nodes are never cut off by the limit.
 */
export function pickerChoices(
  nodes: AudienceNode[],
  selected: number[],
  query: string,
  limit: number = PICKER_LIMIT,
): AudienceNode[] {
  const needle = query.trim().toLowerCase();
  const chosen = selected
    .map((id) => nodes.find((n) => n.id === id))
    .filter((n): n is AudienceNode => n !== undefined);
  const rest = nodes.filter(
    (n) => !selected.includes(n.id) && (needle === "" || n.title.toLowerCase().includes(needle)),
  );
  return [...chosen, ...rest.slice(0, Math.max(0, limit - chosen.length))];
}

/** The picker's search field name. `subject` names what is picked for, such as "edge 7" or "secret 2". */
export function findNodeName(subject: string): string {
  return `Find a Node for Known by, ${subject}`;
}

/** A Node's checkbox name in the picker. `subject` as in findNodeName. */
export function knowsName(title: string, subject: string): string {
  return `${title} knows ${subject}`;
}
