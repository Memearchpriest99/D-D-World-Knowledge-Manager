import { useEffect, useId, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { NodeData } from "./Nodes";
import { useWorldRevision } from "./WorldRevision";
import { useFlushRegistry } from "./FlushContext";
import { flushThen } from "./flush";
import { edgeStateWords } from "./edgeState";
import { useAiState } from "./AiPanel";
import { KnownByChoice } from "./KnownByPicker";
import { contentSentence, isPublic } from "./knownBy";
import {
  EVENT_KNOWN_BY_NOTE,
  acceptEdgeArgs,
  aiEdgeLine,
  aiFlipFor,
  aiPredicateFor,
  aiSuggestionsMessage,
  canAskAi,
  canAccept,
  createEventArgs,
  currentKnownBy,
  edgeCreatedMessage,
  historicalEventMessage,
  knowerChoices,
  markedPastMessage,
  sessionLogWarning,
  startingKnownBy,
  swapDirection,
  type AiFlipSuggestion,
  type AiPredicateSuggestion,
  type AiSessionSuggestions,
  type EdgeDraft,
  type EndEdgeGroup,
  type EndEdgeProposal,
  type KnownByNode,
  type NewEdgeProposal,
  type ConvertProposal,
  type RowKnownBy,
  type SessionProposals,
} from "./proposals";

export const NOTHING_TO_REVIEW = "Nothing to review. Mention other Nodes with @ in a bullet to get proposals.";
const DISMISSED = "Proposal dismissed.";
const AI_REJECTED = "AI suggestion rejected.";

// The Proposals section of a Session Log's card (ticket 29). The engine derives every proposal from the
// saved bullets; this section only shows them and sends writes through mutate, after flushing pending typing.
// It reloads when the World revision moves, and recomputes when opened or refreshed by hand.
export function SessionProposalsSection({
  node,
  nodes,
  worldPath,
  onOpenNode,
}: {
  node: NodeData;
  // Every Node of the World, so a secret end and the picker's choices are known (ADR 0034).
  nodes: KnownByNode[];
  worldPath: string;
  onOpenNode: (id: number) => void;
}) {
  const { revision, mutate } = useWorldRevision();
  const flushes = useFlushRegistry();
  const [proposals, setProposals] = useState<SessionProposals | null>(null);
  const [error, setError] = useState("");
  const [announcement, setAnnouncement] = useState("");
  const [busy, setBusy] = useState(false);
  const [created, setCreated] = useState<{ id: number; title: string } | null>(null);
  const baseId = useId();
  // The newest load wins, so an older answer cannot overwrite a later one.
  const latestLoad = useRef(0);
  // Model-assisted proposals (ticket 09): asked for on demand, kept until another Node is shown. Rejecting one
  // only hides it; nothing is written.
  const aiState = useAiState();
  const [ai, setAi] = useState<AiSessionSuggestions | null>(null);
  const [rejected, setRejected] = useState<Set<string>>(new Set());
  const [asking, setAsking] = useState(false);

  useEffect(() => {
    setAi(null);
    setRejected(new Set());
  }, [worldPath, node.id]);

  async function askAi() {
    setAsking(true);
    setAnnouncement("Asking the model…");
    try {
      const found = await flushThen(flushes, () =>
        invoke<AiSessionSuggestions>("ai_session_proposals", { worldPath, sessionNodeId: node.id }),
      );
      setAi(found);
      setRejected(new Set());
      setError("");
      setAnnouncement(aiSuggestionsMessage(found));
    } catch (e) {
      setAnnouncement("");
      setError(String(e));
    } finally {
      setAsking(false);
    }
  }

  function rejectAi(fingerprints: string[]) {
    setRejected((r) => new Set([...r, ...fingerprints]));
    setAnnouncement(AI_REJECTED);
  }

  async function load() {
    const mine = ++latestLoad.current;
    const found = await invoke<SessionProposals>("session_proposals", { worldPath, sessionNodeId: node.id });
    if (mine === latestLoad.current) setProposals(found);
  }

  // Opening or refreshing flushes pending card typing first, so the proposals follow what the DM typed.
  function reload(flush: boolean) {
    const run = flush ? flushThen(flushes, load) : load();
    run.catch((e) => setError(String(e)));
  }

  // A saved write (including autosave) moves the revision; the proposals follow the saved text.
  useEffect(() => {
    reload(false);
  }, [worldPath, node.id, revision]);

  // Runs one action after pending typing is saved. Its message is announced politely.
  async function act(work: () => Promise<string>) {
    setBusy(true);
    try {
      const message = await flushThen(flushes, work);
      setError("");
      setAnnouncement(message);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const count = proposals ? proposals.count : null;
  const warning = sessionLogWarning({ known_by: node.known_by, traits: node.traits }, nodes);
  const endGroups: EndEdgeGroup[] = proposals ? proposals.endEdgeGroups : [];
  const newEdges: NewEdgeProposal[] = proposals ? proposals.newEdges : [];
  const newEdgesHeadingId = `${baseId}-new-edges`;

  return (
    <details className="proposals" open onToggle={(e) => { if (e.currentTarget.open) reload(true); }}>
      <summary>
        Proposals <span className="proposals-count">{count ?? ""}</span>
      </summary>
      <div className="proposals-body">
        <div>
          <button type="button" disabled={busy} onClick={() => reload(true)}>
            Refresh proposals
          </button>
          {canAskAi(aiState, proposals) && (
            <button type="button" disabled={busy || asking} onClick={() => void askAi()}>
              Suggest with AI
            </button>
          )}
        </div>
        {warning && (
          <p role="note" aria-label="Nodes that are not Public, named in this Session Log" className="proposal-note">
            {warning}
          </p>
        )}
        {count === 0 && <p>{NOTHING_TO_REVIEW}</p>}
        {newEdges.length > 0 && (
          <section role="group" aria-labelledby={newEdgesHeadingId} className="proposal-group">
            <h3 id={newEdgesHeadingId}>New Edges</h3>
            <ul className="proposal-list">
              {newEdges.map((p) => (
                <NewEdgeRow
                  key={p.fingerprint}
                  proposal={p}
                  nodes={nodes}
                  busy={busy}
                  ai={aiPredicateFor(ai, p.fingerprint, rejected)}
                  onAcceptAi={(s, row) =>
                    act(async () => {
                      const draft = { sourceId: s.sourceId, sourceTitle: s.sourceTitle, targetId: s.targetId, targetTitle: s.targetTitle };
                      await mutate("accept_session_edge_known_by", acceptEdgeArgs(draft, s.predicate, row));
                      return edgeCreatedMessage(s.sourceTitle, s.predicate, s.targetTitle);
                    })
                  }
                  onRejectAi={(s) => rejectAi(s.fingerprints)}
                  onAccept={(draft, predicate, row) =>
                    act(async () => {
                      await mutate("accept_session_edge_known_by", acceptEdgeArgs(draft, predicate, row));
                      return edgeCreatedMessage(draft.sourceTitle, predicate, draft.targetTitle);
                    })
                  }
                  onDismiss={() =>
                    act(async () => {
                      await mutate("dismiss_proposal", { sessionNodeId: node.id, fingerprint: p.fingerprint });
                      return DISMISSED;
                    })
                  }
                />
              ))}
            </ul>
          </section>
        )}
        {proposals &&
          endGroups.map((group: EndEdgeGroup) => (
            <EndEdgeGroupView
              key={group.nodeId}
              group={group}
              busy={busy}
              aiFlip={(edgeId) => aiFlipFor(ai, edgeId, rejected)}
              onRejectAi={(flip) => rejectAi(flip.fingerprints)}
              onMarkPast={(ids) =>
                act(async () => {
                  await mutate("set_edges_time_state", { ids, state: "past" });
                  return markedPastMessage(ids.length);
                })
              }
              onDismiss={(fingerprints) =>
                act(async () => {
                  // One engine call, so the row is one undo step however many bullets raised its Edge.
                  await mutate("dismiss_proposals", { sessionNodeId: node.id, fingerprints });
                  return DISMISSED;
                })
              }
            />
          ))}
        {proposals?.convert && (
          <ConvertRow
            key={proposals.convert.fingerprint + proposals.convert.title}
            convert={proposals.convert}
            busy={busy}
            notPublic={!isPublic(node.known_by)}
            onConvert={(title, keepKnownBy) =>
              act(async () => {
                const event = await mutate<{ node: { id: number; title: string } }>(
                  "create_historical_event",
                  createEventArgs(node, title, keepKnownBy),
                );
                setCreated({ id: event.node.id, title: event.node.title });
                return historicalEventMessage(event.node.title);
              })
            }
            onDismiss={() =>
              act(async () => {
                await mutate("dismiss_proposal", { sessionNodeId: node.id, fingerprint: proposals.convert!.fingerprint });
                return DISMISSED;
              })
            }
          />
        )}
        {created && (
          <p className="proposals-created">
            Created Historical Event {created.title}.{" "}
            <button type="button" onClick={() => onOpenNode(created.id)} aria-label={`Open Historical Event ${created.title}`}>
              Open it
            </button>
          </p>
        )}
        <p className="proposals-status" role="status">{announcement}</p>
        {error && <p role="alert">{error}</p>}
      </div>
    </details>
  );
}

function NewEdgeRow({
  proposal,
  nodes,
  busy,
  ai,
  onAcceptAi,
  onRejectAi,
  onAccept,
  onDismiss,
}: {
  proposal: NewEdgeProposal;
  nodes: KnownByNode[];
  busy: boolean;
  ai: AiPredicateSuggestion | null;
  onAcceptAi: (s: AiPredicateSuggestion, row: RowKnownBy) => Promise<void>;
  onRejectAi: (s: AiPredicateSuggestion) => void;
  onAccept: (draft: EdgeDraft, predicate: string, row: RowKnownBy) => Promise<void>;
  onDismiss: () => Promise<void>;
}) {
  const predicateId = useId();
  // The direction and the Predicate are local to the row: the first suggestion is never pre-accepted.
  const [draft, setDraft] = useState<EdgeDraft>({
    sourceId: proposal.sourceId,
    sourceTitle: proposal.sourceTitle,
    targetId: proposal.targetId,
    targetTitle: proposal.targetTitle,
  });
  const [predicate, setPredicate] = useState("");
  // Who knows the Edge, in this row only: one field for both Accept buttons, so what is shown is what is sent. It starts
  // as the engine's start (and the notes' Audience when it applies) until the DM changes it.
  const [choice, setChoice] = useState<RowKnownBy | null>(null);
  const knownBy = currentKnownBy(choice ?? startingKnownBy(proposal.knownBy, ai?.namedKnownBy ?? null), nodes);
  const knowers = knowerChoices(nodes, knownBy.newKnower);
  const pair = `${draft.sourceTitle} → ${draft.targetTitle}`;
  const aiLine = ai ? aiEdgeLine(ai) : "";

  return (
    <li className="proposal-row">
      <p className="proposal-pair">{pair}</p>
      <ul className="proposal-evidence" aria-label={`Bullets mentioning ${pair}`}>
        {proposal.evidence.map((e) => (
          <li key={e.bulletIndex}>{e.bulletText}</li>
        ))}
      </ul>
      <KnownByChoice
        subject={pair}
        nodes={knowers}
        content={knownBy.content}
        sentence={contentSentence(knownBy.content, knowers)}
        onChange={(content) => setChoice({ content, newKnower: knownBy.newKnower })}
        waits
      />
      {ai && (
        <AiSuggestionRow
          label={`AI-suggested Edge: ${aiLine}`}
          text={aiLine}
          busy={busy}
          disabled={!canAccept(ai.predicate, knownBy.content)}
          onAccept={() => void onAcceptAi(ai, knownBy)}
          onReject={() => onRejectAi(ai)}
        />
      )}
      <label htmlFor={predicateId}>Predicate</label>
      <input
        id={predicateId}
        value={predicate}
        placeholder="e.g. located in"
        onChange={(e) => setPredicate(e.target.value)}
      />
      <div role="group" aria-label={`Suggested Predicates for ${pair}`} className="chip-row">
        {proposal.suggestedPredicates.map((s) => (
          <button
            key={s}
            type="button"
            className="chip-button"
            aria-label={`Use Predicate ${s} for ${pair}`}
            onClick={() => setPredicate(s)}
          >
            {s}
          </button>
        ))}
      </div>
      <button
        type="button"
        disabled={busy}
        aria-label={`Swap Direction of ${pair}`}
        onClick={() => setDraft((d) => swapDirection(d))}
      >
        Swap Direction
      </button>
      <button
        type="button"
        disabled={busy || !canAccept(predicate, knownBy.content)}
        aria-label={`Accept new Edge ${pair}`}
        onClick={() => void onAccept(draft, predicate, knownBy)}
      >
        Accept
      </button>
      <button type="button" disabled={busy} aria-label={`Dismiss proposal ${pair}`} onClick={() => void onDismiss()}>
        Dismiss
      </button>
    </li>
  );
}

function EndEdgeGroupView({
  group,
  busy,
  aiFlip,
  onRejectAi,
  onMarkPast,
  onDismiss,
}: {
  group: EndEdgeGroup;
  busy: boolean;
  aiFlip: (edgeId: number) => AiFlipSuggestion | null;
  onRejectAi: (flip: AiFlipSuggestion) => void;
  onMarkPast: (ids: number[]) => Promise<void>;
  onDismiss: (fingerprints: string[]) => Promise<void>;
}) {
  const headingId = useId();
  const ids = group.edgeIds;
  return (
    <section role="group" aria-labelledby={headingId} className="proposal-group">
      <div className="proposal-group-head">
        <h3 id={headingId}>Edges of {group.nodeTitle} to end</h3>
        <button
          type="button"
          disabled={busy}
          aria-label={`Mark All Past: ${ids.length} ${ids.length === 1 ? "Edge" : "Edges"} of ${group.nodeTitle}`}
          onClick={() => void onMarkPast(ids)}
        >
          Mark All Past
        </button>
      </div>
      <ul className="proposal-list">
        {group.rows.map((edge: EndEdgeProposal) => {
          const line = edge.line;
          const flip = aiFlip(edge.edgeId);
          return (
            <li key={edge.edgeId} className="proposal-row">
              <span className="proposal-pair">{line}</span>
              {flip && (
                <AiSuggestionRow
                  label={`AI-suggested: mark past: ${line}`}
                  text="Mark past: the session ended it"
                  busy={busy}
                  onAccept={() => void onMarkPast([edge.edgeId])}
                  onReject={() => onRejectAi(flip)}
                />
              )}
              <span className="proposal-state">{edgeStateWords({ time_state: "current", certainty: edge.certainty })}</span>
              <button type="button" disabled={busy} aria-label={`Mark Past: ${line}`} onClick={() => void onMarkPast([edge.edgeId])}>
                Mark Past
              </button>
              <button
                type="button"
                disabled={busy}
                aria-label={`Dismiss proposal: ${line}`}
                onClick={() => void onDismiss(edge.fingerprints)}
              >
                Dismiss
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

// One AI-suggested change on a candidate row: labelled as AI-suggested, accepted or rejected by the DM.
function AiSuggestionRow({
  label,
  text,
  busy,
  disabled = false,
  onAccept,
  onReject,
}: {
  label: string;
  text: string;
  busy: boolean;
  disabled?: boolean;
  onAccept: () => void;
  onReject: () => void;
}) {
  return (
    <div className="proposal-ai" role="group" aria-label={label}>
      <span className="proposal-ai-badge">AI-suggested</span>
      <span className="proposal-ai-text">{text}</span>
      <button type="button" disabled={busy || disabled} aria-label={`Accept ${label}`} onClick={onAccept}>
        Accept
      </button>
      <button type="button" disabled={busy} aria-label={`Reject ${label}`} onClick={onReject}>
        Reject
      </button>
    </div>
  );
}

function ConvertRow({
  convert,
  busy,
  notPublic,
  onConvert,
  onDismiss,
}: {
  convert: ConvertProposal;
  busy: boolean;
  // The Session Log is not known to everyone, so its Known by can carry over to the Event.
  notPublic: boolean;
  onConvert: (title: string, keepKnownBy: boolean) => Promise<void>;
  onDismiss: () => Promise<void>;
}) {
  const headingId = useId();
  const titleId = useId();
  const [title, setTitle] = useState(convert.title);
  // On by default: a log that is not Public gives its Known by to the Event unless the DM turns the switch off.
  const [keepKnownBy, setKeepKnownBy] = useState(true);
  const n = convert.mentionedCount;
  return (
    <section role="group" aria-labelledby={headingId} className="proposal-group">
      <h3 id={headingId}>Convert This Session into a Historical Event</h3>
      <p className="proposal-note">Links the {n} mentioned {n === 1 ? "Node" : "Nodes"}.</p>
      {notPublic && (
        <div>
          <label>
            <input
              type="checkbox"
              role="switch"
              checked={keepKnownBy}
              disabled={busy}
              onChange={(e) => setKeepKnownBy(e.target.checked)}
            />{" "}
            Keep this Session Log's Known by
          </label>
          <p className="proposal-note">{EVENT_KNOWN_BY_NOTE}</p>
        </div>
      )}
      <label htmlFor={titleId}>Title</label>
      <input id={titleId} value={title} onChange={(e) => setTitle(e.target.value)} />
      <div className="proposal-actions">
        <button type="button" disabled={busy} onClick={() => void onConvert(title, keepKnownBy)}>
          Convert
        </button>
        <button type="button" disabled={busy} aria-label="Dismiss the conversion proposal" onClick={() => void onDismiss()}>
          Dismiss
        </button>
      </div>
    </section>
  );
}
