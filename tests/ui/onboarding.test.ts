// Pins the onboarding panel's logic: which view a new World gets, the no-AI checklist, the stage line,
// the edit form round trip and the note when a link could not be made.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  acceptedNodeIds,
  canSaveSummary,
  checklist,
  createdNodesLine,
  finishStep,
  summaryDismissLabel,
  summaryRecord,
  formFromProposal,
  linkText,
  nextStage,
  onboardingView,
  proposalFromForm,
  skippedNote,
  stageLine,
  stageSteps,
  type NodeProposal,
  type OnboardingMode,
} from "../../src/onboarding.ts";
import type { AiStatus } from "../../src/ai.ts";

const conversational: OnboardingMode = {
  id: "conversational",
  name: "Conversational",
  description: "Tell it anything.",
  systemPrompt: "s",
  stages: [{ id: "open", name: "Open conversation", guidance: "g", opener: "Tell me about your world." }],
};
const topDown: OnboardingMode = {
  ...conversational,
  id: "top-down",
  name: "Top-Down",
  stages: [
    { id: "cosmology", name: "Cosmology", guidance: "g", opener: "o" },
    { id: "magic", name: "Magic", guidance: "g", opener: "o" },
  ],
};

function status(state: AiStatus["state"]): AiStatus {
  return {
    state,
    unavailable: state === "unavailable" ? { kind: "noGpu" } : null,
    tier: null,
    device: null,
    budgetBytes: null,
    notices: [],
    backend: null,
    backends: [],
  };
}

const harasia: NodeProposal = {
  title: "Harasia",
  label: "City",
  hook: "A port city.",
  traits: ["Glass towers", "Merchant council"],
  links: [{ predicate: "located in", target: "The Sapphire Empire", containment: true }],
};

test("a new World offers the modes when AI is on, a checklist when it is off, and waits while it starts", () => {
  assert.equal(onboardingView(status("ready")), "modes");
  assert.equal(onboardingView(status("unavailable")), "checklist");
  assert.equal(onboardingView(status("starting")), "starting");
  assert.equal(onboardingView(null), "starting");
});

test("the checklist lists every mode's stage names in order", () => {
  assert.deepEqual(checklist([conversational, topDown]), [
    { mode: "Conversational", stages: ["Open conversation"] },
    { mode: "Top-Down", stages: ["Cosmology", "Magic"] },
  ]);
});

test("the stage line counts stages and the harness moves to the next one only while there is one", () => {
  assert.equal(stageLine(conversational, 0), "Stage 1 of 1: Open conversation");
  assert.equal(stageLine(topDown, 1), "Stage 2 of 2: Magic");
  assert.equal(nextStage(conversational, 0), null);
  assert.equal(nextStage(topDown, 0), 1);
  assert.equal(nextStage(topDown, 1), null);
});

test("the stage list marks the stages done, the current one and the ones still to come", () => {
  const threeStages: OnboardingMode = {
    ...topDown,
    stages: [...topDown.stages, { id: "continents", name: "Continents", guidance: "g", opener: "o" }],
  };
  assert.deepEqual(stageSteps(threeStages, 1), [
    { id: "cosmology", name: "Cosmology", state: "done" },
    { id: "magic", name: "Magic", state: "current" },
    { id: "continents", name: "Continents", state: "todo" },
  ]);
  assert.deepEqual(stageSteps(conversational, 0), [{ id: "open", name: "Open conversation", state: "current" }]);
});

test("editing a proposal round-trips through the form, trimming and keeping its links", () => {
  const form = formFromProposal(harasia);
  assert.deepEqual(form, { title: "Harasia", label: "City", hook: "A port city.", traits: "Glass towers\nMerchant council" });
  const edited = proposalFromForm({ ...form, title: "  Harasia Port ", label: " ", traits: "Glass towers\n\n  Fog \n" }, harasia);
  assert.deepEqual(edited, {
    title: "Harasia Port",
    label: null,
    hook: "A port city.",
    traits: ["Glass towers", "Fog"],
    links: harasia.links,
  });
});

test("links read as a sentence, with containment shown", () => {
  assert.equal(linkText(harasia.links[0]), "located in The Sapphire Empire (inside)");
  assert.equal(linkText({ predicate: "rivals", target: "The Ember Court", containment: false }), "rivals The Ember Court");
});

test("links that could not be made are reported, and nothing is said when every link was made", () => {
  assert.equal(skippedNote([]), null);
  assert.equal(skippedNote(["The Ember Court"]), "Not linked: The Ember Court is not in the World yet.");
  assert.equal(skippedNote(["A", "B"]), "Not linked: A, B are not in the World yet.");
});

// Onboarding summaries (ADR 0023): the summary step when onboarding ends, and the record that is saved.

test("only accepted proposals count as Nodes onboarding created, each once, in order", () => {
  assert.deepEqual(
    acceptedNodeIds([
      { state: "accepted", nodeId: 4 },
      { state: "open" },
      { state: "accepted", nodeId: 2 },
      { state: "editing", nodeId: 9 },
      { state: "accepted", nodeId: 4 },
    ]),
    [4, 2],
  );
  assert.deepEqual(acceptedNodeIds([]), []);
});

test("finishing a chat with accepted Nodes offers a summary; with none it just ends; the checklist always offers one", () => {
  assert.equal(finishStep("chat", 2), "summary");
  assert.equal(finishStep("chat", 0), "done");
  assert.equal(finishStep("checklist", 0), "summary");
});

test("the saved record holds the mode, the trimmed text and the Nodes, never the chat", () => {
  const nodes = [{ id: 1, title: "Harasia" }];
  assert.deepEqual(summaryRecord(conversational, "  Harasia was founded.  ", nodes), {
    mode: "conversational",
    modeName: "Conversational",
    text: "Harasia was founded.",
    nodes,
  });
  assert.deepEqual(summaryRecord(null, "By hand.", []), { mode: "", modeName: "", text: "By hand.", nodes: [] });
});

test("a blank summary cannot be saved", () => {
  assert.equal(canSaveSummary(""), false);
  assert.equal(canSaveSummary("  \n "), false);
  assert.equal(canSaveSummary("Harasia."), true);
});

test("the summary step names the Nodes onboarding created", () => {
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

test("a model draft is discarded; a summary the DM would write is skipped", () => {
  assert.equal(summaryDismissLabel(true), "Discard");
  assert.equal(summaryDismissLabel(false), "Skip");
});
