// Words and style decisions for an Edge's Time State and Certainty. Pure: no DOM or Tauri.
// Every ghosted state has a cue that is not colour: the line pattern (dashed past, dotted rumor)
// and a text marker in the label ("(past)", "?").

export interface EdgeStateFields {
  time_state: "current" | "past";
  certainty: "canon" | "rumor";
  /** True for a secret link, which follows its secret (ADR 0034). Absent reads as an ordinary Edge. */
  secret?: boolean;
}

const TIME_WORDS = { current: "Current", past: "Past" } as const;
const CERTAINTY_WORDS = { canon: "Canon", rumor: "Rumor" } as const;

// The Edge's condition in words, for the Edges list and the canvas action bar.
export function edgeStateWords(edge: EdgeStateFields): string {
  return `${TIME_WORDS[edge.time_state]} · ${CERTAINTY_WORDS[edge.certainty]}`;
}

// The Cytoscape classes that ghost the Edge: "past", "rumor" and "secret". Current canon Edges have none.
export function edgeClasses(edge: EdgeStateFields): string[] {
  const classes: string[] = [];
  if (edge.time_state === "past") classes.push("past");
  if (edge.certainty === "rumor") classes.push("rumor");
  if (edge.secret) classes.push("secret");
  return classes;
}

// The Predicate with its text cues: "(secret)" for a secret link, "(past)" for a past Edge and "?" for a rumor.
export function edgeLabel(predicate: string, edge: EdgeStateFields): string {
  const secret = edge.secret ? " (secret)" : "";
  const past = edge.time_state === "past" ? " (past)" : "";
  const rumor = edge.certainty === "rumor" ? " ?" : "";
  return `${predicate}${secret}${past}${rumor}`;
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
