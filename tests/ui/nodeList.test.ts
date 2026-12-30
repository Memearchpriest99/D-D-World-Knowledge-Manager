// Pins what the Node list shows under the merged search (ticket 03): the Label chip, the query, the mode and the
// results of each search, plus the empty message and the notices that apply.
import { test } from "node:test";
import assert from "node:assert/strict";
import * as nodeList from "../../src/nodeList.ts";
import { MEANING_LIMIT, keepLabelFilter, nodeListView, type ListNode, type NodeListInput } from "../../src/nodeList.ts";
import type { KnownBy, KnownByLevel } from "../../src/knownBy.ts";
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
  return { mode: "semantic", fallback: null, hits: hits as LoreSearchResult["hits"], ...partial };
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

test("a query is trimmed before results are matched to it", () => {
  const view = nodeListView(
    input({ mode: "meaning", query: "salt ", meaningSearch: { query: "salt", result: meaning({}, [khazan]) } }),
  );
  assert.deepEqual(ids(view.rows), [11]);
});

// ---- the has secrets filter (secrets-and-knowers ticket 08) ----

// Search results do not say whether a Node holds secrets, so the filter reads it from the World's Nodes.
const withSecrets = [{ ...eldermarch, secrets: [] }, { ...khazan, secrets: [{ id: 1 }] }, { ...quillwick, secrets: [{ id: 2 }] }];

function filtered(partial: Partial<NodeListInput>) {
  return nodeListView(input({ nodes: withSecrets, secretsOnly: true, ...partial }));
}

test("the has secrets filter shows only Nodes with secrets, joins the Label chip, and clears", () => {
  assert.deepEqual(ids(filtered({}).rows), [11, 12]);
  assert.deepEqual(ids(filtered({ labelId: TOWN.id }).rows), [12]);
  assert.deepEqual(ids(filtered({ secretsOnly: false }).rows), [10, 11, 12]);
});

test("the has secrets filter narrows title results and meaning results", () => {
  const byTitle = filtered({ query: "a", titleSearch: { query: "a", labelId: null, hits: all } });
  assert.deepEqual(ids(byTitle.rows), [11, 12]);
  assert.deepEqual(byTitle.notices, []);
  const byMeaning = filtered({
    mode: "meaning",
    query: "salt",
    labelId: PLANET.id,
    meaningSearch: { query: "salt", result: meaning({}, all) },
  });
  assert.deepEqual(ids(byMeaning.rows), [11]);
});

test("the has secrets filter says so when nothing matches, in the list and in a search", () => {
  const nodes = [{ ...eldermarch, secrets: [] }];
  // The words are about a secret text on the card, not about the level of the Node.
  assert.equal(filtered({ nodes }).emptyMessage, "No Nodes with a secret text.");
  assert.equal(filtered({ nodes, labelId: TOWN.id }).emptyMessage, "No Nodes with this Label and a secret text.");
  const none = "No Nodes with a secret text match.";
  const titleSearch = { query: "eld", labelId: null, hits: [eldermarch] };
  assert.equal(filtered({ nodes, query: "eld", titleSearch }).emptyMessage, none);
  const meaningSearch = { query: "eld", result: meaning({}, [eldermarch]) };
  assert.equal(filtered({ nodes, mode: "meaning", query: "eld", meaningSearch }).emptyMessage, none);
  // Nothing is said while the engine has not answered.
  assert.equal(filtered({ nodes, query: "eld" }).emptyMessage, null);
});

test("the has secrets filter says that a search may be cut short when the engine hit its limit", () => {
  // The engine returns at most 20 title matches (crates/world-engine/src/search.rs SEARCH_LIMIT) and does not know the filter.
  const hits: ListNode[] = Array.from({ length: 20 }, (_, i) => ({ id: 200 + i, title: `Lamp ${i}`, hook: "", labels: [] }));
  const search = (n: number, secretsOnly: boolean) =>
    filtered({ secretsOnly, query: "lamp", titleSearch: { query: "lamp", labelId: null, hits: hits.slice(0, n) } }).notices;
  const cut = search(20, true);
  assert.deepEqual(cut.map((n) => n.kind), ["truncated"]);
  assert.match(cut[0].text, /at most 20 matches.*the secret text filter only applies/);
  assert.deepEqual(search(19, true), []);
  assert.deepEqual(search(20, false), []);

  const byMeaning = filtered({ mode: "meaning", query: "lantern", meaningSearch: { query: "lantern", result: meaning({}, TEN_HITS) } });
  assert.deepEqual(byMeaning.notices.map((n) => n.kind), ["truncated"]);
  assert.match(byMeaning.notices[0].text, /at most 10 matches.*the secret text filter only applies/);
});

