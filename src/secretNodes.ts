// Secret Nodes in the UI (ADR 0034, secrets-and-knowers ticket 04). Pure: no DOM or Tauri, so node --test can pin it.
// The engine decides what an Audience may see, but the canvas, the card and the Timeline read unfiltered lists, so they
// apply the same rule here: a secret Node is hidden from an Audience that is not on its Known by list. An empty list
// means nobody. Filtering here changes what is drawn, never what is saved.
import type { AudienceNode } from "./audiences";
import type { ViewAs } from "./viewAs";

export const SECRET_NODE_NOTE = "Hidden from everyone except those who know it.";

/** The part of a Node these rules read. */
export interface SecretNodeLike {
  id: number;
  title: string;
  secret: boolean;
  knowers: AudienceNode[];
}

/** A Node's title on the DM's canvas: a secret Node says so in words, so it is told apart from a public one. */
export function canvasTitle(node: { title: string; secret: boolean }): string {
  return node.secret ? `${node.title} (secret)` : node.title;
}

/** Whether the Audience does not see this Node: it is secret and the Audience is not on its list. */
export function hiddenFromView(node: Pick<SecretNodeLike, "secret" | "knowers">, viewer: number): boolean {
  return node.secret && !node.knowers.some((k) => k.id === viewer);
}

/** The Nodes an Audience sees, in the order given. With no Audience (the DM) every Node is shown. */
export function nodesInView<T extends Pick<SecretNodeLike, "secret" | "knowers">>(nodes: T[], viewer: ViewAs): T[] {
  return viewer === null ? nodes : nodes.filter((n) => !hiddenFromView(n, viewer));
}

/** The ids of the Nodes an Audience does not see, in the order given. Empty with no Audience. */
export function hiddenNodeIds(nodes: SecretNodeLike[], viewer: ViewAs): Set<number> {
  if (viewer === null) return new Set();
  return new Set(nodes.filter((n) => hiddenFromView(n, viewer)).map((n) => n.id));
}

/** The secrets of a card an Audience knows. The card keeps every row; only the drawn rows are filtered. */
export function secretsInView<T extends { knowers: AudienceNode[] }>(rows: T[], viewer: ViewAs): T[] {
  return viewer === null ? rows : rows.filter((r) => r.knowers.some((k) => k.id === viewer));
}

/** Whether a Known by list is drawn. It never is during View as, so no list of who knows what is shown to an Audience. */
export function showsKnownBy(viewer: ViewAs): boolean {
  return viewer === null;
}

/** The Edges an Audience sees: those whose other end is not hidden from it. */
export function edgesInView<T extends { other_id: number }>(edges: T[], hidden: Set<number>): T[] {
  return edges.filter((e) => !hidden.has(e.other_id));
}

/** The Edges a card draws for an Audience: none to a hidden Node, and none whose own Known by list leaves it out.
 * An Edge with no list (or an empty one) is for everyone. With no Audience (the DM) every Edge is drawn. While the
 * lists are unread (null) an Audience sees none. Filtering here changes what is drawn, never what is saved. */
export function cardEdgesInView<T extends { id: number; other_id: number }>(
  edges: T[],
  audiences: Map<number, AudienceNode[]> | null,
  hidden: Set<number>,
  viewer: ViewAs,
): T[] {
  if (viewer === null) return edges;
  if (audiences === null) return [];
  return edges.filter((e) => {
    if (hidden.has(e.other_id)) return false;
    const list = audiences.get(e.id) ?? [];
    return list.length === 0 || list.some((k) => k.id === viewer);
  });
}

/** The dated Nodes an Audience may place: those it does not see are left out, so they stretch neither the axis nor an Era.
 * A dated entry with no Node in the list is left out for an Audience, and kept for the DM. */
export function datedInView<T extends { nodeId: number }>(
  dated: T[],
  nodes: Pick<SecretNodeLike, "id" | "secret" | "knowers">[],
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
