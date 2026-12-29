// Secret Nodes in the UI (ADR 0034, secrets-and-knowers ticket 04). Pure: no DOM or Tauri, so node --test can pin it.
// The engine decides what an Audience may see, but the canvas, the card and the Timeline read unfiltered lists, so they
// apply the same rule here: a secret Node is hidden from an Audience that is not on its Known by list. An empty list
// means nobody. Filtering here changes what is drawn, never what is saved.
import type { AudienceNode } from "./audiences";
import type { ViewAs } from "./viewAs";
import { HAS_SECRETS, holdsSecrets } from "./secrets.ts";

export const SECRET_NODE_NOTE = "Hidden from everyone except those who know it.";

/** The part of a Node these rules read. */
export interface SecretNodeLike {
  id: number;
  title: string;
  secret: boolean;
  knowers: AudienceNode[];
}

/**
 * A Node's title on the DM's canvas: a secret Node says so in words, and a Node with a DM Secret says "has secrets" (ticket
 * 08). Both marks can show together. The has secrets mark is drawn only when the DM is the viewer (null), never during View
 * as and never when no viewer is named.
 */
export function canvasTitle(node: { title: string; secret: boolean; secrets?: readonly unknown[] }, viewer?: ViewAs): string {
  const marks = [node.secret ? "secret" : "", viewer === null && holdsSecrets(node) ? HAS_SECRETS : ""].filter((m) => m !== "");
  return marks.length === 0 ? node.title : `${node.title} (${marks.map((m) => m.toLowerCase()).join(", ")})`;
}

/** Whether the Audience does not see this Node: it is secret and the Audience is not on its list. */
export function hiddenFromView(node: Pick<SecretNodeLike, "secret" | "knowers">, viewer: number): boolean {
  return node.secret && !node.knowers.some((k) => k.id === viewer);
}

/** The Nodes an Audience sees, in the order given. With no Audience (the DM) every Node is shown. */
export function nodesInView<T extends Pick<SecretNodeLike, "secret" | "knowers">>(nodes: T[], viewer: ViewAs): T[] {
  return viewer === null ? nodes : nodes.filter((n) => !hiddenFromView(n, viewer));
}

/** The secrets of a card an Audience knows. The card keeps every row; only the drawn rows are filtered. */
export function secretsInView<T extends { knowers: AudienceNode[] }>(rows: T[], viewer: ViewAs): T[] {
  return viewer === null ? rows : rows.filter((r) => r.knowers.some((k) => k.id === viewer));
}

/** Whether a Known by list is drawn. It never is during View as, so no list of who knows what is shown to an Audience. */
export function showsKnownBy(viewer: ViewAs): boolean {
  return viewer === null;
}

/** Whether an Edge's badge and Known by picker are drawn: only for the DM, and only once its Audience lists are read, so
 * a click never saves over a list that was not read. */
export function edgeKnownByShown(viewer: ViewAs, audiences: Map<number, AudienceNode[]> | null): boolean {
  return viewer === null && audiences !== null;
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
export function visibleNodeIds(nodes: Pick<SecretNodeLike, "id" | "secret" | "knowers">[], viewer: ViewAs): Set<number> {
  return new Set(nodesInView(nodes, viewer).map((n) => n.id));
}

/** The Edges a card draws for an Audience: only those whose other end the Audience sees (an Edge to a Node not in the
 * list is left out). An ordinary Edge with no list (or an empty one) is for everyone. A secret link is drawn only for an
 * Audience on its list, and an empty or missing list is nobody (ADR 0034). With no Audience (the DM) every Edge is drawn.
 * While the lists are unread (null) an Audience sees none. Filtering here changes what is drawn, never what is saved. */
export function cardEdgesInView<T extends { id: number; other_id: number; secret: boolean }>(
  edges: T[],
  audiences: Map<number, AudienceNode[]> | null,
  visible: Set<number>,
  viewer: ViewAs,
): T[] {
  if (viewer === null) return edges;
  if (audiences === null) return [];
  return edges.filter((e) => {
    if (!visible.has(e.other_id)) return false;
    const list = audiences.get(e.id) ?? [];
    if (e.secret) return list.some((k) => k.id === viewer);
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

/** The warning under a public text (a hook or the traits) that names a secret Node (ADR 0034). It names the Node by its
 * title today, and it is not shown during View as or on a secret Node's own card, where none of its text is sent. It blocks
 * nothing: the text saves as written, and the title then reaches the assistant while DM Secrets are off. */
export function publicMentionWarning(
  text: string,
  card: { secret: boolean },
  nodes: Pick<SecretNodeLike, "id" | "title" | "secret">[],
  viewer: ViewAs,
): string | null {
  if (viewer !== null || card.secret) return null;
  const titles = mentionedNodeIds(text)
    .map((id) => nodes.find((n) => n.id === id))
    .filter((n): n is Pick<SecretNodeLike, "id" | "title" | "secret"> => n !== undefined && n.secret)
    .map((n) => n.title);
  if (titles.length === 0) return null;
  if (titles.length === 1) {
    return `This text names a secret Node: ${titles[0]}. The assistant can read the title even while DM Secrets are off.`;
  }
  return `This text names secret Nodes: ${titles.join(", ")}. The assistant can read their titles even while DM Secrets are off.`;
}
