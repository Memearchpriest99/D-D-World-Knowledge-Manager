import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Calendar } from "./calendar";
import type { NodeData } from "./Nodes";
import { containmentHint } from "./containment";
import { useWorldRevision } from "./WorldRevision";
import { useLabelHighlight } from "./LabelHighlight";
import { EdgeStateControls } from "./EdgeControls";
import { edgeStateWords } from "./edgeState";
import { EdgeDateFields } from "./EdgeDateFields";
import { CardSection } from "./CardSection";
import { VocabHint } from "./VocabHint";
import { useCalendar } from "./useCalendar";
import { edgeDatesById, type EdgeDates } from "./edgeDates";
import { audiencesById, edgeKnownBy, type AudienceNode, type EdgeAudiences } from "./audiences";
import { KnownByPicker } from "./KnownByPicker";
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
  // The Edges and the Audiences of every Edge in this list, read together (ADR 0028) and set together. The Audiences are
  // null until read, and stay null if their read fails: an Audience then sees no Edge rather than an unchecked one.
  const [audienceList, setAudienceList] = useState<EdgeAudiences[] | null>(null);
  useEffect(() => {
    let current = true;
    const audiences = invoke<EdgeAudiences[]>("edge_audiences_of_node", { worldPath, nodeId: node.id }).then(
      (found) => found,
      (e) => {
        if (current) setError(String(e));
        return null;
      },
    );
    Promise.all([invoke<EdgeData[]>("node_edges", { worldPath, nodeId: node.id }), audiences])
      .then(([found, audienceFound]) => {
        if (!current) return;
        setEdges(found);
        setAudienceList(audienceFound);
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, node.id, revision]);
  // Null while the lists are unread or their read failed, so nothing reads as "known to everyone".
  const audienceByEdge = useMemo(() => (audienceList === null ? null : audiencesById(audienceList)), [audienceList]);
  // What the card draws: during View as no Edge to a Node the Audience does not see, and none it is left out of (ADR 0034).
  const knownBy = showsKnownBy(viewAs);
  const shownEdges = cardEdgesInView(edges, audienceByEdge, visibleNodeIds(others, viewAs), viewAs);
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
            audiences={audienceByEdge?.get(e.id) ?? []}
            knownBy={edgeKnownByShown(viewAs, audienceByEdge)}
            nodes={others}
            pickerWaits={index >= PICKERS_AT_ONCE}
            onSaveAudiences={(ids) => run("set_edge_audiences", { edgeId: e.id, audienceIds: ids })}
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
  audiences,
  knownBy,
  nodes,
  pickerWaits,
  onSaveAudiences,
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
  // Who knows this Edge (ADR 0028); none means everyone.
  audiences: AudienceNode[];
  // False during View as: no audience badge and no Known by picker, so no list of who knows an Edge is drawn.
  knownBy: boolean;
  nodes: AudienceNode[];
  // True when the picker's checkboxes may wait until the row is near the screen.
  pickerWaits: boolean;
  onSaveAudiences: (audienceIds: number[]) => Promise<boolean>;
}) {
  const [draft, setDraft] = useState(edge.predicate);
  const outgoing = edge.direction === "outgoing";
  const from = outgoing ? ownTitle : edge.other_title;
  const to = outgoing ? edge.other_title : ownTitle;
  const known = edgeKnownBy(edge, audiences);

  return (
    <li className={blocked || blockedByDelete ? "edge-row blocked-by-calendar" : "edge-row"}>
      <span>{outgoing ? "Outgoing" : "Incoming"}: </span>
      <span>
        {from} —{edge.predicate}→ {to}
      </span>
      {blocked && <span> [Blocks calendar edit]</span>}
      {blockedByDelete && <span> [Blocks delete]</span>}
      {knownBy && known.badge && <span className="audience-badge"> [{known.badge}]</span>}
      {knownBy && known.knowers && <span> {known.knowers}</span>}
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
      {knownBy && known.editable && (
        <KnownByPicker
          subject={`edge ${edge.id}`}
          nodes={nodes}
          audiences={audiences}
          onSave={onSaveAudiences}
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
