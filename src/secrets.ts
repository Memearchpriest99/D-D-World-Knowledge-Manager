// DM Secrets on the index card, each with who knows it (ADR 0034). Pure: no DOM, no Tauri. The engine decides what is
// stored; this module holds the rows on screen, works out what a save sends, and merges what a save returns into the
// rows the DM is still typing in.

import type { AudienceNode } from "./audiences.ts";
import { contentOf, sameKnownBy, type KnownBy, type KnownByContent, type KnownByLevel } from "./knownBy.ts";
import type { ViewAs } from "./viewAs.ts";

/** One secret as the engine returns it: its id, its position, its text and who knows it (ADR 0034). */
export interface SecretData {
  id: number;
  nodeId: number;
  position: number;
  text: string;
  knownBy: KnownBy;
}

/**
 * One row of the card. `key` names the row on screen and never changes while the row is shown, so focus stays with
 * it. `id` is the saved secret's id, or null when the engine does not hold the row (a new one, or one whose text was
 * cleared by a save).
 */
export interface SecretRow {
  key: string;
  id: number | null;
  text: string;
  knownBy: KnownBy;
}

/** One entry of the list a save sends: its Known by is the choice, and the engine trims the text it stores. */
export interface SecretEntry {
  id: number | null;
  text: string;
  knownBy: KnownByContent;
}

/** The Known by of a new secret: nobody knows it until the DM widens it. */
const NEW_KNOWN_BY: KnownBy = { scope: "nobody", beingHidden: false, knowers: [], level: "unknown" };

export const REMOVE_SECRET_WARNING = "Older Checkpoints keep this text.";

// The engine trims with Rust, which removes the Unicode White_Space characters. JS trim() differs: it also removes
// U+FEFF and keeps U+0085. A row that one side calls blank and the other does not would shift every id after it
// when a save is merged, so blank is decided by Rust's set.
const RUST_WHITE_SPACE = /^[\t-\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]*$/;

/** Whether the text is blank, as the engine counts it (Rust's trim: a row of spaces is blank). */
export function isBlank(text: string): boolean {
  return RUST_WHITE_SPACE.test(text);
}

/**
 * The rows with the id dropped from every row whose secret the Node does not hold. Such a row was removed (an Undo,
 * or a save the Node predates), so its id would make the engine refuse the next save. With no id, the next save
 * inserts the row again with its text and knowers, and the engine deletes the secret it no longer lists.
 */
export function forgetMissingSecrets(rows: SecretRow[], held: SecretData[]): SecretRow[] {
  const ids = new Set(held.map((s) => s.id));
  return rows.map((r) => (r.id !== null && !ids.has(r.id) ? { ...r, id: null } : r));
}

/**
 * The rows the card shows for the engine's secrets, in the engine's order. A row already on screen keeps its key by
 * its id. Blank new rows on screen stay at the end, and so does a cleared row's knowers (the row keeps its key, with
 * no id, so typing in it again restores them). A row whose secret is gone is dropped.
 */
export function secretRows(saved: SecretData[], shown: SecretRow[] = []): SecretRow[] {
  const rows = saved.map((s) => {
    const onScreen = shown.find((r) => r.id === s.id);
    return {
      key: onScreen?.key ?? String(s.id),
      id: s.id,
      text: s.text,
      knownBy: s.knownBy,
    };
  });
  const kept = shown.filter(
    (r) => r.id === null && isBlank(r.text) && !rows.some((m) => m.key === r.key),
  );
  return [...rows, ...kept];
}

/** A blank row, last, known by nobody. `n` numbers the key, so each new row has its own. */
export function addSecretRow(rows: SecretRow[], n: number): SecretRow[] {
  return [...rows, { key: `new-${n}`, id: null, text: "", knownBy: NEW_KNOWN_BY }];
}

/** The rows with one row's text changed. */
export function editSecretText(rows: SecretRow[], key: string, text: string): SecretRow[] {
  return rows.map((r) => (r.key === key ? { ...r, text } : r));
}

/**
 * The level a choice means, for a row no save has answered yet (a new row, or one whose text a save cleared). Only the
 * engine says a level for a saved secret; this is the same rule as the engine's, for the one row it has not seen.
 */
function chosenLevel(content: KnownByContent): KnownByLevel {
  if (content.scope === "everyone") return "public";
  if (content.scope === "nobody") return "unknown";
  return content.beingHidden ? "secret" : "littleKnown";
}

/**
 * The rows with one row's Known by set to this choice. The knowers are named from `nodes`, lowest id first. A saved row
 * keeps its level until a save answers, since only the engine says it; a row with no id takes the level of the choice.
 * Other rows are the same objects.
 */
export function setSecretKnownBy(
  rows: SecretRow[],
  key: string,
  content: KnownByContent,
  nodes: AudienceNode[],
): SecretRow[] {
  const some = content.scope === "some";
  const knowers = some
    ? nodes.filter((n) => content.knowerIds.includes(n.id)).sort((a, b) => a.id - b.id)
    : [];
  return rows.map((r) => {
    if (r.key !== key) return r;
    const level = r.id === null ? chosenLevel(content) : r.knownBy.level;
    return { ...r, knownBy: { scope: content.scope, beingHidden: some && content.beingHidden, knowers, level } };
  });
}

/** The rows without the one with this key. */
export function removeSecretRow(rows: SecretRow[], key: string): SecretRow[] {
  return rows.filter((r) => r.key !== key);
}

