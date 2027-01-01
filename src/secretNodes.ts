// Nodes that are not Public, in the UI (ADR 0034, secrets-and-knowers ticket 04; known-by ticket 06). Pure: no DOM or Tauri, so node
// --test can pin it. The engine decides what an Audience may see, but the canvas, the card and the Timeline read unfiltered
// lists, so they apply the same rule here: a Node is hidden from an Audience that does not know it. A Node whose Known by
// is not said is hidden too, never taken as public. Filtering here changes what is drawn, never what is saved.
import type { ViewAs } from "./viewAs";
import { HAS_SECRETS, holdsSecrets } from "./secrets.ts";
import { isPublic, knownTo, levelBadge, type KnownBy, type KnownByLevel } from "./knownBy.ts";

/** The part of a Node these rules read. */
export interface SecretNodeLike {
  id: number;
  title: string;
  known_by: KnownBy | null;
}

/**
 * A Node's title on a canvas: a Node that is not Public says its level in words, in the DM's view and in View as alike,
 * since a level names nobody. A Node with a secret says "has secrets" (ticket 08), for the DM alone. Both marks can
 * show together.
 */
export function canvasTitle(node: { title: string; level: KnownByLevel; secrets?: readonly unknown[] }, viewer?: ViewAs): string {
  const marks = [levelBadge(node.level) ?? "", viewer === null && holdsSecrets(node) ? HAS_SECRETS : ""].filter((m) => m !== "");
  return marks.length === 0 ? node.title : `${node.title} (${marks.map((m) => m.toLowerCase()).join(", ")})`;
}

/** The canvas class of a Node that is not Public, in the DM's view and in View as. One style for the three levels: the words tell them apart. */
export function levelClass(node: { level: KnownByLevel }): string {
  return levelBadge(node.level) !== null ? "not-public" : "";
}

/** The legend line of the dotted outline on a canvas. */
export const NODE_LEVEL_LEGEND = "Dotted outline, with the level in brackets: a Node not known to everyone";

/** Whether the Audience does not see this Node: it does not know it, or the engine did not say who does (null). */
export function hiddenFromView(node: Pick<SecretNodeLike, "known_by">, viewer: number): boolean {
  return node.known_by === null || !knownTo(node.known_by, viewer);
}

/** The Nodes an Audience sees, in the order given. With no Audience (the DM) every Node is shown. */
export function nodesInView<T extends Pick<SecretNodeLike, "known_by">>(nodes: T[], viewer: ViewAs): T[] {
  return viewer === null ? nodes : nodes.filter((n) => !hiddenFromView(n, viewer));
}

/** The secrets of a card an Audience knows. The card keeps every row; only the drawn rows are filtered. */
export function secretsInView<T extends { knownBy: Omit<KnownBy, "level"> }>(rows: T[], viewer: ViewAs): T[] {
  return viewer === null ? rows : rows.filter((r) => knownTo(r.knownBy, viewer));
}

/** Whether a Known by list is drawn. It never is during View as, so no list of who knows what is shown to an Audience. */
export function showsKnownBy(viewer: ViewAs): boolean {
  return viewer === null;
}

/** Whether an Edge's Known by field and its knowers text are drawn: only for the DM, and only once its Audience lists are
 * read, so a click never saves over a list that was not read. The level badge does not wait for this. */
export function edgeKnownByShown(viewer: ViewAs, known: Map<number, KnownBy> | null): boolean {
  return viewer === null && known !== null;
}

/** What a card says when it draws no Edge: nothing at all when it draws some; "No Edges yet." when there are none; and
 * "No Edges in this view." when an Audience leaves them all out, without a count of what it does not know. */
export function noEdgesText(total: number, shown: number): string | null {
  if (shown > 0) return null;
  return total === 0 ? "No Edges yet." : "No Edges in this view.";
}

/** A Session Log's proposals name Nodes and Edges an Audience may not know, so they are drawn for the DM only. */
export function proposalsShown(isSessionLog: boolean, viewer: ViewAs): boolean {
  return isSessionLog && viewer === null;
}

/** The ids of the Nodes an Audience sees, from the loaded list. Empty for nobody; with no Audience every id is listed. */
export function visibleNodeIds(nodes: Pick<SecretNodeLike, "id" | "known_by">[], viewer: ViewAs): Set<number> {
  return new Set(nodesInView(nodes, viewer).map((n) => n.id));
}

