// Pins how Session proposals are presented in the UI model: the create-Edge arguments, the direction swap,
// the Accept gate, the polite status lines and how AI suggestions attach to rows. The rules that decide what
// a proposal is (the count, the rows, the groups, the plain text) are the engine's and are tested there.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  aiEdgeLine,
  aiFlipFor,
  aiPredicateFor,
  aiSuggestionsMessage,
  canAskAi,
  canAccept,
  acceptSessionEdgeArgs,
  createEdgeArgs,
  edgeCreatedMessage,
  historicalEventMessage,
  markedPastMessage,
  swapDirection,
  type AiSessionSuggestions,
  type EdgeDraft,
  type SessionProposals,
} from "../../src/proposals.ts";

const draft: EdgeDraft = { sourceId: 3, sourceTitle: "Lord Mire", targetId: 9, targetTitle: "The Far Isles" };

test("accepting a new Edge creates it from the proposal's source and target with the typed Predicate, not containment", () => {
  assert.deepEqual(createEdgeArgs(draft, "  located in "), {
    source: 3,
    target: 9,
    predicate: "located in",
    containment: false,
  });
});

test("after a swap the Edge is created the other way round", () => {
  const swapped = swapDirection(draft);
  assert.deepEqual(createEdgeArgs(swapped, "rules"), { source: 9, target: 3, predicate: "rules", containment: false });
  assert.equal(swapped.sourceTitle, "The Far Isles");
  assert.equal(swapped.targetTitle, "Lord Mire");
});

test("Accept stays disabled while the Predicate is blank or only spaces", () => {
  assert.equal(canAccept(""), false);
  assert.equal(canAccept("   "), false);
  assert.equal(canAccept("located in"), true);
});

test("the polite status lines name what happened", () => {
  assert.equal(edgeCreatedMessage("Lord Mire", "located in", "The Far Isles"), "Edge created: Lord Mire located in The Far Isles");
  assert.equal(markedPastMessage(3), "Marked 3 Edges past");
  assert.equal(markedPastMessage(1), "Marked 1 Edge past");
  assert.equal(historicalEventMessage("The Siege"), "Historical Event created: The Siege");
});

// Model-assisted Session Log Proposals (ticket 09): how AI suggestions attach to the candidates.

const suggestions: AiSessionSuggestions = {
  sessionNodeId: 4,
  predicates: [
    {
      fingerprints: ["new:aa:1:2", "new:bb:1:2"],
      sourceId: 2,
      sourceTitle: "The Far Isles",
      targetId: 1,
      targetTitle: "Lord Mire",
      predicate: "harbours",
      audience: null,
    },
  ],
  flips: [{ fingerprints: ["end:aa:9"], edgeId: 9 }],
};

const conversionOnly: SessionProposals = {
  sessionNodeId: 4,
  count: 1,
  hasEdgeCandidates: false,
  newEdges: [],
  endEdgeGroups: [],
  convert: { fingerprint: "convert:4", title: "Session 12", mentionedCount: 2 },
};

test("an AI Predicate attaches to the new-Edge row whose fingerprint it names, unless rejected", () => {
  assert.equal(aiPredicateFor(suggestions, "new:bb:1:2", new Set())?.predicate, "harbours");
  assert.equal(aiPredicateFor(suggestions, "new:cc:1:3", new Set()), null);
  assert.equal(aiPredicateFor(suggestions, "new:aa:1:2", new Set(["new:aa:1:2"])), null);
  assert.equal(aiPredicateFor(null, "new:aa:1:2", new Set()), null);
});

test("an AI flip attaches to the end-Edge row of its Edge, unless rejected", () => {
  assert.equal(aiFlipFor(suggestions, 9, new Set())?.edgeId, 9);
  assert.equal(aiFlipFor(suggestions, 10, new Set()), null);
  assert.equal(aiFlipFor(suggestions, 9, new Set(["end:aa:9"])), null);
});

test("an AI-suggested Edge reads in the model's direction", () => {
  assert.equal(aiEdgeLine(suggestions.predicates[0]), "The Far Isles harbours Lord Mire");
});

