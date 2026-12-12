// One-line explanations of domain terms (ticket 08). Each text is defined once here and agrees with GLOSSARY.md.
// Pure data: no React, so node --test can pin it (tests/ui/vocabulary.test.ts).

export type VocabTerm = "Stub" | "Hook" | "Tier" | "Containment";

export const VOCABULARY: Record<VocabTerm, string> = {
  Stub: "Stub: a Node with a title but no hook, traits or DM Secrets yet.",
  Hook: "Hook: the one-line summary a Node carries under its title.",
  Tier: "Tier: a named height band, such as Planet or City, that groups Labels and orders Nodes in tree mode.",
  Containment: "Containment: an Edge that says its source Node is located in or part of its target, the container.",
};

/** The accessible name of a term's hint trigger: a question, so the bare "?" is not the only name. */
export const VOCAB_QUESTION: Record<VocabTerm, string> = {
  Stub: "What is a Stub?",
  Hook: "What is a Hook?",
  Tier: "What is a Tier?",
  Containment: "What is Containment?",
};

export function vocabHintName(term: VocabTerm): string {
  return VOCAB_QUESTION[term];
}

/** The one-line explanation for a term. */
export function vocabularyHint(term: VocabTerm): string {
  return VOCABULARY[term];
}
