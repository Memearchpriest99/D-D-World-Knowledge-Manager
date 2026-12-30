// The one Known by value in the UI (ADR 0034, amendment of 2026-12-30, known-by ticket 01). Pure: no DOM, no Tauri. The
// engine decides the scope, the being-hidden flag, the knowers and the level. This module words them, and builds what the
// Known by field sends while the DM changes it. It never works the level out again.
import type { AudienceNode } from "./audiences.ts";
import type { ViewAs } from "./viewAs.ts";

export type KnownByScope = "everyone" | "some" | "nobody";
export type KnownByLevel = "public" | "littleKnown" | "secret" | "unknown";

/** Who knows a fact, as the engine returns it. `knowers` is empty unless the scope is `some`. */
export interface KnownBy {
  scope: KnownByScope;
  beingHidden: boolean;
  knowers: AudienceNode[];
  level: KnownByLevel;
}

/** The choice the field sends: the scope, the being-hidden switch and the knowers by id. */
export interface KnownByContent {
  scope: KnownByScope;
  beingHidden: boolean;
  knowerIds: number[];
}

/**
 * The Known by of one Edge, as the engine returns it in one batch for a Node's Edges. `secrets` names the secrets a
 * secret link comes from, as `secret 2 on "Duke Perrin"`; it is empty for an ordinary Edge.
 */
export interface EdgeKnownBy {
  edgeId: number;
  knownBy: KnownBy;
  secrets: string[];
}

/** The three choices of the field, in the order they are shown. */
export const SCOPES: readonly KnownByScope[] = ["everyone", "some", "nobody"];
/** The four levels, in the order the level filter shows them. */
export const LEVELS: readonly KnownByLevel[] = ["public", "littleKnown", "secret", "unknown"];

export const HIDING_WORDS = "They are hiding it";
export const PICK_SOMEONE = "Pick at least one Node. Nothing is saved until you do.";
export const NOBODY_SENTENCE = "Known by nobody in the World. Only you know this.";

/**
 * Whether everyone knows the fact. A level the engine did not say (null, in an answer for an Audience) is not public.
 */
export function isPublic(knownBy: KnownBy | null): boolean {
  return knownBy?.level === "public";
}

/** The visible words of a scope. */
export function scopeWords(scope: KnownByScope): string {
  return { everyone: "Everyone", some: "Only these", nobody: "Nobody" }[scope];
}

/** A scope's accessible name, with what it is for, such as "Only these, edge 7". */
export function scopeName(scope: KnownByScope, subject: string): string {
  return `${scopeWords(scope)}, ${subject}`;
}

/** The being-hidden switch's accessible name, such as "They are hiding it, edge 7". */
export function hidingName(subject: string): string {
  return `${HIDING_WORDS}, ${subject}`;
}

/** The name of a level, as the badge and the field say it. */
export function levelWords(level: KnownByLevel): string {
  return { public: "Public", littleKnown: "Little known", secret: "Secret", unknown: "Unknown" }[level];
}

/** The badge of a level. Public has none, and a level the engine did not say has none either. */
export function levelBadge(level: KnownByLevel | null): string | null {
  if (level === null || level === "public") return null;
  return levelWords(level);
}

/** Who knows the fact, with no word about hiding: "Known to everyone.", "Known by A, B." or nobody. */
export function knownByWho(knownBy: Omit<KnownBy, "level">): string {
  if (knownBy.scope === "everyone") return "Known to everyone.";
  if (knownBy.scope === "nobody" || knownBy.knowers.length === 0) return NOBODY_SENTENCE;
  return `Known by ${knownBy.knowers.map((k) => k.title).join(", ")}.`;
}

/** The sentence under the field: who knows it, and that they are hiding it when they are. */
export function knownBySentence(knownBy: Omit<KnownBy, "level">): string {
  const who = knownByWho(knownBy);
  return knownBy.scope === "some" && knownBy.beingHidden ? `${who} ${HIDING_WORDS}.` : who;
}

