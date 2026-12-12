// Pins what the Node list shows under the merged search (ticket 03): the Label chip, the query, the mode and the
// results of each search, plus the empty message and the notices that apply.
import { test } from "node:test";
import assert from "node:assert/strict";
import { MEANING_LIMIT, keepLabelFilter, nodeListView, type ListNode, type NodeListInput } from "../../src/nodeList.ts";
import type { LoreSearchResult } from "../../src/loreIndex.ts";

const TOWN = { id: 1, name: "Town" };
const PLANET = { id: 2, name: "Planet" };
const SECRET_LABEL = { id: 3, name: "Harbour Guild" };

const eldermarch: ListNode = { id: 10, title: "Eldermarch", hook: "A walled town", labels: [TOWN] };
const khazan: ListNode = { id: 11, title: "Khazan", hook: "A planet of salt", labels: [PLANET] };
const quillwick: ListNode = { id: 12, title: "Quillwick", hook: "A harbour", labels: [TOWN, SECRET_LABEL] };
const all = [eldermarch, khazan, quillwick];

function input(partial: Partial<NodeListInput>): NodeListInput {
  return {
    nodes: all,
    labelId: null,
    query: "",
    mode: "title",
    titleSearch: null,
    meaningSearch: null,
    ...partial,
  };
}

function meaning(partial: Partial<LoreSearchResult>, hits: ListNode[] = []): LoreSearchResult {
  return { mode: "semantic", fallback: null, includeSecrets: false, hits: hits as LoreSearchResult["hits"], ...partial };
}

const ids = (rows: ListNode[]) => rows.map((r) => r.id);

test("with no query the list shows every Node, and no notice applies", () => {
  const view = nodeListView(input({}));
  assert.deepEqual(ids(view.rows), [10, 11, 12]);
  assert.equal(view.showingResults, false);
  assert.equal(view.emptyMessage, null);
  assert.deepEqual(view.notices, []);
});

test("a whitespace-only query counts as no query", () => {
  const view = nodeListView(input({ query: "   " }));
  assert.equal(view.showingResults, false);
  assert.deepEqual(ids(view.rows), [10, 11, 12]);
});

test("the Label chip narrows the list to Nodes with that Label", () => {
  const view = nodeListView(input({ labelId: TOWN.id }));
  assert.deepEqual(ids(view.rows), [10, 12]);
  assert.equal(view.emptyMessage, null);
});

test("an empty World says so, and a Label with no Nodes says that instead", () => {
  assert.equal(nodeListView(input({ nodes: [] })).emptyMessage, "No Nodes yet.");
  assert.equal(nodeListView(input({ nodes: [], labelId: TOWN.id })).emptyMessage, "No Nodes with this Label.");
});

test("title mode shows the title matches the engine returned for this query and Label chip", () => {
  const titleSearch = { query: "ld", labelId: null, hits: [eldermarch, quillwick] };
  const view = nodeListView(input({ query: "ld", titleSearch }));
  assert.equal(view.showingResults, true);
  assert.deepEqual(ids(view.rows), [10, 12]);
  const narrowedSearch = { query: "ld", labelId: SECRET_LABEL.id, hits: [quillwick] };
  const narrowed = nodeListView(input({ query: "ld", labelId: SECRET_LABEL.id, titleSearch: narrowedSearch }));
  assert.deepEqual(ids(narrowed.rows), [12]);
});

test("title results asked with another Label chip are not shown until the engine answers for this chip", () => {
  const titleSearch = { query: "ld", labelId: null, hits: [eldermarch, quillwick] };
  const view = nodeListView(input({ query: "ld", labelId: TOWN.id, titleSearch }));
  assert.equal(view.showingResults, true);
  assert.deepEqual(view.rows, []);
  assert.equal(view.emptyMessage, null);
});

const TEN_HITS: ListNode[] = Array.from({ length: MEANING_LIMIT }, (_, i) => ({
  id: 100 + i,
  title: `Lantern ${i}`,
  hook: "",
  labels: [TOWN],
}));

test("a Label chip on meaning results says the list may be cut short when the engine hit its limit", () => {
  const view = nodeListView(
    input({
      mode: "meaning",
      query: "lantern",
      labelId: TOWN.id,
      meaningSearch: { query: "lantern", result: meaning({}, TEN_HITS) },
    }),
  );
  assert.deepEqual(
    view.notices.map((n) => n.kind),
    ["truncated"],
  );
  assert.match(view.notices[0].text, /10 matches/);
});

test("no truncation note without a Label chip, or when the engine returned fewer than its limit", () => {
  const noChip = nodeListView(
    input({ mode: "meaning", query: "lantern", meaningSearch: { query: "lantern", result: meaning({}, TEN_HITS) } }),
  );
  assert.deepEqual(noChip.notices, []);
  const fewer = nodeListView(
    input({
      mode: "meaning",
      query: "lantern",
      labelId: TOWN.id,
      meaningSearch: { query: "lantern", result: meaning({}, TEN_HITS.slice(0, MEANING_LIMIT - 1)) },
    }),
  );
  assert.deepEqual(fewer.notices, []);
});

