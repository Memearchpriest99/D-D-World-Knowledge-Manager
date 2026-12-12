// Pins what lore search tells the DM: the search index line during and after a backfill, with AI off, and
// the keyword-fallback notice.
import { test } from "node:test";
import assert from "node:assert/strict";
import { indexText, matchText, progressFor, type IndexProgress, type LoreSearchResult } from "../../src/loreIndex.ts";
import { fallbackNotice } from "../../src/nodeList.ts";

function progress(partial: Partial<IndexProgress>): IndexProgress {
  return { world: "C:/worlds/Khazan.world", nodes: 8, embedded: 0, backfilling: false, aiReady: true, ...partial };
}

function result(partial: Partial<LoreSearchResult>): LoreSearchResult {
  return { mode: "semantic", fallback: null, includeSecrets: false, hits: [], ...partial };
}

test("a backfill shows how many Nodes are indexed so far", () => {
  assert.equal(indexText(progress({ backfilling: true, embedded: 3 })), "Indexing lore for search: 3 of 8 Nodes");
  assert.equal(indexText(progress({ backfilling: true, nodes: 1 })), "Indexing lore for search: 0 of 1 Node");
});

test("a finished index says search by meaning is ready", () => {
  assert.equal(indexText(progress({ embedded: 8 })), "Search by meaning is ready: 8 Nodes indexed.");
  assert.equal(indexText(progress({ nodes: 0 })), "Search by meaning is ready: 0 Nodes indexed.");
});

test("edits waiting for the refresh are explained", () => {
  assert.match(indexText(progress({ embedded: 7 })), /covers 7 of 8 Nodes\. Edits are indexed a few seconds/);
});

test("with AI off the line says searches use keywords", () => {
  assert.equal(
    indexText(progress({ aiReady: false })),
    "Search by meaning is off while AI is off. Searches use keywords in titles and hooks.",
  );
  assert.equal(indexText(null), "Checking the search index…");
});

test("progress for another World is ignored", () => {
  const p = progress({});
  assert.equal(progressFor(p, "C:/worlds/Khazan.world"), p);
  assert.equal(progressFor(p, "C:/worlds/Other.world"), null);
  assert.equal(progressFor(null, "C:/worlds/Khazan.world"), null);
});

test("keyword fallback results carry a notice naming the reason", () => {
  assert.equal(
    fallbackNotice(result({ mode: "keyword", fallback: "aiUnavailable" })),
    "AI is off, so these are keyword matches in titles and hooks, not a search by meaning.",
  );
  assert.match(fallbackNotice(result({ mode: "keyword", fallback: "notIndexed" })) ?? "", /not indexed yet/);
  assert.equal(fallbackNotice(result({})), null);
});

test("a match by meaning shows its score as a percentage; a keyword match shows none", () => {
  const hit = { id: 1, title: "Khazan", hook: "", labels: [], score: 0.456 };
  assert.equal(matchText(hit), "46% match");
  assert.equal(matchText({ ...hit, score: null }), null);
});
