// Words and style decisions for an Edge's Time State, Certainty and level. Pure: no DOM or Tauri.
// Every ghosted state has a cue that is not colour: the line pattern (dashed past, dotted rumor, fine dashes for a level
// that is not Public) and a text marker in the label ("(past)", "?", "(little known)").
import { levelWords, type KnownByLevel } from "./knownBy.ts";
import type { ViewAs } from "./viewAs.ts";

export interface EdgeStateFields {
  time_state: "current" | "past";
  certainty: "canon" | "rumor";
  /** True for a secret link, which takes its level from its secrets (ADR 0034). Absent reads as an ordinary Edge. */
  secret?: boolean;
  /** How widely the Edge is known, as the engine says it. Null, or absent, when the engine does not say (View as). */
  level?: KnownByLevel | null;
}

// The class of each level that is not Public, for a canvas that draws the DM's answer.
const LEVEL_CLASS: Partial<Record<KnownByLevel, string>> = { littleKnown: "little-known", secret: "secret", unknown: "unknown" };

const TIME_WORDS = { current: "Current", past: "Past" } as const;
const CERTAINTY_WORDS = { canon: "Canon", rumor: "Rumor" } as const;

// The Edge's condition in words, for the Edges list and the canvas action bar.
export function edgeStateWords(edge: EdgeStateFields): string {
  return `${TIME_WORDS[edge.time_state]} · ${CERTAINTY_WORDS[edge.certainty]}`;
}

// The Cytoscape classes that ghost the Edge: "past", "rumor", and the level that is not Public. Current canon Edges have
// none. A secret link is marked by its level like any Edge. The level is drawn only for the DM (viewer null): during View
// as the engine sends no level, so an Audience cannot tell a link is hidden from it.
export function edgeClasses(edge: EdgeStateFields, viewer?: ViewAs): string[] {
  const classes: string[] = [];
  if (edge.time_state === "past") classes.push("past");
  if (edge.certainty === "rumor") classes.push("rumor");
  if (viewer === null && edge.level) {
    const levelClass = LEVEL_CLASS[edge.level];
    if (levelClass) classes.push(levelClass);
  }
  return classes;
}

// The Predicate with its text cues: the level in brackets for the DM when it is not Public, "(past)" for a past Edge and
// "?" for a rumor. Like the class, the level is never given during View as.
export function edgeLabel(predicate: string, edge: EdgeStateFields, viewer?: ViewAs): string {
  let mark = "";
  if (viewer === null && edge.level && edge.level !== "public") mark = ` (${levelWords(edge.level).toLowerCase()})`;
  const past = edge.time_state === "past" ? " (past)" : "";
  const rumor = edge.certainty === "rumor" ? " ?" : "";
  return `${predicate}${mark}${past}${rumor}`;
}

// The two ends of an Edge in reading order, from its direction relative to the Node the bar was opened
// on. The titles are the tapped source and target, so a reversed Edge (now incoming) reads the other way.
export function edgeEnds(
  direction: "outgoing" | "incoming",
  sourceTitle: string,
  targetTitle: string,
): { from: string; to: string } {
  return direction === "outgoing" ? { from: sourceTitle, to: targetTitle } : { from: targetTitle, to: sourceTitle };
}
