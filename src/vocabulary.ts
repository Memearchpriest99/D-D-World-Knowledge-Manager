// One-line explanations of domain terms (ticket 08). Each text is defined once here and agrees with GLOSSARY.md.
// Pure data: no React, so node --test can pin it (tests/ui/vocabulary.test.ts).

export type VocabTerm = "Stub" | "Hook" | "Tier" | "Containment";

export const VOCABULARY: Record<VocabTerm, string> = {
  Stub: "Stub: a Node with a title but no hook, traits or DM Secrets yet.",
  Hook: "Hook: the one-line summary a Node carries under its title.",
  Tier: "Tier: a named height band, such as Planet or City, that groups Labels and orders Nodes in tree mode.",
  Containment: "Containment: an Edge that says its source Node is located in or part of its target, the container.",
};

/** The one-line explanation for a term. */
export function vocabularyHint(term: VocabTerm): string {
  return VOCABULARY[term];
}