test("the DM can ask the model only when AI is on and there are Edge candidates", () => {
  const withEdges: SessionProposals = {
    ...conversionOnly,
    count: 2,
    hasEdgeCandidates: true,
    newEdges: [
      { fingerprint: "new:aa:1:2", sourceId: 1, sourceTitle: "A", targetId: 2, targetTitle: "B", suggestedPredicates: [], evidence: [] },
    ],
  };
  assert.equal(canAskAi("ready", withEdges), true);
  assert.equal(canAskAi("unavailable", withEdges), false);
  assert.equal(canAskAi("starting", withEdges), false);
  assert.equal(canAskAi(null, withEdges), false);
  // The conversion alone gives the model nothing to annotate.
  assert.equal(canAskAi("ready", conversionOnly), false);
  assert.equal(canAskAi("ready", null), false);
});

test("the announcement counts what the model suggested", () => {
  assert.equal(aiSuggestionsMessage(suggestions), "AI suggested 1 Predicate and 1 Edge to end.");
  assert.equal(
    aiSuggestionsMessage({ ...suggestions, predicates: [...suggestions.predicates, suggestions.predicates[0]], flips: [] }),
    "AI suggested 2 Predicates and 0 Edges to end.",
  );
  assert.equal(aiSuggestionsMessage({ sessionNodeId: 4, predicates: [], flips: [] }), "AI had no suggestions.");
});

// The field names the panel reads. The engine's own test (session_proposals.rs, the view serialises with the
// field names the panel reads) checks the same names on the Rust side, so a rename on either side fails a check.
test("the view's field names match what the panel reads, and the helpers run over a view in that shape", () => {
  const view: SessionProposals = {
    sessionNodeId: 4,
    count: 2,
    hasEdgeCandidates: true,
    newEdges: [
      {
        fingerprint: "new:1:2",
        sourceId: 1,
        sourceTitle: "A",
        targetId: 2,
        targetTitle: "B",
        suggestedPredicates: ["rules"],
        evidence: [{ bulletIndex: 0, bulletText: "A met B" }],
      },
    ],
    endEdgeGroups: [
      {
        nodeId: 1,
        nodeTitle: "A",
        edgeIds: [9],
        rows: [{ edgeId: 9, line: "A · rules C", certainty: "canon", fingerprints: ["end:h:9"] }],
      },
    ],
    convert: { fingerprint: "convert:4", title: "Session 12", mentionedCount: 3 },
  };
  assert.deepEqual(Object.keys(view).sort(), ["convert", "count", "endEdgeGroups", "hasEdgeCandidates", "newEdges", "sessionNodeId"]);
  assert.deepEqual(Object.keys(view.newEdges[0]).sort(), [
    "evidence", "fingerprint", "sourceId", "sourceTitle", "suggestedPredicates", "targetId", "targetTitle",
  ]);
  assert.deepEqual(Object.keys(view.newEdges[0].evidence[0]).sort(), ["bulletIndex", "bulletText"]);
  assert.deepEqual(Object.keys(view.endEdgeGroups[0]).sort(), ["edgeIds", "nodeId", "nodeTitle", "rows"]);
  assert.deepEqual(Object.keys(view.endEdgeGroups[0].rows[0]).sort(), ["certainty", "edgeId", "fingerprints", "line"]);
  assert.deepEqual(Object.keys(view.convert!).sort(), ["fingerprint", "mentionedCount", "title"]);
  // The helpers the panel calls read those names.
  assert.equal(canAskAi("ready", view), true);
  assert.equal(aiFlipFor(null, view.endEdgeGroups[0].rows[0].edgeId, new Set()), null);
});

test("accepting an AI-suggested Edge with an Audience sends the Audience's title, trimmed", () => {
  assert.deepEqual(acceptSessionEdgeArgs(draft, " conquered ", "  Ashen Cult "), {
    source: 3,
    target: 9,
    predicate: "conquered",
    audience: "Ashen Cult",
  });
});

test("a cleared or blank Audience field accepts the Edge with no Audience, as before", () => {
  assert.deepEqual(acceptSessionEdgeArgs(draft, "conquered", "   "), {
    source: 3,
    target: 9,
    predicate: "conquered",
    audience: null,
  });
  assert.deepEqual(acceptSessionEdgeArgs(draft, "conquered", ""), {
    source: 3,
    target: 9,
    predicate: "conquered",
    audience: null,
  });
});

