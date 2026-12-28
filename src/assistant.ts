// Words and values for the lore assistant (ticket 05). The shell answers (crates/embeddings assistant.rs);
// this file holds the conversation value the panel keeps, splits an answer into text and citation chips, and
// says what the DM reads about secrets and AI being off. Saved conversations (ticket 10, ADR 0023) are listed
// by their summaries.
import type { AiState } from "./ai";
import type { FallbackReason, LoreHit } from "./loreIndex";

export type AnswerKind = "answer" | "notInWorld" | "keyword";

/** A Node an answer cites or drew on. */
export interface Citation {
  id: number;
  title: string;
}

/** One answer, as ask_lore returns it. */
export interface Answer {
  kind: AnswerKind;
  /** The generated text, the refusal, or empty for keyword results. */
  text: string;
  /** The Nodes the text cites, in order of first citation. */
  citations: Citation[];
  /** The Nodes given to the model as context, best match first. */
  sources: Citation[];
  /** The retrieved Nodes marked Needs detail (ADR 0030): the answer may rest on a guess. */
  provisional: Citation[];
  /** Keyword results, for a keyword answer. */
  hits: LoreHit[];
  fallback: FallbackReason | null;
  includeSecrets: boolean;
  cancelled: boolean;
}

export interface ChatTurn {
  question: string;
  answer: Answer;
}

/** One conversation: a small serialisable value, sent with every question and saved after every answer. */
export interface Conversation {
  includeSecrets: boolean;
  turns: ChatTurn[];
}

export type Segment = { kind: "text"; text: string } | { kind: "cite"; id: number; title: string };

export function newConversation(): Conversation {
  return { includeSecrets: false, turns: [] };
}

export function withTurn(conversation: Conversation, turn: ChatTurn): Conversation {
  return { ...conversation, turns: [...conversation.turns, turn] };
}

export function withSecrets(conversation: Conversation, includeSecrets: boolean): Conversation {
  return { ...conversation, includeSecrets };
}

/** The answer text with each citation ([7] or [7, 6]) of a cited Node replaced by a chip. A bracket that is
 * not wholly citations of these Nodes stays as text. */
export function answerSegments(text: string, citations: Citation[]): Segment[] {
  const segments: Segment[] = [];
  const pushText = (t: string) => {
    if (t === "") return;
    const last = segments[segments.length - 1];
    if (last && last.kind === "text") last.text += t;
    else segments.push({ kind: "text", text: t });
  };
  const pattern = /\[([^\[\]]*)\]/g;
  let at = 0;
  for (const match of text.matchAll(pattern)) {
    const cited = match[1].split(",").map((part) => {
      const id = Number(part.trim().replace(/^#/, ""));
      return /^#?\d+$/.test(part.trim()) ? citations.find((c) => c.id === id) : undefined;
    });
    if (cited.length === 0 || cited.some((c) => c === undefined)) continue;
    pushText(text.slice(at, match.index));
    for (const c of cited as Citation[]) segments.push({ kind: "cite", id: c.id, title: c.title });
    at = match.index + match[0].length;
  }
  pushText(text.slice(at));
  return segments;
}

/** The chips under an answer: what it cites, else the Nodes it drew on. None for a refusal or keyword results. */
export function answerChips(answer: Answer): { label: string; nodes: Citation[] } | null {
  if (answer.kind !== "answer") return null;
  if (answer.citations.length > 0) return { label: "Cited", nodes: answer.citations };
  if (answer.sources.length > 0) return { label: "Drawn from", nodes: answer.sources };
  return null;
}

/** The marking shown while a conversation includes DM Secrets, or null while it does not. */
export function secretsMarking(conversation: Conversation): string | null {
  return conversation.includeSecrets
    ? "DM Secrets are included: answers in this conversation may reveal them. " +
        "The assistant is not told who knows each secret, so it may wrongly say that a character knows one. " +
        "The card shows who does."
    : null;
}

/** Why the assistant cannot answer and what it does instead, or null when AI is on. `reason` is why AI is off
 * (unavailableText), when known. */
export function assistantOffNotice(state: AiState, reason: string | null): string | null {
  switch (state) {
    case "ready":
      return null;
    case "starting":
      return "AI is starting. Until it is ready, questions show keyword matches in titles and hooks.";
    case "unavailable": {
      const why = reason ? ` ${reason}` : "";
      return `The assistant needs AI, which is off.${why} Questions show keyword matches in titles and hooks instead of an answer.`;
    }
  }
}

/** A saved conversation as the list shows it (save_conversation and list_conversations return these). */
export interface ConversationSummary {
  id: string;
  /** An assistant chat, or a saved onboarding summary (ADR 0023; none are made any more, ADR 0037). */
  kind: "assistant" | "onboarding_summary";
  /** The first question, cut short. */
  title: string;
  createdMs: number;
  updatedMs: number;
  turns: number;
  /** True once any answer in it read DM Secrets; it stays true. */
  readSecrets: boolean;
}

/** A saved conversation, reopened (load_conversation). */
export interface SavedConversation {
  summary: ConversationSummary;
  conversation: Conversation;
}

/** The mark on a saved conversation in which any answer read DM Secrets. */
export const SECRETS_READ_MARK = "Read DM Secrets";

/** True once any answer in the conversation read DM Secrets, whatever its toggle says now. */
export function readSecrets(conversation: Conversation): boolean {
  return conversation.turns.some((t) => t.answer.includeSecrets);
}

/** The saved list with a just-saved conversation first, in place of its older entry. */
export function withSaved(list: ConversationSummary[], saved: ConversationSummary): ConversationSummary[] {
  return [saved, ...list.filter((s) => s.id !== saved.id)];
}

/** The saved list without a deleted conversation. */
export function withoutSaved(list: ConversationSummary[], id: string): ConversationSummary[] {
  return list.filter((s) => s.id !== id);
}

export function questionCount(turns: number): string {
  return turns === 1 ? "1 question" : `${turns} questions`;
}
