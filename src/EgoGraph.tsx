import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import cytoscape, { type Core, type ElementDefinition } from "cytoscape";
import type { NodeData } from "./Nodes";
import { graphStyle, watchTheme } from "./theme";
import { useWorldRevision } from "./WorldRevision";

// An Edge as the World Engine returns it inside a neighbourhood. Direction is
// source -> target; the engine has already filtered to current, canon Edges.
interface GraphEdge {
  id: number;
  source: number;
  target: number;
  predicate: string;
  time_state: "current" | "past";
  certainty: "canon" | "rumor";
  containment: boolean;
}

// One batch of a neighbourhood. Nodes are nearest first; `truncated` means more follow at offset + returned.
interface Neighbourhood {
  focus_id: number;
  hops: number | "all";
  total: number;
  offset: number;
  returned: number;
  truncated: boolean;
  nodes: { node: NodeData; hops: number }[];
  edges: GraphEdge[];
}

interface HoverCard {
  title: string;
  labels: string;
  hook: string;
  x: number;
  y: number;
}

// The ego-graph canvas. Rules (which Nodes and Edges are in range) come from the
// World Engine; this component only lays out and draws the result.
export function EgoGraph({
  worldPath,
  focusId,
  onRecentre,
  onOpenCard,
}: {
  worldPath: string;
  focusId: number;
  onRecentre: (id: number) => void;
  onOpenCard: (id: number) => void;
}) {
  // Any World write (Edges, Labels, text, children, deletions) moves the revision, so the canvas redraws at its hop range.
  const { revision } = useWorldRevision();
  const [hops, setHops] = useState<1 | 2>(1);
  const [hood, setHood] = useState<Neighbourhood | null>(null);
  const [hover, setHover] = useState<HoverCard | null>(null);
  const [error, setError] = useState("");
  // Bumped when the colour scheme or contrast preference changes, so the canvas is restyled.
  const [themeVersion, setThemeVersion] = useState(0);
  const containerRef = useRef<HTMLDivElement>(null);
  // Cytoscape handlers are bound once per graph, so they read the latest callbacks here.
  const callbacks = useRef({ onRecentre, onOpenCard });
  callbacks.current = { onRecentre, onOpenCard };

  useEffect(() => watchTheme(() => setThemeVersion((v) => v + 1)), []);

  useEffect(() => {
    let cancelled = false;
    invoke<Neighbourhood>("neighbourhood", { worldPath, focusId, hops })
      .then((result) => {
        if (!cancelled) {
          setHood(result);
          setError("");
        }
      })
      .catch((e) => {
        if (!cancelled) setError(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [worldPath, focusId, hops, revision]);

  useEffect(() => {
    if (!hood || !containerRef.current) return;
    const cy: Core = cytoscape({
      container: containerRef.current,
      elements: toElements(hood),
      style: graphStyle(),
      layout: {
        name: "concentric",
        // The focus sits in the centre; hop-1 Nodes form the next ring, hop-2 the outer ring.
        concentric: (node) => 3 - (node.data("hops") as number),
        levelWidth: () => 1,
        minNodeSpacing: 36,
        padding: 40,
        animate: false,
      },
    });

    cy.on("tap", "node", (evt) => {
      callbacks.current.onRecentre(Number(evt.target.id()));
    });
    cy.on("mouseover", "node", (evt) => {
      const node = evt.target;
      // Hovering brings the Node, its neighbours and their Edges back to full strength.
      cy.elements().removeClass("lit");
      node.closedNeighborhood().addClass("lit");
      const pos = node.renderedPosition();
      setHover({
        title: node.data("title"),
        labels: node.data("labels"),
        hook: node.data("hook"),
        x: pos.x,
        y: pos.y,
      });
    });
    cy.on("mouseout", "node", () => {
      cy.elements().removeClass("lit");
      setHover(null);
    });
    cy.on("pan zoom drag", () => setHover(null));

    return () => {
      cy.destroy();
    };
  }, [hood, themeVersion]);

  return (
    <section aria-label="Ego-graph" className="graph-section">
      <h3>Neighbourhood</h3>
      <div role="group" aria-label="Hop range" className="graph-toolbar">
        <button type="button" aria-pressed={hops === 1} onClick={() => setHops(1)}>
          1 Hop
        </button>
        <button type="button" aria-pressed={hops === 2} onClick={() => setHops(2)}>
          2 Hops
        </button>
        <button type="button" disabled={!hood} onClick={() => callbacks.current.onOpenCard(focusId)}>
          Open Full Card
        </button>
      </div>
      <p className="muted graph-hint">
        Arrows point from source to target. Labels are Predicates. Hop-2 Nodes are dimmed. Click a Node to re-centre.
      </p>
      <div className="graph-stage">
        <div ref={containerRef} className="graph-canvas" data-testid="ego-graph" />
        {hover && (
          <div role="tooltip" className="graph-tooltip" style={{ left: hover.x + 14, top: hover.y + 14 }}>
            <strong>{hover.title}</strong>
            {hover.labels && <div>{hover.labels}</div>}
            {hover.hook && <div>{hover.hook}</div>}
          </div>
        )}
      </div>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}

function toElements(hood: Neighbourhood): ElementDefinition[] {
  const far = new Set(hood.nodes.filter((n) => n.hops === 2).map((n) => n.node.id));
  const nodes: ElementDefinition[] = hood.nodes.map((n) => ({
    data: {
      id: String(n.node.id),
      title: n.node.title,
      hook: n.node.hook,
      labels: n.node.labels.map((l) => l.name).join(", "),
      hops: n.hops,
    },
    classes: [n.hops === 0 ? "focus" : "", n.hops === 2 ? "far" : ""].filter(Boolean).join(" "),
  }));
  const edges: ElementDefinition[] = hood.edges.map((e) => ({
    data: {
      id: `e${e.id}`,
      source: String(e.source),
      target: String(e.target),
      predicate: e.predicate,
      // Rumors carry a "?" marker in the label. Phase 1 only returns current, canon Edges.
      label: e.certainty === "rumor" ? `${e.predicate} ?` : e.predicate,
    },
    classes: [
      far.has(e.source) || far.has(e.target) ? "far" : "",
      e.time_state === "past" ? "past" : "",
      e.certainty === "rumor" ? "rumor" : "",
    ]
      .filter(Boolean)
      .join(" "),
  }));
  return [...nodes, ...edges];
}
