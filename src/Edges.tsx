import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Calendar } from "./calendar";
import type { NodeData } from "./Nodes";
import { containmentHint } from "./containment";
import { useWorldRevision } from "./WorldRevision";
import { useLabelHighlight } from "./LabelHighlight";
import { EdgeStateControls } from "./EdgeControls";
import { edgeStateWords } from "./edgeState";
import type { KnownByLevel } from "./knownBy";
import { EdgeDateFields } from "./EdgeDateFields";
import { CardSection } from "./CardSection";
import { VocabHint } from "./VocabHint";
import { useCalendar } from "./useCalendar";
import { edgeDatesById, type EdgeDates } from "./edgeDates";
import { edgeKnownBy, type AudienceNode } from "./audiences";
import { KnownByField } from "./KnownByPicker";
import { knownById, secretsById, type EdgeKnownBy, type KnownBy, type KnownByContent } from "./knownBy";
import { cardEdgesInView, edgeKnownByShown, noEdgesText, showsKnownBy, visibleNodeIds } from "./secretNodes";
import type { ViewAs } from "./viewAs";

// The first Edges of a card have their Known by lists from the start; the lists of later ones wait until they are near
// the screen.
const PICKERS_AT_ONCE = 10;

export interface EdgeData {
  id: number;
  source: number;
  target: number;
  predicate: string;
  time_state: "current" | "past";
  certainty: "canon" | "rumor";
  containment: boolean;
  /** True for a secret link, which follows its secret and has no picker (ADR 0034). */
  secret: boolean;
  /** How widely the Edge is known (ADR 0034). Null during View as, where the engine does not say. */
  level: KnownByLevel | null;
  direction: "outgoing" | "incoming";
  other_id: number;
  other_title: string;
}

