// Pins the World Rules budget warning (ADR 0027): when the pinned text leaves rules out, the Label catalogue names
// every one of them, in order, and says nothing when every rule fits.
import { test } from "node:test";
import assert from "node:assert/strict";
import { leftOutWarning, type WorldRulesStatus } from "../../src/worldRules.ts";

const fits: WorldRulesStatus = {
  text: "World Rules. These hold in this World.\n- [1] No spellcasting",
  budgetTokens: 384,
  tokens: 120,
  included: [{ id: 1, title: "No spellcasting" }],
  leftOut: [],
};

test("no warning when every rule fits the budget", () => {
  assert.equal(leftOutWarning(fits), null);
});

test("the warning names every rule left out, in order, and the budget", () => {
  const status: WorldRulesStatus = {
    text: "World Rules.",
    budgetTokens: 384,
    tokens: 380,
    included: [{ id: 1, title: "No spellcasting" }],
    leftOut: [
      { id: 2, title: "One attuner per relic" },
      { id: 3, title: "Opposite elements never combine" },
    ],
  };
  const text = leftOutWarning(status);
  assert.ok(text, "a warning");
  assert.match(text, /2 World Rules are left out/);
  assert.ok(text.includes("One attuner per relic, Opposite elements never combine"), text);
  assert.ok(text.includes("384 tokens"), text);
});

test("a single rule left out is named in the singular", () => {
  const text = leftOutWarning({ ...fits, leftOut: [{ id: 9, title: "Gods are silent" }] });
  assert.match(text ?? "", /1 World Rule is left out/);
  assert.ok((text ?? "").includes("Gods are silent"));
});