/** The Edges a card draws for an Audience: only those whose other end the Audience sees (an Edge to a Node not in the
 * list is left out), and only those the Audience knows (ADR 0034). An Edge missing from the Known by map is left out for
 * an Audience, never taken as known to everyone. With no Audience (the DM) every Edge is drawn. While the Known by values
 * are unread (null) an Audience sees none. Filtering here changes what is drawn, never what is saved. */
export function cardEdgesInView<T extends { id: number; other_id: number }>(
  edges: T[],
  known: Map<number, KnownBy> | null,
  visible: Set<number>,
  viewer: ViewAs,
): T[] {
  if (viewer === null) return edges;
  if (known === null) return [];
  return edges.filter((e) => {
    if (!visible.has(e.other_id)) return false;
    const value = known.get(e.id);
    return value !== undefined && knownTo(value, viewer);
  });
}

/** The dated Nodes an Audience may place: those it does not see are left out, so they stretch neither the axis nor an Era.
 * A dated entry with no Node in the list is left out for an Audience, and kept for the DM. */
export function datedInView<T extends { nodeId: number }>(
  dated: T[],
  nodes: Pick<SecretNodeLike, "id" | "known_by">[],
  viewer: ViewAs,
): T[] {
  if (viewer === null) return dated;
  const byId = new Map(nodes.map((n) => [n.id, n]));
  return dated.filter((d) => {
    const node = byId.get(d.nodeId);
    return node !== undefined && !hiddenFromView(node, viewer);
  });
}

/** What a hidden focus says, naming the Audience but not the Node. */
export function hiddenFocusText(audienceName: string): string {
  return `${audienceName} does not know this Node.`;
}

/** The Node ids a text mentions, in the order of first mention. Read as the engine reads a mention token
 * (crates/world-engine/src/mentions.rs): `@[`, a title, `](node:`, digits, then `)`. A token that does not close is no mention. */
export function mentionedNodeIds(text: string): number[] {
  const middle = "](node:";
  const ids: number[] = [];
  let from = 0;
  for (;;) {
    const start = text.indexOf("@[", from);
    if (start < 0) break;
    const middleAt = text.indexOf(middle, start + 2);
    if (middleAt < 0) break;
    const digitsStart = middleAt + middle.length;
    const digits = /^[0-9]+/.exec(text.slice(digitsStart))?.[0] ?? "";
    const digitsEnd = digitsStart + digits.length;
    if (digits !== "" && text[digitsEnd] === ")") {
      const id = Number(digits);
      if (!ids.includes(id)) ids.push(id);
      from = digitsEnd + 1;
    } else {
      from = start + 2;
    }
  }
  return ids;
}

/** The warning under a public text (a hook or the traits) that names a Node that is not Public (ADR 0034). It names the
 * Node by its title today, and it is not shown during View as or on a card that is not Public, where none of its text is
 * public. It blocks nothing: the text saves as written. */
export function publicMentionWarning(
  text: string,
  card: { known_by: KnownBy | null },
  nodes: Pick<SecretNodeLike, "id" | "title" | "known_by">[],
  viewer: ViewAs,
): string | null {
  if (viewer !== null || !isPublic(card.known_by)) return null;
  return namesNotPublic(text, nodes);
}

/** The warning that a public text names a Node that is not Public, or null when it names none. */
function namesNotPublic(text: string, nodes: Pick<SecretNodeLike, "id" | "title" | "known_by">[]): string | null {
  const titles = mentionedNodeIds(text)
    .map((id) => nodes.find((n) => n.id === id))
    .filter((n): n is Pick<SecretNodeLike, "id" | "title" | "known_by"> => n !== undefined && !isPublic(n.known_by))
    .map((n) => n.title);
  if (titles.length === 0) return null;
  if (titles.length === 1) {
    return `This text names a Node that is not Public: ${titles[0]}. Everyone who knows this text then knows the name.`;
  }
  return `This text names Nodes that are not Public: ${titles.join(", ")}. Everyone who knows this text then knows the names.`;
}

/** The same warning under a secret that everyone knows, which is public text. It follows the scope the DM chose, so it does
 * not wait for a save. The secret's own Known by decides, not the card's. */
export function secretMentionWarning(
  row: { text: string; knownBy: Pick<KnownBy, "scope"> },
  nodes: Pick<SecretNodeLike, "id" | "title" | "known_by">[],
  viewer: ViewAs,
): string | null {
  if (viewer !== null || row.knownBy.scope !== "everyone") return null;
  return namesNotPublic(row.text, nodes);
}
