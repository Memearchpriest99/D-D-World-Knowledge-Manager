import { useEffect, useRef, useState, type FormEvent } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { unavailableText, type AiStatus } from "./ai";
import {
  answerChips,
  answerSegments,
  assistantOffNotice,
  newConversation,
  questionCount,
  secretsMarking,
  withSaved,
  withSecrets,
  withoutSaved,
  withTurn,
  SECRETS_READ_MARK,
  type Answer,
  type ChatTurn,
  type Conversation,
  type ConversationSummary,
  type SavedConversation,
} from "./assistant";
import { fallbackNotice } from "./nodeList";
import { provisionalNote } from "./needsDetail";
import { logUi } from "./diagnostics";

let nextRequest = 1;

// The lore assistant (ticket 05): questions about the World, answered from the top retrieved Nodes with
// clickable citations. Opening it re-checks VRAM. Without AI, questions get keyword matches instead. The
// conversation is a plain value (see assistant.ts), saved in the World after every answer (ticket 10, ADR
// 0023); saved conversations are listed to reopen or delete. Saving and deleting are not undoable.
export function LoreAssistant({ worldPath, onJump }: { worldPath: string; onJump: (nodeId: number) => void }) {
  const [open, setOpen] = useState(false);
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [conversation, setConversation] = useState<Conversation>(newConversation);
  const [question, setQuestion] = useState("");
  const [pending, setPending] = useState<{ id: number; question: string; text: string } | null>(null);
  const [error, setError] = useState("");
  const [conversationId, setConversationId] = useState<string | null>(null);
  const [saved, setSaved] = useState<ConversationSummary[]>([]);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);
  const live = useRef(true);
  const currentWorld = useRef(worldPath);
  currentWorld.current = worldPath;

  useEffect(() => {
    live.current = true;
    let unlisten: (() => void) | null = null;
    listen<AiStatus>("ai-status", (e) => setStatus(e.payload))
      .then((stop) => {
        if (!live.current) stop();
        else unlisten = stop;
      })
      .catch(() => undefined);
    return () => {
      live.current = false;
      unlisten?.();
    };
  }, []);

  // A new World starts a new conversation and lists its saved ones.
  useEffect(() => {
    setConversation(newConversation());
    setConversationId(null);
    setSaved([]);
    setConfirmDelete(null);
    let current = true;
    invoke<ConversationSummary[]>("list_conversations", { worldPath })
      .then((list) => {
        if (current) setSaved(list);
      })
      .catch((err) => {
        if (current) setError(String(err));
      });
    return () => {
      current = false;
    };
  }, [worldPath]);

  async function reloadSaved() {
    const list = await invoke<ConversationSummary[]>("list_conversations", { worldPath });
    if (currentWorld.current === worldPath) setSaved(list);
  }

  // Saves the conversation after an answer: a new saved conversation the first time, then that one.
  async function save(next: Conversation) {
    try {
      const summary = await invoke<ConversationSummary>("save_conversation", {
        worldPath,
        id: conversationId,
        conversation: next,
      });
      if (currentWorld.current !== worldPath) return;
      setConversationId(summary.id);
      setSaved((list) => withSaved(list, summary));
    } catch (err) {
      setError(`The answer was not saved: ${String(err)}`);
    }
  }

  async function openSaved(id: string) {
    if (pending) return;
    setError("");
    setConfirmDelete(null);
    try {
      const opened = await invoke<SavedConversation>("load_conversation", { worldPath, id });
      if (currentWorld.current !== worldPath) return;
      logUi("assistant.history-open", { turns: opened.conversation.turns.length, readSecrets: opened.summary.readSecrets });
      setConversation(opened.conversation);
      setConversationId(id);
    } catch (err) {
      setError(String(err));
    }
  }

  async function deleteSaved(id: string) {
    setError("");
    logUi("assistant.history-delete", { open: id === conversationId });
    try {
      await invoke("delete_conversation", { worldPath, id });
    } catch (err) {
      setError(String(err));
    }
    setConfirmDelete(null);
    if (currentWorld.current !== worldPath) return;
    setSaved((list) => withoutSaved(list, id));
    if (id === conversationId) {
      setConversation(newConversation());
      setConversationId(null);
    }
    // A failed delete may have removed it from the World but not from a Checkpoint: show what is saved now.
    await reloadSaved().catch(() => undefined);
  }

  async function toggle() {
    const opening = !open;
    setOpen(opening);
    if (!opening) return;
    logUi("assistant.open");
    // Memory freed in another program since start-up takes effect now (a running model is never evicted).
    try {
      setStatus(await invoke<AiStatus>("ai_status"));
      const checked = await invoke<AiStatus>("recheck_ai");
      if (live.current) setStatus(checked);
    } catch (err) {
      setError(String(err));
    }
  }

  async function ask(e: FormEvent) {
    e.preventDefault();
    const q = question.trim();
    if (q === "" || pending) return;
    const id = nextRequest++;
    const onToken = new Channel<string>();
    onToken.onmessage = (piece) => setPending((p) => (p && p.id === id ? { ...p, text: p.text + piece } : p));
    setPending({ id, question: q, text: "" });
    setQuestion("");
    setError("");
    logUi("assistant.ask", { request: id, includeSecrets: conversation.includeSecrets, turns: conversation.turns.length });
    try {
      const answer = await invoke<Answer>("ask_lore", { worldPath, requestId: id, conversation, question: q, onToken });
      const next = withTurn(conversation, { question: q, answer });
      setConversation(next);
      await save(next);
    } catch (err) {
      setError(String(err));
      setQuestion(q);
    } finally {
      setPending(null);
    }
  }

  function setIncludeSecrets(on: boolean) {
    logUi("assistant.secrets", { on });
    setConversation((c) => withSecrets(c, on));
  }

  const aiOn = status?.state === "ready";
  const offNotice = status
    ? assistantOffNotice(status.state, status.unavailable ? unavailableText(status.unavailable) : null)
    : null;
  const marking = secretsMarking(conversation);
  return (
    <section className={`lore-assistant${conversation.includeSecrets ? " secrets-included" : ""}`}>
      <h2>
        <button type="button" aria-expanded={open} onClick={() => void toggle()}>
          Lore Assistant
        </button>
      </h2>
      {open && (
        <>
          {offNotice && (
            <p role="status" aria-label="Assistant availability" className="assistant-off">
              {offNotice}
            </p>
          )}
          <div className="assistant-controls">
            <label className={conversation.includeSecrets ? "secrets-on" : undefined}>
              <input
                type="checkbox"
                checked={conversation.includeSecrets}
                disabled={!aiOn || pending !== null}
                onChange={(e) => setIncludeSecrets(e.target.checked)}
              />{" "}
              Include DM Secrets in this conversation
            </label>
            <button
              type="button"
              disabled={pending !== null || conversation.turns.length === 0}
              onClick={() => {
                logUi("assistant.new-conversation");
                setConversation(newConversation());
                setConversationId(null);
              }}
            >
              New Conversation
            </button>
          </div>
          {marking && (
            <p role="status" aria-label="Secrets marking" className="secrets-on">
              {marking}
            </p>
          )}
          {(conversation.turns.length > 0 || pending) && (
            <ol aria-label="Conversation" className="assistant-turns">
              {conversation.turns.map((turn, i) => (
                <TurnView key={i} turn={turn} onJump={onJump} />
              ))}
              {pending && (
                <li className="assistant-turn" aria-busy="true">
                  <p className="assistant-question">{pending.question}</p>
                  <p className="assistant-answer" aria-label="Answer so far">
                    {pending.text || "Thinking…"}
                  </p>
                  <button type="button" onClick={() => void invoke("cancel_lore_answer", { requestId: pending.id })}>
                    Cancel
                  </button>
                </li>
              )}
            </ol>
          )}
          <form onSubmit={(e) => void ask(e)}>
            <input
              type="text"
              aria-label="Ask about your World"
              placeholder={aiOn ? "Ask about your World" : "Search titles and hooks"}
              value={question}
              onChange={(e) => setQuestion(e.target.value)}
            />
            <button type="submit" disabled={pending !== null || question.trim() === ""}>
              Ask
            </button>
          </form>
          {error && <p role="alert">{error}</p>}
          {saved.length > 0 && (
            <div className="assistant-saved">
              <h3>Chat history</h3>
              <ul aria-label="Chat history">
                {saved.map((s) => (
                  <li key={s.id} className={s.id === conversationId ? "current" : undefined}>
                    <button
                      type="button"
                      className="saved-open"
                      aria-current={s.id === conversationId ? "true" : undefined}
                      disabled={pending !== null}
                      onClick={() => void openSaved(s.id)}
                    >
                      {s.title}
                    </button>{" "}
                    <span className="muted">{questionCount(s.turns)}</span>{" "}
                    {s.readSecrets && <span className="secrets-on secrets-read">{SECRETS_READ_MARK}</span>}{" "}
                    {confirmDelete === s.id ? (
                      <span role="group" aria-label="Confirm delete">
                        This deletes it for good, from the World and its automatic copies. It cannot be undone.{" "}
                        <button type="button" className="danger" onClick={() => void deleteSaved(s.id)}>
                          Delete for good
                        </button>{" "}
                        <button type="button" onClick={() => setConfirmDelete(null)}>
                          Keep
                        </button>
                      </span>
                    ) : (
                      <button
                        type="button"
                        aria-label={`Delete ${s.title}`}
                        disabled={pending !== null}
                        onClick={() => setConfirmDelete(s.id)}
                      >
                        Delete
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </>
      )}
    </section>
  );
}

function TurnView({ turn, onJump }: { turn: ChatTurn; onJump: (nodeId: number) => void }) {
  const { answer } = turn;
  const chips = answerChips(answer);
  // The note says when the answer rests on a Node the DM has not settled (ADR 0030). Only answers have one.
  const note = answer.kind === "answer" ? provisionalNote(answer.provisional) : null;
  const cite = (id: number, title: string, key: string) => (
    <button
      key={key}
      type="button"
      className="chip chip-button citation"
      title={`Open ${title}`}
      onClick={() => {
        logUi("assistant.citation", { node: id });
        onJump(id);
      }}
    >
      {title}
    </button>
  );
  return (
    <li className="assistant-turn">
      <p className="assistant-question">{turn.question}</p>
      {answer.kind === "keyword" ? (
        <div className="assistant-answer">
          <p className="lore-fallback">
            {fallbackNotice({ mode: "keyword", fallback: answer.fallback, includeSecrets: false, hits: answer.hits })}
          </p>
          {answer.hits.length === 0 ? (
            <p>Nothing in this World matches.</p>
          ) : (
            <ul aria-label="Keyword matches">
              {answer.hits.map((h) => (
                <li key={h.id}>
                  {cite(h.id, h.title, String(h.id))}
                  {h.hook && <span className="muted"> {h.hook}</span>}
                </li>
              ))}
            </ul>
          )}
        </div>
      ) : (
        <p className={`assistant-answer${answer.kind === "notInWorld" ? " not-in-world" : ""}`}>
          {answerSegments(answer.text, answer.citations).map((s, i) =>
            s.kind === "text" ? <span key={i}>{s.text}</span> : cite(s.id, s.title, `c${i}`),
          )}
          {answer.cancelled && <span className="muted"> (Cancelled)</span>}
        </p>
      )}
      {note && <p className="muted provisional-note" role="note">{note}</p>}
      {chips && (
        <div className="chip-row" role="group" aria-label={chips.label}>
          <span className="muted">{chips.label}:</span> {chips.nodes.map((c) => cite(c.id, c.title, `s${c.id}`))}
        </div>
      )}
      {answer.includeSecrets && <p className="secrets-on muted">This answer could read DM Secrets.</p>}
    </li>
  );
}
