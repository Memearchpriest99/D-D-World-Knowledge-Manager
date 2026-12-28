// Pins the line that names the Nodes of a saved onboarding summary, shown in the settings dialog.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createdNodesLine } from "../../src/savedSummaries.ts";

test("a saved summary names the Nodes onboarding created", () => {
  assert.equal(createdNodesLine([]), "No Nodes were created.");
  assert.equal(createdNodesLine([{ id: 1, title: "Harasia" }]), "Node created: Harasia");
  assert.equal(
    createdNodesLine([
      { id: 1, title: "Harasia" },
      { id: 2, title: "Lady Veyl" },
    ]),
    "Nodes created: Harasia, Lady Veyl",
  );
});
