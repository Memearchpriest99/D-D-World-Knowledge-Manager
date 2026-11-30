import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import cytoscape, { type Core, type ElementDefinition } from "cytoscape";
import type { NodeData } from "./Nodes";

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

interface Neighbourhood {
  focus_id: number;
  hops: number;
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
  refreshKey,
}: {
  worldPath: string;
  focusId: number;
  onRecentre: (id: number) => void;
  onOpenCard: (id: number) => void;
  // Changes whenever the Node list reloads, so the canvas redraws after a save or rename.
  refreshKey?: unknown;
}) {
  const [hops, setHops] = useState<1 | 2>(1);
  const [hood, setHood] = useState<Neighbourhood | null>(null);
  const [hover, setHover] = useState<HoverCard | null>(null);
  const [error, setError] = useState("");
  const containerRef = useRef<HTMLDivElement>(null);
  // Cytoscape handlers are bound once per graph, so they read the latest callbacks here.
  const callbacks = useRef({ onRecentre, onOpenCard });
  callbacks.current = { onRecentre, onOpenCard };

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
  }, [worldPath, focusId, hops, refreshKey]);

  useEffect(() => {
    if (!hood || !containerRef.current) return;
    const cy: Core = cytoscape({
      container: containerRef.current,
      elements: toElements(hood),
      style: GRAPH_STYLE,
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
      const pos = node.renderedPosition();
      setHover({
        title: node.data("title"),
        labels: node.data("labels"),
        hook: node.data("hook"),
        x: pos.x,
        y: pos.y,
      });
    });
    cy.on("mouseout", "node", () => setHover(null));
    cy.on("pan zoom drag", () => setHover(null));

    return () => {
      cy.destroy();
    };
  }, [hood]);

  return (
    <section aria-label="Ego-graph">
      <h3>Neighbourhood</h3>
      <div role="group" aria-label="Hop range">
        <button type="button" aria-pressed={hops === 1} onClick={() => setHops(1)}>
          1 hop
        </button>{" "}
        <button type="button" aria-pressed={hops === 2} onClick={() => setHops(2)}>
          2 hops
        </button>{" "}
        <button
          type="button"
          disabled={!hood}
          onClick={() => callbacks.current.onOpenCard(focusId)}
        >
          Open full card
        </button>
      </div>
      <p>Arrows point from source to target. Labels are Predicates. Hop-2 Nodes are dimmed. Click a Node to re-centre.</p>
      <div style={{ position: "relative", height: 420, border: "1px solid #888" }}>
        <div ref={containerRef} style={{ position: "absolute", inset: 0 }} data-testid="ego-graph" />
        {hover && (
          <div
            role="tooltip"
            style={{
              position: "absolute",
              left: hover.x + 14,
              top: hover.y + 14,
              maxWidth: 240,
              padding: "6px 8px",
              background: "#fff",
              color: "#111",
              border: "1px solid #999",
              borderRadius: 4,
              pointerEvents: "none",
            }}
          >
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
    },
    classes: far.has(e.source) || far.has(e.target) ? "far" : "",
  }));
  return [...nodes, ...edges];
}

const GRAPH_STYLE: cytoscape.StylesheetStyle[] = [
  {
    selector: "node",
    style: {
      label: "data(title)",
      "text-wrap": "wrap",
      "text-max-width": "110px",
      "font-size": 11,
      "text-valign": "bottom",
      "text-margin-y": 4,
      width: 24,
      height: 24,
      "background-color": "#6b8cc7",
      color: "#111",
      "border-width": 1,
      "border-color": "#33415c",
    },
  },
  {
    selector: "node.focus",
    style: { width: 36, height: 36, "background-color": "#d89a2b", "font-weight": "bold", "border-width": 2 },
  },
  {
    selector: "edge",
    style: {
      width: 1.5,
      "line-color": "#8a8a8a",
      "target-arrow-shape": "triangle",
      "target-arrow-color": "#8a8a8a",
      "curve-style": "bezier",
      label: "data(predicate)",
      "font-size": 9,
      "text-rotation": "autorotate",
      "text-background-color": "#fff",
      "text-background-opacity": 0.85,
      "text-background-padding": "2px",
      color: "#222",
    },
  },
  { selector: "node.far", style: { opacity: 0.3 } },
  { selector: "edge.far", style: { opacity: 0.25 } },
];