test("a Label filter whose Label is gone (an undone creation) is cleared, and a live one is kept", () => {
  const labels = [
    { id: 1, name: "Town" },
    { id: 2, name: "Planet" },
  ];
  assert.equal(keepLabelFilter(2, labels), 2);
  assert.equal(keepLabelFilter(9, labels), null);
  assert.equal(keepLabelFilter(null, labels), null);
});

test("title mode with no matches says so and shows no notice", () => {
  const view = nodeListView(input({ query: "zzz", titleSearch: { query: "zzz", labelId: null, hits: [] } }));
  assert.deepEqual(view.rows, []);
  assert.equal(view.emptyMessage, "No Nodes match.");
  assert.deepEqual(view.notices, []);
});

test("title results that are still loading for an older query show nothing yet", () => {
  const view = nodeListView(input({ query: "kha", titleSearch: { query: "k", labelId: null, hits: [khazan] } }));
  assert.deepEqual(view.rows, []);
  assert.equal(view.emptyMessage, null);
});

test("title mode ignores the search by meaning result", () => {
  const view = nodeListView(
    input({ query: "ld", titleSearch: { query: "ld", labelId: null, hits: [eldermarch] }, meaningSearch: { query: "ld", result: meaning({}, [khazan]) } }),
  );
  assert.deepEqual(ids(view.rows), [10]);
});

test("meaning mode before Enter has no rows and asks for Enter", () => {
  const view = nodeListView(input({ mode: "meaning", query: "who rules" }));
  assert.equal(view.showingResults, true);
  assert.deepEqual(view.rows, []);
  assert.equal(view.emptyMessage, "Press Enter to search by meaning.");
  assert.deepEqual(view.notices, []);
});

test("meaning mode shows the submitted results, narrowed by the Label chip", () => {
  const found = meaning({}, [khazan, quillwick]);
  const view = nodeListView(input({ mode: "meaning", query: "salt", meaningSearch: { query: "salt", result: found } }));
  assert.deepEqual(ids(view.rows), [11, 12]);
  assert.deepEqual(view.notices, []);
  const narrowed = nodeListView(
    input({ mode: "meaning", query: "salt", labelId: PLANET.id, meaningSearch: { query: "salt", result: found } }),
  );
  assert.deepEqual(ids(narrowed.rows), [11]);
});

test("meaning results for a query that has since changed are not shown until Enter again", () => {
  const view = nodeListView(
    input({ mode: "meaning", query: "salt roads", meaningSearch: { query: "salt", result: meaning({}, [khazan]) } }),
  );
  assert.deepEqual(view.rows, []);
  assert.equal(view.emptyMessage, "Press Enter to search by meaning.");
});

test("a meaning search with no hits says nothing in the World matches", () => {
  const view = nodeListView(input({ mode: "meaning", query: "dragons", meaningSearch: { query: "dragons", result: meaning({}) } }));
  assert.deepEqual(view.rows, []);
  assert.equal(view.emptyMessage, "Nothing in this World matches.");
});

test("a keyword fallback names its reason as a notice", () => {
  const aiOff = nodeListView(
    input({ mode: "meaning", query: "salt", meaningSearch: { query: "salt", result: meaning({ mode: "keyword", fallback: "aiUnavailable" }, [khazan]) } }),
  );
  assert.deepEqual(aiOff.notices, [
    { kind: "fallback", text: "AI is off, so these are keyword matches in titles and hooks, not a search by meaning." },
  ]);
  const notIndexed = nodeListView(
    input({ mode: "meaning", query: "salt", meaningSearch: { query: "salt", result: meaning({ mode: "keyword", fallback: "notIndexed" }, [khazan]) } }),
  );
  assert.equal(notIndexed.notices.length, 1);
  assert.equal(notIndexed.notices[0].kind, "fallback");
  assert.match(notIndexed.notices[0].text, /not indexed yet/);
});

test("results that searched DM Secrets say so, after any fallback notice", () => {
  const view = nodeListView(
    input({
      mode: "meaning",
      query: "salt",
      meaningSearch: { query: "salt", result: meaning({ mode: "keyword", fallback: "aiUnavailable", includeSecrets: true }, [khazan]) },
    }),
  );
  assert.deepEqual(
    view.notices.map((n) => n.kind),
    ["fallback", "secrets"],
  );
  assert.equal(view.notices[1].text, "These results searched DM Secrets too.");
});

test("a query is trimmed before results are matched to it", () => {
  const view = nodeListView(
    input({ mode: "meaning", query: "salt ", meaningSearch: { query: "salt", result: meaning({}, [khazan]) } }),
  );
  assert.deepEqual(ids(view.rows), [11]);
});
