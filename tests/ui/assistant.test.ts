// Pins what the lore assistant shows: citations as chips inside the answer, the chips under it, no word
// about including secrets (ADR 0034, amendment of 2026-12-30), the notice when AI is off, the conversation value the panel keeps, and the saved list (ticket 10).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as assistant from "../../src/assistant.ts";
import {
  answerChips,
  answerSegments,
  assistantOffNotice,
  newConversation,
  withTurn,
  questionCount,
  withSaved,
  withoutSaved,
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

test("a conversation starts empty and grows one turn at a time without changing the old value", () => {
  const start = newConversation();
  assert.deepEqual(start, { turns: [] });
  const one = withTurn(start, { question: "What is Harasia?", answer: answer({ text: "A city [7]." }) });
  assert.equal(one.turns.length, 1);
  assert.equal(start.turns.length, 0);
  const two = withTurn(one, { question: "Who rules it?", answer: answer({ text: "The Duke." }) });
  assert.deepEqual(two.turns.map((t) => t.question), ["What is Harasia?", "Who rules it?"]);
});

test("the assistant, the search and the Eras settings say nothing about including secrets", () => {
  assert.deepEqual(Object.keys(assistant).filter((name) => /secret/i.test(name)), []);
  const files = ["LoreAssistant.tsx", "assistant.ts", "NodeSearch.tsx", "Nodes.tsx", "nodeList.ts", "ErasSettings.tsx", "eras.ts"];
  const gone = [
    /include\s+DM\s+Secrets/i,
    /DM\s+Secrets\s+are\s+included/i,
    /unless\s+secrets\s+are\s+included/i,
    /could\s+read\s+DM\s+Secrets/i,
    /searched\s+DM\s+Secrets/i,
    /\bRead\s+DM\s+Secrets/i,
  ];
  const found = files.flatMap((file) => {
    const text = readFileSync(new URL(`../../src/${file}`, import.meta.url), "utf8");
    return gone.filter((words) => words.test(text)).map((words) => `src/${file}: ${words}`);
  });
  assert.deepEqual(found, []);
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
  return { id, kind: "assistant", title: id, createdMs: updatedMs, updatedMs, turns: 1, ...partial };
}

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

test("the saved list counts questions", () => {
  assert.equal(questionCount(1), "1 question");
  assert.equal(questionCount(3), "3 questions");
});
