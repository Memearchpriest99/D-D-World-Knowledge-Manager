import { test } from "node:test";
import assert from "node:assert/strict";
import {
  audiencesById,
  findNodeName,
  knownByBadge,
  knownBySummary,
  knowsName,
  pickerChoices,
  toggleAudience,
  type AudienceNode,
} from "../../src/audiences.ts";

const cult: AudienceNode = { id: 4, title: "Cult of the Seven" };
const merchants: AudienceNode = { id: 9, title: "Merchants" };
const sapphire: AudienceNode = { id: 12, title: "Sapphire Empire" };

test("the batch is keyed by Edge, and an Edge missing from it is known to everyone", () => {
  const byEdge = audiencesById([{ edgeId: 7, audiences: [cult, merchants] }]);

  assert.deepEqual(byEdge.get(7), [cult, merchants]);
  assert.equal(byEdge.get(8), undefined);
});

test("the badge names a single Audience and counts several, and an Edge with none has no badge", () => {
  assert.equal(knownByBadge([]), null);
  assert.equal(knownByBadge([cult]), "Known by Cult of the Seven");
  assert.equal(knownByBadge([cult, merchants]), "Known by 2 Nodes");
});

test("the summary says everyone knows an Edge with no Audience, and names the Audiences otherwise", () => {
  assert.match(knownBySummary([]), /Known to everyone/);
  assert.equal(knownBySummary([cult, merchants]), "Known by Cult of the Seven, Merchants.");
});

test("toggling an Audience adds it, removes it again, and keeps the ids sorted and unique", () => {
  assert.deepEqual(toggleAudience([], 9), [9]);
  assert.deepEqual(toggleAudience([9], 4), [4, 9]);
  assert.deepEqual(toggleAudience([4, 9], 9), [4]);
});

test("the picker lists the selected Nodes first, then the matches for the query", () => {
  const nodes = [merchants, sapphire, cult];

  assert.deepEqual(
    pickerChoices(nodes, [12], "").map((n) => n.id),
    [12, 9, 4],
  );
  assert.deepEqual(
    pickerChoices(nodes, [], "  CULT ").map((n) => n.id),
    [4],
  );
});

test("the picker limit never cuts off a selected Node", () => {
  const nodes = [merchants, sapphire, cult];

  assert.deepEqual(
    pickerChoices(nodes, [4], "", 1).map((n) => n.id),
    [4],
  );
});

test("an Edge's picker keeps its wording and its accessible names", () => {
  assert.equal(knownBySummary([]), "Known to everyone. Pick Nodes to limit who knows it.");
  assert.equal(findNodeName("edge 7"), "Find a Node for Known by, edge 7");
  assert.equal(knowsName("Merchants", "edge 7"), "Merchants knows edge 7");
});

test("a secret's picker names the secret in the same way", () => {
  assert.equal(findNodeName("secret 2"), "Find a Node for Known by, secret 2");
  assert.equal(knowsName("Merchants", "secret 2"), "Merchants knows secret 2");
});