/**
 * The list a save sends: every row with text, in order, with its id and its knower ids. A blank row is not sent, so a
 * new blank one saves nothing and a saved row cleared to blank is deleted by the engine.
 */
export function secretContent(rows: SecretRow[]): SecretEntry[] {
  return rows
    .filter((r) => !isBlank(r.text))
    .map((r) => ({ id: r.id, text: r.text, knownBy: contentOf(r.knownBy) }));
}

/**
 * The rows after a save, for the rows on screen now. `sent` is what the save was asked with; `saved` is the engine's
 * list in the same order as the sent rows that had text. Each row that was sent takes its id from the engine, so the
 * next save updates that secret instead of making a second one. A sent row the engine did not keep (it was blank)
 * has no id. A row not sent is left as it is. The text and knowers on screen are kept as typed.
 */
export function mergeSavedSecrets(now: SecretRow[], sent: SecretRow[], saved: SecretData[]): SecretRow[] {
  const idByKey = new Map<string, SecretData>();
  sent
    .filter((r) => !isBlank(r.text))
    .forEach((r, i) => {
      const s = saved[i];
      if (s) idByKey.set(r.key, s);
    });
  const sentByKey = new Map(sent.map((r) => [r.key, r]));
  return now.map((r) => {
    const s = idByKey.get(r.key);
    if (s !== undefined) {
      // The engine's Known by (with its level) replaces the row's only when the row still has the choice that was sent.
      const sentRow = sentByKey.get(r.key);
      const unchanged = sentRow !== undefined && sameKnownBy(r.knownBy, sentRow.knownBy);
      return { ...r, id: s.id, knownBy: unchanged ? s.knownBy : r.knownBy };
    }
    if (sentByKey.has(r.key)) return { ...r, id: null };
    return r;
  });
}

/** Whether removing this row needs the Checkpoint warning: a saved row, or a row with text. A blank new row needs none. */
export function removalNeedsWarning(row: SecretRow): boolean {
  return row.id !== null || !isBlank(row.text);
}

/** The delete confirmation's line for the Known by entries that go with a Node. Nothing at zero. */
export function knownByLossText(count: number): string {
  if (count === 0) return "";
  if (count === 1) return "1 Known by entry on a secret or a secret Node will be removed with it.";
  return `${count} Known by entries on secrets or secret Nodes will be removed with it.`;
}

/** The badge a Node with at least one saved DM Secret shows. It is not a Label. */
export const HAS_SECRETS = "Has secrets";
/** The badge's tooltip: the badge is about a secret text on the card, not about who knows the Node. */
export const HAS_SECRETS_NOTE = "This card holds a secret text. The badge does not say who knows the Node.";
/** The filter's label on the canvas and the list. */
export const SECRETS_FILTER_LABEL = "Only Nodes with a secret text on the card";
/** The legend line of the "has secrets" mark. */
export const HAS_SECRETS_LEGEND = "\"has secrets\" in brackets: the card holds a secret text";

/** Whether a Node holds at least one saved DM Secret. */
export function holdsSecrets(node: { secrets?: readonly unknown[] }): boolean {
  return (node.secrets?.length ?? 0) > 0;
}

/** Whether the badge is drawn: only in the DM's view, never during View as. */
export function showsHasSecrets(node: { secrets?: readonly unknown[] }, viewer: ViewAs): boolean {
  return viewer === null && holdsSecrets(node);
}

/** The ids of the Nodes that show the badge. Empty during View as. */
export function badgedIds(nodes: { id: number; secrets?: readonly unknown[] }[], viewer: ViewAs): Set<number> {
  return new Set(nodes.filter((n) => showsHasSecrets(n, viewer)).map((n) => n.id));
}

/** Whether the has secrets filter applies: it is on, and the DM is the viewer. It is not applied during View as. */
export function secretsFilterOn(checked: boolean, viewer: ViewAs): boolean {
  return checked && viewer === null;
}

/** The ids the filter keeps: every Node with a secret, and the focus (the canvas always keeps its focus Node). */
export function secretsOnlyIds(nodes: { id: number; secrets?: readonly unknown[] }[], focusId: number | null): Set<number> {
  return new Set(nodes.filter((n) => n.id === focusId || holdsSecrets(n)).map((n) => n.id));
}

/**
 * What the canvas draws under the filter: the kept Nodes and the Edges between two of them, in the order given. The
 * loaded answer is not changed, since Show more counts from it.
 */
export function secretsOnlyCanvas<T extends { node: { id: number; secrets?: readonly unknown[] } }, E extends { source: number; target: number }>(
  view: { nodes: T[]; edges: E[] },
  focusId: number | null,
): { nodes: T[]; edges: E[] } {
  const keep = secretsOnlyIds(view.nodes.map((n) => n.node), focusId);
  return {
    nodes: view.nodes.filter((n) => keep.has(n.node.id)),
    edges: view.edges.filter((e) => keep.has(e.source) && keep.has(e.target)),
  };
}

/** The line that says the filter left nothing with a secret on the canvas, or null when a Node with one is drawn. */
export function secretsFilterNote(drawn: { node: { secrets?: readonly unknown[] } }[]): string | null {
  return drawn.some((n) => holdsSecrets(n.node)) ? null : "No Node in this view holds a secret text.";
}