// ---- the level filter (known-by ticket 07) ----

const levelOf = (level: KnownByLevel): KnownBy => ({
  scope: level === "public" ? "everyone" : level === "unknown" ? "nobody" : "some",
  beingHidden: level === "secret",
  knowers: level === "littleKnown" || level === "secret" ? [{ id: 10, title: "Eldermarch" }] : [],
  level,
});
const cult: ListNode = { id: 13, title: "The Cult", hook: "", labels: [TOWN] };
const everyLevel = [eldermarch, khazan, quillwick, cult];
// Quillwick and the Cult hold a secret text. A search result says neither that nor the level.
const levelled: ListNode[] = [
  { ...eldermarch, known_by: levelOf("public"), secrets: [] },
  { ...khazan, known_by: levelOf("littleKnown"), secrets: [] },
  { ...quillwick, known_by: levelOf("secret"), secrets: [{ id: 2 }] },
  { ...cult, known_by: levelOf("unknown"), secrets: [{ id: 3 }] },
];

function atLevel(level: KnownByLevel | null, partial: Partial<NodeListInput> = {}) {
  return nodeListView(input({ nodes: levelled, level, ...partial }));
}

test("the level filter lists the Nodes of one level, for each of the four, and clears", () => {
  assert.deepEqual(ids(atLevel("public").rows), [10]);
  assert.deepEqual(ids(atLevel("littleKnown").rows), [11]);
  assert.deepEqual(ids(atLevel("secret").rows), [12]);
  assert.deepEqual(ids(atLevel("unknown").rows), [13]);
  assert.deepEqual(ids(atLevel(null).rows), [10, 11, 12, 13]);
});

test("a Node whose level is not said is at no level, not even Public", () => {
  const nodes = [{ ...eldermarch, known_by: null }, khazan];
  for (const level of ["public", "littleKnown", "secret", "unknown"] as const) assert.deepEqual(atLevel(level, { nodes }).rows, []);
});

test("the level filter joins the Label chip and the secret text filter: a Node has to pass each one", () => {
  assert.deepEqual(ids(atLevel("unknown", { labelId: TOWN.id }).rows), [13]);
  assert.deepEqual(ids(atLevel("littleKnown", { labelId: TOWN.id }).rows), []);
  assert.deepEqual(ids(atLevel("secret", { secretsOnly: true }).rows), [12]);
  assert.deepEqual(ids(atLevel("public", { secretsOnly: true }).rows), []);
  assert.deepEqual(ids(atLevel("secret", { secretsOnly: true, labelId: PLANET.id }).rows), []);
});

test("the level filter narrows title results and meaning results, whose level is read from the World's Nodes", () => {
  const titleSearch = { query: "a", labelId: null, hits: everyLevel };
  assert.deepEqual(ids(atLevel("littleKnown", { query: "a", titleSearch }).rows), [11]);
  const meaningSearch = { query: "a", result: meaning({}, everyLevel) };
  assert.deepEqual(ids(atLevel("unknown", { mode: "meaning", query: "a", meaningSearch }).rows), [13]);
  assert.deepEqual(ids(atLevel("unknown", { mode: "meaning", query: "a", meaningSearch, secretsOnly: true, labelId: TOWN.id }).rows), [13]);
});

test("an empty list names the level and every other filter that is on", () => {
  const nodes = [levelled[0]];
  assert.equal(atLevel("unknown", { nodes }).emptyMessage, "No Nodes with the level Unknown.");
  assert.equal(atLevel("littleKnown", { nodes, labelId: TOWN.id }).emptyMessage, "No Nodes with this Label and the level Little known.");
  assert.equal(atLevel("public", { nodes, secretsOnly: true }).emptyMessage, "No Nodes with the level Public and a secret text.");
  assert.equal(
    atLevel("secret", { nodes, secretsOnly: true, labelId: TOWN.id }).emptyMessage,
    "No Nodes with this Label, the level Secret and a secret text.",
  );
});

