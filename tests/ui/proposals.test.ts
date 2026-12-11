// Pins how Session proposals are grouped, labelled and accepted in the UI model.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  aiEdgeLine,
  aiFlipFor,
  aiPredicateFor,
  aiSuggestionsMessage,
  canAskAi,
  canAccept,
  createEdgeArgs,
  endEdgeGroups,
  endEdgeLine,
  edgeCreatedMessage,
  fingerprintsForEdge,
  historicalEventMessage,
  isSessionLog,
  newEdgeRows,
  markedPastMessage,
  plainBulletText,
  proposalCount,
  uniqueEdgeIds,
  swapDirection,
  type AiSessionSuggestions,
  type EdgeDraft,
  type EndEdgeProposal,
  type SessionProposals,
} from "../../src/proposals.ts";

test("a bullet's mention tokens show as the plain titles they stand for", () => {
  assert.equal(
    plainBulletText("@[Lord Mire](node:7) rode to @[The Far Isles](node:9) today"),
    "Lord Mire rode to The Far Isles today",
  );
});

test("a bullet with no mentions is shown unchanged", () => {
  assert.equal(plainBulletText("The party rested."), "The party rested.");
});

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

function endEdge(over: Partial<EndEdgeProposal> & { fingerprint: string; edgeId: number }): EndEdgeProposal {
  return {
    nodeId: 3,
    nodeTitle: "Lord Mire",
    predicate: "rules",
    certainty: "canon",
    direction: "outgoing",
    otherId: 9,
    otherTitle: "The Far Isles",
    ...over,
  };
}

test("an outgoing Edge reads Node · Predicate Other; an incoming one reads Other · Predicate Node", () => {
  assert.equal(endEdgeLine(endEdge({ fingerprint: "a", edgeId: 1 })), "Lord Mire · rules The Far Isles");
  assert.equal(
    endEdgeLine(endEdge({ fingerprint: "a", edgeId: 1, direction: "incoming", otherTitle: "King Aldric" })),
    "King Aldric · rules Lord Mire",
  );
});

test("end-Edge proposals group under each mentioned Node, once per Edge even when two bullets mention it", () => {
  const groups = endEdgeGroups([
    endEdge({ fingerprint: "end:h1:5", edgeId: 5 }),
    endEdge({ fingerprint: "end:h2:5", edgeId: 5 }),
    endEdge({ fingerprint: "end:h1:6", edgeId: 6, otherTitle: "King Aldric" }),
    endEdge({ fingerprint: "end:h1:7", edgeId: 7, nodeId: 9, nodeTitle: "The Far Isles", otherId: 3, otherTitle: "Lord Mire" }),
  ]);
  assert.deepEqual(
    groups.map((g) => [g.nodeTitle, g.edges.map((e) => e.edgeId)]),
    [
      ["Lord Mire", [5, 6]],
      ["The Far Isles", [7]],
    ],
  );
});

test("dismissing an Edge row dismisses every fingerprint that raised that Edge", () => {
  const proposals: SessionProposals = {
    sessionNodeId: 1,
    convert: null,
    bullets: [
      { bulletIndex: 0, bulletText: "a", newEdges: [], endEdges: [endEdge({ fingerprint: "end:h1:5", edgeId: 5 })] },
      { bulletIndex: 1, bulletText: "b", newEdges: [], endEdges: [endEdge({ fingerprint: "end:h2:5", edgeId: 5 }), endEdge({ fingerprint: "end:h2:6", edgeId: 6 })] },
    ],
  };
  assert.deepEqual(fingerprintsForEdge(proposals, 5), ["end:h1:5", "end:h2:5"]);
});

test("a Session Log is a Node carrying the Label Session Log, whatever its case", () => {
  assert.equal(isSessionLog([{ name: "Session Log" }]), true);
  assert.equal(isSessionLog([{ name: "session log" }, { name: "Person" }]), true);
  assert.equal(isSessionLog([{ name: "Person" }]), false);
  assert.equal(isSessionLog([]), false);
});

test("the proposal count adds new Edges, distinct end-Edge proposals and the conversion", () => {
  const proposals: SessionProposals = {
    sessionNodeId: 1,
    convert: { fingerprint: "convert:1", title: "The Siege", mentionedCount: 2 },
    bullets: [
      {
        bulletIndex: 0,
        bulletText: "a",
        newEdges: [{ fingerprint: "new:h:3:9", sourceId: 3, sourceTitle: "A", targetId: 9, targetTitle: "B", suggestedPredicates: [], evidence: [] }],
        endEdges: [endEdge({ fingerprint: "end:h:5", edgeId: 5 })],
      },
      { bulletIndex: 1, bulletText: "b", newEdges: [], endEdges: [endEdge({ fingerprint: "end:g:5", edgeId: 5 })] },
    ],
  };
  assert.equal(proposalCount(proposals), 3);
  assert.equal(proposalCount({ ...proposals, convert: null }), 2);
});

test("Mark All Past names each Edge once, even when two bullets raised it", () => {
  assert.deepEqual(uniqueEdgeIds([endEdge({ fingerprint: "a", edgeId: 5 }), endEdge({ fingerprint: "b", edgeId: 5 }), endEdge({ fingerprint: "c", edgeId: 6 })]), [5, 6]);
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
    },
  ],
  flips: [{ fingerprints: ["end:aa:9"], edgeId: 9 }],
};

const withCandidates: SessionProposals = {
  sessionNodeId: 4,
  bullets: [{ bulletIndex: 0, bulletText: "x", newEdges: [], endEdges: [] }],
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
    ...withCandidates,
    bullets: [
      {
        bulletIndex: 0,
        bulletText: "x",
        newEdges: [
          { fingerprint: "new:aa:1:2", sourceId: 1, sourceTitle: "A", targetId: 2, targetTitle: "B", suggestedPredicates: [], evidence: [] },
        ],
        endEdges: [],
      },
    ],
  };
  assert.equal(canAskAi("ready", withEdges), true);
  assert.equal(canAskAi("unavailable", withEdges), false);
  assert.equal(canAskAi("starting", withEdges), false);
  assert.equal(canAskAi(null, withEdges), false);
  // The conversion alone gives the model nothing to annotate.
  assert.equal(canAskAi("ready", withCandidates), false);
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

test("new-Edge rows are the engine's pair proposals in bullet order, each keeping its evidence bullets", () => {
  const pair = (fingerprint: string, texts: string[]) => ({
    fingerprint,
    sourceId: 1,
    sourceTitle: "A",
    targetId: 2,
    targetTitle: "B",
    suggestedPredicates: [],
    evidence: texts.map((bulletText, bulletIndex) => ({ bulletIndex, bulletText })),
  });
  const proposals: SessionProposals = {
    sessionNodeId: 1,
    convert: null,
    bullets: [
      { bulletIndex: 0, bulletText: "x", newEdges: [pair("new:1:2", ["x", "y"])], endEdges: [] },
      { bulletIndex: 2, bulletText: "z", newEdges: [pair("new:1:3", ["z"])], endEdges: [] },
    ],
  };
  const rows = newEdgeRows(proposals);
  assert.deepEqual(rows.map((r) => r.fingerprint), ["new:1:2", "new:1:3"]);
  assert.equal(rows[0].evidence.length, 2);
  assert.equal(proposalCount(proposals), 2);
});
