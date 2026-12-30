// Pins what the lore assistant shows: citations as chips inside the answer, the chips under it, the secrets
// marking, the notice when AI is off, the conversation value the panel keeps, and the saved list (ticket 10).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  answerChips,
  answerSegments,
  assistantOffNotice,
  newConversation,
  secretsMarking,
  withSecrets,
  withTurn,
  readSecrets,
  questionCount,
  withSaved,
  withoutSaved,
  SECRETS_READ_MARK,
  type Answer,
  type ConversationSummary,
} from "../../src/assistant.ts";

function answer(partial: Partial<Answer>): Answer {
  return {
    kind: "answer",
    text: "",
    citations: [],
    provisional: [],
    sources: [],
    hits: [],
    fallback: null,
    includeSecrets: false,
    cancelled: false,
    ...partial,
  };
}

const harasia = { id: 7, title: "Harasia" };
const khazan = { id: 6, title: "Khazan" };

test("a citation the answer names becomes a chip in place of its number", () => {
  assert.deepEqual(answerSegments("Harasia [7] lies in Khazan [6].", [harasia, khazan]), [
    { kind: "text", text: "Harasia " },
    { kind: "cite", id: 7, title: "Harasia" },
    { kind: "text", text: " lies in Khazan " },
    { kind: "cite", id: 6, title: "Khazan" },
    { kind: "text", text: "." },
  ]);
});

test("a bracket with several citations gives a chip for each", () => {
  assert.deepEqual(answerSegments("Both [7, 6]", [harasia, khazan]), [
    { kind: "text", text: "Both " },
    { kind: "cite", id: 7, title: "Harasia" },
    { kind: "cite", id: 6, title: "Khazan" },
  ]);
});

test("brackets that are not citations stay as text", () => {
  assert.deepEqual(answerSegments("See [999] and [the map] [7", [harasia]), [
    { kind: "text", text: "See [999] and [the map] [7" },
  ]);
  assert.deepEqual(answerSegments("", [harasia]), []);
});

test("the chips under an answer are its citations, else the Nodes it drew on", () => {
  assert.deepEqual(answerChips(answer({ citations: [harasia], sources: [harasia, khazan] })), {
    label: "Cited",
    nodes: [harasia],
  });
  assert.deepEqual(answerChips(answer({ sources: [khazan] })), { label: "Drawn from", nodes: [khazan] });
  assert.equal(answerChips(answer({ kind: "notInWorld", text: "I don't have that in your world." })), null);
  assert.equal(answerChips(answer({ kind: "keyword" })), null);
});

test("secrets are marked while a conversation includes them", () => {
  assert.equal(secretsMarking(newConversation()), null);
  assert.equal(
    secretsMarking(withSecrets(newConversation(), true)),
    "DM Secrets are included: answers in this conversation may reveal them. " +
      "The assistant is not told who knows each secret, so it may wrongly say that a character knows one. " +
      "The card shows who does.",
  );
});

test("a conversation starts with secrets off and grows one turn at a time without changing the old value", () => {
  const start = newConversation();
  assert.deepEqual(start, { includeSecrets: false, turns: [] });
  const one = withTurn(start, { question: "What is Harasia?", answer: answer({ text: "A city [7]." }) });
  assert.equal(one.turns.length, 1);
  assert.equal(start.turns.length, 0);
  const on = withSecrets(one, true);
  assert.equal(on.includeSecrets, true);
  assert.equal(on.turns.length, 1);
  assert.equal(one.includeSecrets, false);
});

test("with AI off the assistant explains why and that questions get keyword matches", () => {
  assert.equal(assistantOffNotice("ready", null), null);
  assert.equal(
    assistantOffNotice("unavailable", "No GPU that supports Vulkan was found."),
    "The assistant needs AI, which is off. No GPU that supports Vulkan was found. Questions show keyword matches in titles and hooks instead of an answer.",
  );
  assert.equal(
    assistantOffNotice("starting", null),
    "AI is starting. Until it is ready, questions show keyword matches in titles and hooks.",
  );
});

// Saved conversations (ticket 10, ADR 0023).

function summary(id: string, updatedMs: number, partial: Partial<ConversationSummary> = {}): ConversationSummary {
  return { id, kind: "assistant", title: id, createdMs: updatedMs, updatedMs, turns: 1, readSecrets: false, ...partial };
}

test("a conversation has read secrets once any answer did, whatever its toggle says now", () => {
  const plain = withTurn(newConversation(), { question: "Q", answer: answer({ text: "A" }) });
  assert.equal(readSecrets(plain), false);
  assert.equal(readSecrets(withSecrets(plain, true)), false, "the toggle alone reads nothing");
  const read = withTurn(withSecrets(plain, true), { question: "Q2", answer: answer({ includeSecrets: true }) });
  assert.equal(readSecrets(withSecrets(read, false)), true);
});

test("the saved list shows a just-saved conversation first, replacing its older entry", () => {
  const list = [summary("a", 3), summary("b", 2)];
  assert.deepEqual(
    withSaved(list, summary("b", 4, { turns: 2 })).map((s) => [s.id, s.turns]),
    [
      ["b", 2],
      ["a", 1],
    ],
  );
  assert.deepEqual(
    withSaved(list, summary("c", 5)).map((s) => s.id),
    ["c", "a", "b"],
  );
});

test("a deleted conversation leaves the saved list", () => {
  assert.deepEqual(
    withoutSaved([summary("a", 3), summary("b", 2)], "a").map((s) => s.id),
    ["b"],
  );
});

test("the saved list counts questions and names the secrets mark", () => {
  assert.equal(questionCount(1), "1 question");
  assert.equal(questionCount(3), "3 questions");
  assert.equal(SECRETS_READ_MARK, "Read DM Secrets");
});
