// Which Node an Edge runs from and to, read from the Edge's direction relative to the Node the bar
// was opened on. After a reversal the Edge bar must show the new direction, not the one it was tapped with.
import { test } from "node:test";
import assert from "node:assert/strict";
import { edgeEnds } from "../../src/edgeState.ts";

test("an Edge still running from the tapped source reads source to target", () => {
  assert.deepEqual(edgeEnds("outgoing", "Harasia", "The Sapphire Empire"), {
    from: "Harasia",
    to: "The Sapphire Empire",
  });
});

test("an Edge reversed since it was tapped reads target to source", () => {
  // Tapped as Harasia -> The Sapphire Empire; now the Empire is the source, so the Edge is incoming to Harasia.
  assert.deepEqual(edgeEnds("incoming", "Harasia", "The Sapphire Empire"), {
    from: "The Sapphire Empire",
    to: "Harasia",
  });
});