test("a search that the level filter empties says so, and one with no match at all says what it did before", () => {
  const titleSearch = { query: "eld", labelId: null, hits: [eldermarch] };
  assert.equal(atLevel("secret", { query: "eld", titleSearch }).emptyMessage, "No Nodes with the level Secret match.");
  assert.equal(
    atLevel("secret", { query: "eld", titleSearch, secretsOnly: true }).emptyMessage,
    "No Nodes with the level Secret and a secret text match.",
  );
  const meaningSearch = { query: "eld", result: meaning({}, [eldermarch]) };
  assert.equal(atLevel("secret", { mode: "meaning", query: "eld", meaningSearch }).emptyMessage, "No Nodes with the level Secret match.");

  const noHits = { query: "zzz", labelId: null, hits: [] };
  assert.equal(atLevel("secret", { query: "zzz", titleSearch: noHits }).emptyMessage, "No Nodes match.");
  const nothing = { query: "zzz", result: meaning({}) };
  assert.equal(atLevel("secret", { mode: "meaning", query: "zzz", meaningSearch: nothing }).emptyMessage, "Nothing in this World matches.");
  // Nothing is said while the engine has not answered.
  assert.equal(atLevel("secret", { query: "eld" }).emptyMessage, null);
});

test("a search cut short names each filter that only saw what the engine returned", () => {
  const hits: ListNode[] = Array.from({ length: 20 }, (_, i) => ({ id: 200 + i, title: `Lamp ${i}`, hook: "", labels: [TOWN] }));
  const byTitle = (n: number, partial: Partial<NodeListInput>) =>
    atLevel("secret", { query: "lamp", titleSearch: { query: "lamp", labelId: partial.labelId ?? null, hits: hits.slice(0, n) }, ...partial })
      .notices.map((notice) => notice.text);
  // The engine applies the Label chip to a title search itself, so it is never named there.
  assert.deepEqual(byTitle(20, { labelId: TOWN.id }), [
    "Title search returns at most 20 matches, and the level filter only applies to those. Other matches may be missing.",
  ]);
  assert.deepEqual(byTitle(20, { secretsOnly: true }), [
    "Title search returns at most 20 matches, and the level and secret text filters only apply to those. Other matches may be missing.",
  ]);
  assert.deepEqual(byTitle(19, {}), []);

  const meaningSearch = { query: "lantern", result: meaning({}, TEN_HITS) };
  const byMeaning = (level: KnownByLevel | null, partial: Partial<NodeListInput>) =>
    atLevel(level, { mode: "meaning", query: "lantern", meaningSearch, ...partial }).notices.map((notice) => notice.text);
  assert.deepEqual(byMeaning("secret", {}), [
    "Search by meaning returns at most 10 matches, and the level filter only applies to those. Other matches may be missing.",
  ]);
  assert.deepEqual(byMeaning("secret", { labelId: TOWN.id, secretsOnly: true }), [
    "Search by meaning returns at most 10 matches, and the Label, level and secret text filters only apply to those. Other matches may be missing.",
  ]);
  assert.deepEqual(byMeaning(null, { labelId: TOWN.id }), [
    "Search by meaning returns at most 10 matches, and the Label filter only applies to those. Other matches may be missing.",
  ]);
});

test("the level filter applies in the DM's view alone, and is on again when View as ends", () => {
  assert.equal(nodeList.levelFilterFor("secret", null), "secret");
  assert.equal(nodeList.levelFilterFor(null, null), null);
  for (const viewer of [10, 0]) assert.equal(nodeList.levelFilterFor("secret", viewer), null);
});

test("opening a Node's card keeps the level filter only when the Node is at that level", () => {
  assert.equal(nodeList.keepLevelFilter("secret", levelled[2]), "secret");
  assert.equal(nodeList.keepLevelFilter("secret", levelled[0]), null);
  assert.equal(nodeList.keepLevelFilter("public", { known_by: null }), null);
  // A new child is not loaded yet, so its level is not known.
  assert.equal(nodeList.keepLevelFilter("public", undefined), null);
  assert.equal(nodeList.keepLevelFilter(null, levelled[0]), null);
});
