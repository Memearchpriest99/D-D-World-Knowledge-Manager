// Who knows a name in the picker (ADR 0028, ticket 01, and ADR 0034). Pure: no DOM, no Tauri. The engine decides who
// knows an Edge; this module works out the picker's choices and the Edges list's words for it.
import { knownByWho, levelBadge, type KnownBy } from "./knownBy.ts";

/** A Node named as an Audience, as the engine returns it. Only the fields the picker needs. */
export interface AudienceNode {
  id: number;
  title: string;
}

/** How many Nodes the picker lists at most, so a large World stays usable. Selected Nodes always show. */
export const PICKER_LIMIT = 50;

/** The line that says which secrets a secret link's Known by comes from, or that none names the link now. */
function sourceSentence(secrets: string[]): string {
  if (secrets.length === 0) return "Its Known by comes from its secret, and no secret names it now.";
  if (secrets.length === 1) return `Its Known by comes from its secret: ${secrets[0]}.`;
  return `Its Known by comes from its secrets: ${secrets.join(", ")}.`;
}

/**
 * What the Edges list says about who knows an Edge (ADR 0034). A secret link has its secret's badge, its knowers as text
 * with nobody to pick, and the secrets it comes from (`secrets`, named by the engine). Nobody is never everyone. An
 * ordinary Edge has its engine level as a badge, none when it is Public, and its Known by field.
 */
export function edgeKnownBy(
  edge: { secret: boolean },
  known: KnownBy,
  secrets: string[] = [],
): { badge: string | null; knowers: string | null; editable: boolean; source: string | null } {
  if (!edge.secret) return { badge: levelBadge(known.level), knowers: null, editable: true, source: null };
  return {
    badge: "Known by its secret",
    knowers: knownByWho(known),
    editable: false,
    source: sourceSentence(secrets),
  };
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
