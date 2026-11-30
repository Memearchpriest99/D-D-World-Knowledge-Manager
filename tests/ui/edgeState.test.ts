// Pins how an Edge's Time State and Certainty are shown in words, styles and tree lines.
import { test } from "node:test";
import assert from "node:assert/strict";
import { edgeClasses, edgeLabel, edgeStateWords } from "../../src/edgeState.ts";

test("a current canon Edge is described in words as Current and Canon", () => {
  assert.equal(edgeStateWords({ time_state: "current", certainty: "canon" }), "Current · Canon");
});

test("a past rumor Edge is described in words as Past and Rumor", () => {
  assert.equal(edgeStateWords({ time_state: "past", certainty: "rumor" }), "Past · Rumor");
  assert.equal(edgeStateWords({ time_state: "past", certainty: "canon" }), "Past · Canon");
  assert.equal(edgeStateWords({ time_state: "current", certainty: "rumor" }), "Current · Rumor");
});

test("a current canon Edge is drawn with no ghosted style class", () => {
  assert.deepEqual(edgeClasses({ time_state: "current", certainty: "canon" }), []);
});

test("a past Edge takes the past class, a rumor the rumor class, and one that is both takes both", () => {
  assert.deepEqual(edgeClasses({ time_state: "past", certainty: "canon" }), ["past"]);
  assert.deepEqual(edgeClasses({ time_state: "current", certainty: "rumor" }), ["rumor"]);
  assert.deepEqual(edgeClasses({ time_state: "past", certainty: "rumor" }), ["past", "rumor"]);
});

test("the label carries a text cue for each ghosted state, not only the line style", () => {
  assert.equal(edgeLabel("secretly funds", { time_state: "current", certainty: "canon" }), "secretly funds");
  assert.equal(edgeLabel("secretly funds", { time_state: "current", certainty: "rumor" }), "secretly funds ?");
  assert.equal(edgeLabel("was married to", { time_state: "past", certainty: "canon" }), "was married to (past)");
  assert.equal(edgeLabel("was married to", { time_state: "past", certainty: "rumor" }), "was married to (past) ?");
});
// Tree mode used to force every link solid. Ghosted (past and rumored) links must keep their line style.
test("tree mode does not force every link to a solid line", async () => {
  const { readFileSync } = await import("node:fs");
  const theme = readFileSync(new URL("../../src/theme.ts", import.meta.url), "utf8");
  assert.doesNotMatch(theme, /"line-style":\s*"solid"/);
});
