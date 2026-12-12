// Pins the one-line vocabulary hints (ticket 08): each text is defined once, is a single non-empty line,
// names its term, and the term is one the glossary defines.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { VOCABULARY, vocabHintName, vocabularyHint, type VocabTerm } from "../../src/vocabulary.ts";

const glossary = readFileSync(new URL("../../GLOSSARY.md", import.meta.url), "utf8");

function namesTerm(text: string, term: string): boolean {
  return new RegExp(`\\b${term}\\b`, "i").test(text);
}

test("the hint terms the ticket names are all defined", () => {
  for (const term of ["Stub", "Hook", "Tier", "Containment"] as VocabTerm[]) {
    assert.ok(vocabularyHint(term).length > 0, `${term} has a hint`);
  }
});

test("every hint is one non-empty line", () => {
  for (const [term, text] of Object.entries(VOCABULARY)) {
    assert.ok(text.trim().length > 0, `${term} hint is not empty`);
    assert.ok(!/[\r\n]/.test(text), `${term} hint is one line`);
  }
});

test("every hint names its own term", () => {
  for (const [term, text] of Object.entries(VOCABULARY)) {
    assert.ok(namesTerm(text, term), `${term} hint names "${term}"`);
  }
});

test("every term is one the glossary defines", () => {
  for (const term of Object.keys(VOCABULARY)) {
    assert.ok(namesTerm(glossary, term), `${term} appears in GLOSSARY.md`);
  }
});

test("each hint trigger is named by its question, so the bare ? is not the only name", () => {
  assert.equal(vocabHintName("Hook"), "What is a Hook?");
  assert.equal(vocabHintName("Stub"), "What is a Stub?");
  assert.equal(vocabHintName("Tier"), "What is a Tier?");
  assert.equal(vocabHintName("Containment"), "What is Containment?");
});
