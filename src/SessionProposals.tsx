import { useEffect, useId, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { NodeData } from "./Nodes";
import { useWorldRevision } from "./WorldRevision";
import { useFlushRegistry } from "./FlushContext";
import { flushThen } from "./flush";
import { edgeStateWords } from "./edgeState";
import {
  canAccept,
  createEdgeArgs,
  edgeCreatedMessage,
  endEdgeGroups,
  endEdgeLine,
  fingerprintsForEdge,
  historicalEventMessage,
  markedPastMessage,
  plainBulletText,
  proposalCount,
  swapDirection,
  uniqueEdgeIds,
  type EdgeDraft,
  type EndEdgeGroup,
  type EndEdgeProposal,
  type NewEdgeProposal,
  type ConvertProposal,
  type SessionProposals,
} from "./proposals";

export const NOTHING_TO_REVIEW = "Nothing to review. Mention other Nodes with @ in a bullet to get proposals.";
const DISMISSED = "Proposal dismissed.";

// The Proposals section of a Session Log's card (ticket 29). The engine derives every proposal from the
// saved bullets; this section only shows them and sends writes through mutate, after flushing pending typing.
// It reloads when the World revision moves, and recomputes when opened or refreshed by hand.
export function SessionProposalsSection({
  node,
  worldPath,
  onOpenNode,
}: {
  node: NodeData;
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

  const count = proposals ? proposalCount(proposals) : null;
  const endGroups = proposals ? endEdgeGroups(proposals.bullets.flatMap((b) => b.endEdges)) : [];
  const newEdgeBullets = proposals ? proposals.bullets.filter((b) => b.newEdges.length > 0) : [];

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
        </div>
        {count === 0 && <p>{NOTHING_TO_REVIEW}</p>}
        {newEdgeBullets.map((b) => {
          const headingId = `${baseId}-bullet-${b.bulletIndex}`;
          return (
            <section key={b.bulletIndex} role="group" aria-labelledby={headingId} className="proposal-group">
              <h5 id={headingId}>{plainBulletText(b.bulletText)}</h5>
              <ul className="proposal-list">
                {b.newEdges.map((p) => (
                  <NewEdgeRow
                    key={p.fingerprint}
                    proposal={p}
                    busy={busy}
                    onAccept={(draft, predicate) =>
                      act(async () => {
                        await mutate("create_edge", createEdgeArgs(draft, predicate));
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
          );
        })}
        {proposals &&
          endGroups.map((group: EndEdgeGroup) => (
            <EndEdgeGroupView
              key={group.nodeId}
              group={group}
              busy={busy}
              fingerprintsFor={(edgeId) => fingerprintsForEdge(proposals, edgeId)}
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
            onConvert={(title) =>
              act(async () => {
                const event = await mutate<{ node: { id: number; title: string } }>("create_historical_event", {
                  sessionNodeId: node.id,
                  title: title.trim() === "" ? null : title.trim(),
                });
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
  busy,
  onAccept,
  onDismiss,
}: {
  proposal: NewEdgeProposal;
  busy: boolean;
  onAccept: (draft: EdgeDraft, predicate: string) => Promise<void>;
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
  const pair = `${draft.sourceTitle} → ${draft.targetTitle}`;

  return (
    <li className="proposal-row">
      <p className="proposal-pair">{pair}</p>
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
        disabled={busy || !canAccept(predicate)}
        aria-label={`Accept new Edge ${pair}`}
        onClick={() => void onAccept(draft, predicate)}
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
  fingerprintsFor,
  onMarkPast,
  onDismiss,
}: {
  group: EndEdgeGroup;
  busy: boolean;
  fingerprintsFor: (edgeId: number) => string[];
  onMarkPast: (ids: number[]) => Promise<void>;
  onDismiss: (fingerprints: string[]) => Promise<void>;
}) {
  const headingId = useId();
  const ids = uniqueEdgeIds(group.edges);
  return (
    <section role="group" aria-labelledby={headingId} className="proposal-group">
      <div className="proposal-group-head">
        <h5 id={headingId}>Edges of {group.nodeTitle} to end</h5>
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
        {group.edges.map((edge: EndEdgeProposal) => {
          const line = endEdgeLine(edge);
          return (
            <li key={edge.edgeId} className="proposal-row">
              <span className="proposal-pair">{line}</span>
              <span className="proposal-state">{edgeStateWords({ time_state: "current", certainty: edge.certainty })}</span>
              <button type="button" disabled={busy} aria-label={`Mark Past: ${line}`} onClick={() => void onMarkPast([edge.edgeId])}>
                Mark Past
              </button>
              <button
                type="button"
                disabled={busy}
                aria-label={`Dismiss proposal: ${line}`}
                onClick={() => void onDismiss(fingerprintsFor(edge.edgeId))}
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

function ConvertRow({
  convert,
  busy,
  onConvert,
  onDismiss,
}: {
  convert: ConvertProposal;
  busy: boolean;
  onConvert: (title: string) => Promise<void>;
  onDismiss: () => Promise<void>;
}) {
  const headingId = useId();
  const titleId = useId();
  const [title, setTitle] = useState(convert.title);
  const n = convert.mentionedCount;
  return (
    <section role="group" aria-labelledby={headingId} className="proposal-group">
      <h5 id={headingId}>Convert This Session into a Historical Event</h5>
      <p className="proposal-note">Links the {n} mentioned {n === 1 ? "Node" : "Nodes"}.</p>
      <label htmlFor={titleId}>Title</label>
      <input id={titleId} value={title} onChange={(e) => setTitle(e.target.value)} />
      <div className="proposal-actions">
        <button type="button" disabled={busy} onClick={() => void onConvert(title)}>
          Convert
        </button>
        <button type="button" disabled={busy} aria-label="Dismiss the conversion proposal" onClick={() => void onDismiss()}>
          Dismiss
        </button>
      </div>
    </section>
  );
}