// The Edges section of an index card. Rules (self-loops, blank predicates, defaults)
// come from the World Engine; this section only displays results and sends commands.
// Writes go through the World revision context, so every open view reloads, not only this list.
export function Edges({
  node,
  worldPath,
  others,
  viewAs,
  open,
  onToggle,
}: {
  node: NodeData;
  worldPath: string;
  others: NodeData[];
  // The View as Audience (null for the DM). During View as the card shows only what the Audience knows.
  viewAs: ViewAs;
  open: boolean;
  onToggle: () => void;
}) {
  const { revision, mutate } = useWorldRevision();
  const { blockedEdges, audienceEdges } = useLabelHighlight();
  const [edges, setEdges] = useState<EdgeData[]>([]);
  const [error, setError] = useState("");
  // Read once for the whole list; each Edge's date fields get it as a prop.
  const calendar = useCalendar(worldPath);
  // The dates of every Edge in this list, read in one request (not one per row).
  const [datesList, setDatesList] = useState<EdgeDates[]>([]);
  const [targetId, setTargetId] = useState<number | "">("");
  const [predicate, setPredicate] = useState("");
  const [containment, setContainment] = useState(false);

  const hasCalendar = calendar !== null;
  useEffect(() => {
    if (!hasCalendar) {
      setDatesList([]);
      return;
    }
    let current = true;
    invoke<EdgeDates[]>("edge_dates_of_node", { worldPath, nodeId: node.id })
      .then((found) => {
        if (current) setDatesList(found);
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, node.id, revision, hasCalendar]);
  const datesByEdge = useMemo(() => edgeDatesById(datesList), [datesList]);
  // The Edges and the Known by of every Edge in this list, read together (ADR 0034) and set together. The Known by values
  // are null until read, and stay null if their read fails: an Audience then sees no Edge rather than an unchecked one.
  const [knownList, setKnownList] = useState<EdgeKnownBy[] | null>(null);
  useEffect(() => {
    let current = true;
    const knownBy = invoke<EdgeKnownBy[]>("edge_known_by_of_node", { worldPath, nodeId: node.id }).then(
      (found) => found,
      (e) => {
        if (current) setError(String(e));
        return null;
      },
    );
    Promise.all([invoke<EdgeData[]>("node_edges", { worldPath, nodeId: node.id }), knownBy])
      .then(([found, knownFound]) => {
        if (!current) return;
        setEdges(found);
        setKnownList(knownFound);
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, node.id, revision]);
  // Null while the values are unread or their read failed, so nothing reads as "known to everyone".
  const knownByEdge = useMemo(() => (knownList === null ? null : knownById(knownList)), [knownList]);
  // The secrets each secret link comes from, read in the same batch (ADR 0034).
  const secretsByEdge = useMemo(() => (knownList === null ? null : secretsById(knownList)), [knownList]);
  // What the card draws: during View as no Edge to a Node the Audience does not see, and none it is left out of (ADR 0034).
  const knownBy = showsKnownBy(viewAs);
  const shownEdges = cardEdgesInView(edges, knownByEdge, visibleNodeIds(others, viewAs), viewAs);
  const emptyText = noEdgesText(edges.length, shownEdges.length);

  // Runs a write. Returns whether it succeeded; the reload comes from the revision moving.
  async function run(command: string, args: Record<string, unknown>) {
    try {
      await mutate(command, args);
      setError("");
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  }

  async function addEdge() {
    const added = await run("create_edge", {
      source: node.id,
      target: targetId,
      predicate,
      containment,
    });
    if (added) {
      setTargetId("");
      setPredicate("");
      setContainment(false);
    }
  }

  return (
    <CardSection id="edges" title="Edges" open={open} onToggle={onToggle}>
      {emptyText !== null && <p>{emptyText}</p>}
      <ul>
        {shownEdges.map((e, index) => (
          <EdgeRow
            key={e.id}
            edge={e}
            worldPath={worldPath}
            calendar={calendar}
            dates={datesByEdge.get(e.id) ?? null}
            ownTitle={node.title}
            onRename={(p) => run("rename_edge", { id: e.id, predicate: p })}
            onDelete={() => run("delete_edge", { id: e.id })}
            onContainmentChange={(on) => run("set_edge_containment", { id: e.id, containment: on })}
            blocked={blockedEdges.has(e.id)}
            blockedByDelete={audienceEdges.has(e.id)}
            known={knownByEdge?.get(e.id) ?? null}
            secrets={secretsByEdge?.get(e.id) ?? []}
            knownBy={edgeKnownByShown(viewAs, knownByEdge)}
            nodes={others}
            pickerWaits={index >= PICKERS_AT_ONCE}
            onSaveKnownBy={(content) => run("set_edge_known_by", { edgeId: e.id, knownBy: content })}
          />
        ))}
      </ul>
      {knownBy && (
        <form
          onSubmit={(ev) => {
            ev.preventDefault();
            if (targetId !== "" && predicate.trim() !== "") void addEdge();
          }}
        >
          <label>
            {containment ? "Container (target) Node" : "Target Node"}
            <select value={targetId} onChange={(ev) => setTargetId(ev.target.value === "" ? "" : Number(ev.target.value))}>
              <option value="">Choose a Node</option>
              {others.map((o) => (
                <option key={o.id} value={o.id}>
                  {o.title}
                </option>
              ))}
            </select>
          </label>
          <label>
            Predicate
            <input value={predicate} placeholder="e.g. secretly funds" onChange={(ev) => setPredicate(ev.target.value)} />
          </label>
          <label>
            <input type="checkbox" checked={containment} onChange={(ev) => setContainment(ev.target.checked)} /> Containment
          </label>{" "}
          <VocabHint term="Containment">?</VocabHint>
          {containment && (
            <p className="containment-hint">
              {containmentHint(node.title, others.find((o) => o.id === targetId)?.title ?? "")}
            </p>
          )}
          <button type="submit" disabled={targetId === "" || predicate.trim() === ""}>
            Add Edge
          </button>
        </form>
      )}
      {error && <p role="alert">{error}</p>}
    </CardSection>
  );
}

function EdgeRow({
  edge,
  worldPath,
  calendar,
  dates,
  ownTitle,
  onRename,
  onDelete,
  onContainmentChange,
  blocked,
  blockedByDelete,
  known,
  secrets,
  knownBy,
  nodes,
  pickerWaits,
  onSaveKnownBy,
}: {
  edge: EdgeData;
  worldPath: string;
  calendar: Calendar | null;
  dates: EdgeDates | null;
  ownTitle: string;
  onRename: (predicate: string) => Promise<boolean>;
  onDelete: () => Promise<boolean>;
  onContainmentChange: (containment: boolean) => Promise<boolean>;
  // True when a refused calendar edit would break this Edge's dates (ticket 14).
  blocked: boolean;
  // True when a refused Node delete would leave this Edge with no Audience (ADR 0028).
  blockedByDelete: boolean;
  // Who knows this Edge (ADR 0034), or null until read.
  known: KnownBy | null;
  // The secrets a secret link comes from, named by the engine. Empty for an ordinary Edge.
  secrets: string[];
  // False during View as: no level badge and no Known by field, so no list of who knows an Edge is drawn.
  knownBy: boolean;
  nodes: AudienceNode[];
  // True when the field's checkboxes may wait until the row is near the screen.
  pickerWaits: boolean;
  onSaveKnownBy: (content: KnownByContent) => Promise<boolean>;
}) {
  const [draft, setDraft] = useState(edge.predicate);
  const outgoing = edge.direction === "outgoing";
  const from = outgoing ? ownTitle : edge.other_title;
  const to = outgoing ? edge.other_title : ownTitle;
  const view = known && knownBy ? edgeKnownBy(edge, known, secrets) : null;

  return (
    <li className={blocked || blockedByDelete ? "edge-row blocked-by-calendar" : "edge-row"}>
      <span>{outgoing ? "Outgoing" : "Incoming"}: </span>
      <span>
        {from} —{edge.predicate}→ {to}
      </span>
      {blocked && <span> [Blocks calendar edit]</span>}
      {blockedByDelete && <span> [Blocks delete]</span>}
      {view?.badge && <span className="audience-badge"> [{view.badge}]</span>}
      {view?.knowers && <span> {view.knowers}</span>}
      {edge.containment && <span> (containment: child to container)</span>}{" "}
      <label>
        <input
          type="checkbox"
          aria-label={`Containment for edge ${edge.id}`}
          checked={edge.containment}
          onChange={(ev) => void onContainmentChange(ev.target.checked)}
        />{" "}
        Containment
      </label>{" "}
      <VocabHint term="Containment">?</VocabHint>{" "}
      <span>{edgeStateWords(edge)}</span>{" "}
      <EdgeStateControls edge={edge} />{" "}
      <EdgeDateFields edgeId={edge.id} calendar={calendar} dates={dates} />{" "}
      {view?.source && <span> {view.source}</span>}{" "}
      {known && view?.editable && (
        <KnownByField
          subject={`edge ${edge.id}`}
          nodes={nodes}
          knownBy={known}
          onSave={onSaveKnownBy}
          waits={pickerWaits}
        />
      )}{" "}
      <input
        aria-label={`New predicate for edge ${edge.id}`}
        value={draft}
        onChange={(ev) => setDraft(ev.target.value)}
      />
      <button type="button" disabled={draft.trim() === "" || draft.trim() === edge.predicate} onClick={() => void onRename(draft)}>
        Rename
      </button>{" "}
      <button type="button" onClick={() => void onDelete()}>
        Delete Edge
      </button>
    </li>
  );
}
