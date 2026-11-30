// Containment rules for the front end (ADR 0018). A containment Edge reads child to container:
// its source is the contained Node and its target is the container.

// The Predicate a Tab child gets unless the DM types another.
export const DEFAULT_CHILD_PREDICATE = "located in";

// Predicates that read naturally as "child <predicate> container". Offered first.
export const CONTAINER_PREDICATES = ["located in", "part of", "member of", "belongs to"];

const OTHER_PREDICATES = ["rules", "is related to", "knows"];

// Suggestions only; the Predicate can be any text the DM types.
export function predicateSuggestions(): string[] {
  return [...CONTAINER_PREDICATES, ...OTHER_PREDICATES];
}

// Says which end of a containment Edge is the container. An empty target means none is chosen yet.
export function containmentHint(childTitle: string, containerTitle: string): string {
  const container = containerTitle.trim() === "" ? "The target Node" : containerTitle;
  return `${container} is the container; ${childTitle} is inside it.`;
}
