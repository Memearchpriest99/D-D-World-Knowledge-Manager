// Pins the default Predicate of a child Edge, Predicate suggestions and the containment hint.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  CONTAINER_PREDICATES,
  DEFAULT_CHILD_PREDICATE,
  containmentHint,
  predicateSuggestions,
} from "../../src/containment.ts";

test("a new child is linked to its container with the default Predicate located in", () => {
  assert.equal(DEFAULT_CHILD_PREDICATE, "located in");
});

test("Predicates that read child to container are suggested first", () => {
  const suggestions = predicateSuggestions();
  assert.deepEqual(suggestions.slice(0, CONTAINER_PREDICATES.length), CONTAINER_PREDICATES);
  assert.equal(suggestions[0], "located in");
  assert.ok(suggestions.includes("knows"), "other Predicates are still offered");
  assert.equal(new Set(suggestions).size, suggestions.length, "no duplicates");
});

test("the Edges form says which end is the container when containment is ticked", () => {
  assert.equal(
    containmentHint("Harasia", "The Sapphire Empire"),
    "The Sapphire Empire is the container; Harasia is inside it.",
  );
});

test("the containment hint asks for a target while none is chosen", () => {
  assert.equal(containmentHint("Harasia", ""), "The target Node is the container; Harasia is inside it.");
});