/**
 * The sentence for a choice in the field, with the titles as they are now. The knowers are named in the order of the
 * choice. A choice that cannot be saved yet says so, as the field does.
 */
export function contentSentence(content: KnownByContent, nodes: AudienceNode[]): string {
  if (!isComplete(content)) return PICK_SOMEONE;
  const knowers = content.knowerIds
    .map((id) => nodes.find((n) => n.id === id))
    .filter((n): n is AudienceNode => n !== undefined);
  return knownBySentence({ scope: content.scope, beingHidden: content.beingHidden, knowers });
}

/** Whether a Node is one the fact is known to. Everyone knows it, nobody does not, and the knowers are named. */
export function knownTo(knownBy: KnownBy, viewer: number): boolean {
  if (knownBy.scope === "everyone") return true;
  if (knownBy.scope === "nobody") return false;
  return knownBy.knowers.some((k) => k.id === viewer);
}

/** The Known by of each Edge, keyed by Edge id. An Edge absent from the batch is not in the map. */
export function knownById(list: EdgeKnownBy[]): Map<number, KnownBy> {
  return new Map(list.map((entry) => [entry.edgeId, entry.knownBy]));
}

/** The names of the secrets behind each Edge, keyed like `knownById`. */
export function secretsById(list: EdgeKnownBy[]): Map<number, string[]> {
  return new Map(list.map((entry) => [entry.edgeId, entry.secrets]));
}

/**
 * The badge of an Edge on the DM's list and canvas: its level, none when it is Public. During View as there is none: the
 * level would tell an Audience who else knows the Edge. A secret link has the level of its secret, as any Edge does.
 */
export function edgeBadge(edge: { level: KnownByLevel | null }, viewer: ViewAs): string | null {
  if (viewer !== null) return null;
  return levelBadge(edge.level);
}

/** The field's starting choice, from what is saved. */
export function contentOf(knownBy: KnownBy): KnownByContent {
  return {
    scope: knownBy.scope,
    beingHidden: knownBy.beingHidden,
    knowerIds: knownBy.knowers.map((k) => k.id),
  };
}

/** A new scope. Changing it clears the knowers and the being-hidden switch; choosing the same scope changes nothing. */
export function withScope(content: KnownByContent, scope: KnownByScope): KnownByContent {
  if (content.scope === scope) return { ...content, knowerIds: [...content.knowerIds] };
  return { scope, beingHidden: false, knowerIds: [] };
}

/** One Node checked or unchecked: sorted, each id once. Other fields are kept. */
export function withKnower(content: KnownByContent, id: number): KnownByContent {
  const next = content.knowerIds.includes(id) ? content.knowerIds.filter((x) => x !== id) : [...content.knowerIds, id];
  return { ...content, knowerIds: [...new Set(next)].sort((a, b) => a - b) };
}

/** The being-hidden switch. It exists only with Only these, so any other scope keeps it off. */
export function withBeingHidden(content: KnownByContent, on: boolean): KnownByContent {
  if (content.scope !== "some") return { ...content, knowerIds: [...content.knowerIds] };
  return { ...content, beingHidden: on, knowerIds: [...content.knowerIds] };
}

/** Whether the choice may be sent. Only these needs at least one Node, so nothing is saved until one is picked. */
export function isComplete(content: KnownByContent): boolean {
  return content.scope !== "some" || content.knowerIds.length > 0;
}

/** Whether two Known by values say the same: scope, being-hidden switch and the same knower ids. A knower's title is not a change. */
export function sameKnownBy(a: KnownBy, b: KnownBy): boolean {
  if (a.scope !== b.scope || a.beingHidden !== b.beingHidden) return false;
  const ida = a.knowers.map((k) => k.id).sort((x, y) => x - y);
  const idb = b.knowers.map((k) => k.id).sort((x, y) => x - y);
  return ida.length === idb.length && ida.every((id, i) => id === idb[i]);
}
