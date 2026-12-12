// Pins what the Node list shows under the merged search (ticket 03): the Label chip, the query, the mode and the
// results of each search, plus the empty message and the notices that apply.
import { test } from "node:test";
import assert from "node:assert/strict";
import { nodeListView, type ListNode, type NodeListInput } from "../../src/nodeList.ts";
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

test("title mode shows the title matches, narrowed by the Label chip", () => {
  const titleSearch = { query: "ld", hits: [eldermarch, quillwick] };
  const view = nodeListView(input({ query: "ld", titleSearch }));
  assert.equal(view.showingResults, true);
  assert.deepEqual(ids(view.rows), [10, 12]);
  const narrowed = nodeListView(input({ query: "ld", labelId: SECRET_LABEL.id, titleSearch }));
  assert.deepEqual(ids(narrowed.rows), [12]);
});

test("title mode with no matches says so and shows no notice", () => {
  const view = nodeListView(input({ query: "zzz", titleSearch: { query: "zzz", hits: [] } }));
  assert.deepEqual(view.rows, []);
  assert.equal(view.emptyMessage, "No Nodes match.");
  assert.deepEqual(view.notices, []);
});

test("title results that are still loading for an older query show nothing yet", () => {
  const view = nodeListView(input({ query: "kha", titleSearch: { query: "k", hits: [khazan] } }));
  assert.deepEqual(view.rows, []);
  assert.equal(view.emptyMessage, null);
});

test("title mode ignores the search by meaning result", () => {
  const view = nodeListView(
    input({ query: "ld", titleSearch: { query: "ld", hits: [eldermarch] }, meaningSearch: { query: "ld", result: meaning({}, [khazan]) } }),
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
