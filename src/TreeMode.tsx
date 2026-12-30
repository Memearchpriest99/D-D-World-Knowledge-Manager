import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { E2E, setCanvasProbe } from "./e2eProbe";
import { invoke } from "@tauri-apps/api/core";
import cytoscape, { type Core, type ElementDefinition } from "cytoscape";
import dagre from "cytoscape-dagre";
import type { NodeData } from "./Nodes";
import { restyleWhenFontsLoad, treeStyle, watchTheme } from "./theme";
import { followCanvasPlacement } from "./canvasPlacement";
import { useWorldRevision } from "./WorldRevision";
import { markBlocked, useLabelHighlight } from "./LabelHighlight";
import { VocabHint } from "./VocabHint";
import { labelsAlwaysVisible, layoutPredicate, predicateNotice } from "./predicateLayout";
import {
  BAND_HEIGHT_PX,
  bandToken,
  buildBands,
  treeLabel,
  treeNote,
  layoutRows,
  mergeTreeBatches,
  outlineKeyAction,
  outlineRows,
  routeWaypoints,
  segmentParams,
  spreadBand,
  unplacedLabel,
  type OutlineRow,
  type Point,
  type TreeItem,
} from "./treeModel";
import type { HopRange } from "./hopRange";
import { filterParams, type EdgeFilter } from "./edgeFilter";
import { ghostClass, type AsOfDate, type GhostSet } from "./asOf";
import { edgeClasses, edgeLabel } from "./edgeState";
import type { SelectedEdge } from "./EdgeActionBar";
import { FirstStepPrompt } from "./FirstStepPrompt";
import { CanvasControls } from "./CanvasControls";
import { answerForView, type ViewAs } from "./viewAs";
import { HAS_SECRETS_LEGEND, secretsFilterNote, secretsOnlyIds } from "./secrets";
import { canvasTitle, levelClass, NODE_LEVEL_LEGEND } from "./secretNodes";

cytoscape.use(dagre);

// Nodes in one band are at least this far apart, so their titles do not collide.
const NODE_PITCH_PX = 120;
// A link routed through a band keeps this clearance from that band's Nodes.
const LANE_CLEARANCE_PX = 36;
const FIT_PADDING_PX = 40;
const MOTION_MS = 250;
const ZOOM_SHOWS_LABELS = 1.4;
const ZOOM_STEP = 1.25;
const TAG_INSET_PX = 4;
const TAG_HEIGHT_PX = 22;
const DAGRE_OPTIONS = { name: "dagre", rankDir: "BT", nodeSep: 60, rankSep: 80, fit: false, animate: false };

// One batch of tree_view, as the World Engine returns it. Edges are unioned by id across batches.
interface TreeEdge {
  id: number;
  source: number;
  target: number;
  predicate: string;
  time_state: "current" | "past";
  certainty: "canon" | "rumor";
  containment: boolean;
  secret: boolean;
}

interface TreeView {
  focus_id: number | null;
  levels: number | "all";
  total: number;
  offset: number;
  returned: number;
  truncated: boolean;
  unplaced_count: number;
  nodes: TreeItem[];
  edges: TreeEdge[];
}

interface UnplacedPage {
  total: number;
  offset: number;
  returned: number;
  truncated: boolean;
  nodes: NodeData[];
}

interface TreeControls {
  fit: () => void;
  zoomBy: (factor: number) => void;
}

function prefersReducedMotion(): boolean {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

// A row is one band high; a band with sub-rows is several rows (see layoutRows).
function rowCentreY(row: number): number {
  return row * BAND_HEIGHT_PX + BAND_HEIGHT_PX / 2;
}

function rowAt(y: number): number {
  return Math.floor(y / BAND_HEIGHT_PX);
}

// What the canvas draws: every loaded Node, or only the kept ones under the has secrets filter (ticket 08). The layout still
// reads every loaded Node, so a kept Node keeps its place.
function elementsFor(
  view: TreeView,
  labelsOn: boolean,
  ghost: GhostSet | null,
  viewer: ViewAs,
  keep: ReadonlySet<number> | null,
): ElementDefinition[] {
  const ids = new Set(view.nodes.map((n) => n.node.id));
  const drawnId = (id: number) => keep === null || keep.has(id);
  const nodes: ElementDefinition[] = view.nodes.filter((item) => drawnId(item.node.id)).map((item) => ({
    data: { id: String(item.node.id), title: item.node.title, label: treeLabel(item, ids, viewer) },
    classes: [
      item.node.id === view.focus_id ? "focus" : "",
      item.mismatch ? "mismatch" : "",
      levelClass(item.node, viewer),
      ghostClass(ghost, item.node.id, "nodes"),
    ]
      .filter(Boolean)
      .join(" "),
  }));
  const edges: ElementDefinition[] = view.edges
    .filter((e) => ids.has(e.source) && ids.has(e.target) && drawnId(e.source) && drawnId(e.target))
    .map((e) => {
      return {
        data: {
          id: `e${e.id}`,
          edgeId: e.id,
          source: String(e.source),
          target: String(e.target),
          label: layoutPredicate(edgeLabel(e.predicate, e, viewer)).lines.join("\n"),
          containment: e.containment,
        },
        classes: [ghostClass(ghost, e.id, "edges"), ...edgeClasses(e, viewer), labelsOn ? "" : "hide-label"].filter(Boolean).join(" "),
      };
    });
  return [...nodes, ...edges];
}

// Where each Node goes: x from dagre over the containment links (few crossings), spread apart within its
// row; y is the middle of its row. dagre moves the Nodes, so they are put back before returning.
function targetsFor(cy: Core, rowOf: Map<number, number>): Map<string, Point> {
  const before = new Map<string, Point>();
  cy.nodes().forEach((n) => {
    before.set(n.id(), { x: n.position("x"), y: n.position("y") });
  });
  const containment = cy.edges().filter((e) => e.data("containment") === true);
  cy.layout({ ...DAGRE_OPTIONS, eles: cy.nodes().union(containment) } as cytoscape.LayoutOptions).run();
  const byRow = new Map<number, string[]>();
  cy.nodes().forEach((n) => {
    const row = rowOf.get(Number(n.id())) ?? 0;
    byRow.set(row, [...(byRow.get(row) ?? []), n.id()]);
  });
  const targets = new Map<string, Point>();
  byRow.forEach((ids, row) => {
    const xs = spreadBand(
      ids.map((id) => cy.getElementById(id).position("x")),
      NODE_PITCH_PX,
    );
    ids.forEach((id, k) => targets.set(id, { x: xs[k], y: rowCentreY(row) }));
  });
  cy.nodes().forEach((n) => {
    const p = before.get(n.id());
    if (p) n.position(p);
  });
  return targets;
}

// Moves the Nodes to their targets and routes every link: straight between adjacent rows, through a
// free gap in each row it crosses, and above the Nodes when both ends share a row. Routing ignores the
// ghosted styles: past and rumored links are routed like any other link, so they stay visible.
function moveTo(cy: Core, targets: Map<string, Point>, animate: boolean) {
  cy.nodes().forEach((n) => {
    const p = targets.get(n.id());
    if (!p) return;
    if (animate) n.animate({ position: p }, { duration: MOTION_MS });
    else n.position(p);
  });
  const occupied = new Map<number, number[]>();
  targets.forEach((p) => {
    const band = rowAt(p.y);
    occupied.set(band, [...(occupied.get(band) ?? []), p.x]);
  });
  cy.edges().forEach((e) => {
    const s = targets.get(e.source().id());
    const t = targets.get(e.target().id());
    if (!s || !t) return;
    const points = routeWaypoints({
      // Routing works on rows: each is a band of its own to it.
      from: { x: s.x, band: rowAt(s.y) },
      to: { x: t.x, band: rowAt(t.y) },
      bandY: rowCentreY,
      occupied: (band) => occupied.get(band) ?? [],
      clearance: LANE_CLEARANCE_PX,
    });
    if (points.length === 0) {
      e.style({ "curve-style": "straight" });
      return;
    }
    const params = segmentParams(s, t, points);
    // Bend points go through the segments curve style, so the link still reads as one line.
    e.style({ "curve-style": "segments", "segment-weights": params.weights, "segment-distances": params.distances });
  });
}

// The tree canvas: Tier bands drawn behind a transparent Cytoscape canvas, with the Tier tags pinned to the
// left edge of the view. Also the outline list, the unplaced list and the "Show other links" toggle.
export function TreeMode({
  worldPath,
  focusId,
  range,
  filter,
  asOf,
  audience,
  ghost,
  blank,
  onCreateFirst,
  onSelect,
  onSelectEdge,
  hiddenFocus,
  viewAs,
  secretsOnly,
}: {
  worldPath: string;
  focusId: number | null;
  range: HopRange;
  filter: EdgeFilter;
  // The "as of a date" date the engine filters by (null when off or ghosted), and the Nodes and Edges ghosted at it.
  asOf: AsOfDate | null;
  // The "View as" Audience the engine filters by (null for DM (everything), or when ghosted), and the Nodes and Edges
  // ghosted at the view.
  audience: number | null;
  ghost: GhostSet | null;
  // True in a blank World: the tree shows the first-step prompt instead of its containment message.
  blank: boolean;
  onCreateFirst: () => void;
  onSelect: (id: number) => void;
  onSelectEdge: (edge: SelectedEdge | null) => void;
  // The focus, when the Audience does not know it: named in place of the canvas (ADR 0034).
  hiddenFocus: string | null;
  // The View as the DM sees (the real one, also while ghosting): the badge reads it. Null is the DM's own view.
  viewAs: ViewAs;
  // The has secrets filter, already off during View as (ticket 08): only Nodes with a secret are drawn.
  secretsOnly: boolean;
}) {
  const { revision } = useWorldRevision();
  const { blocked } = useLabelHighlight();
  // The live tree canvas, so the blocked-by-label marks can follow the highlight without a rebuild.
  const cyRef = useRef<Core | null>(null);
  const [includeOther, setIncludeOther] = useState(false);
  // The last answer, with the View it was asked for: only an answer for the View on screen is drawn (ADR 0028).
  const [loaded, setLoaded] = useState<{ key: string; view: string; data: TreeView } | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState("");
  const [themeVersion, setThemeVersion] = useState(0);
  const [viewport, setViewport] = useState({ zoom: 1, panX: 0, panY: 0 });
  const [collapsed, setCollapsed] = useState<Set<number>>(() => new Set());
  const [activeId, setActiveId] = useState<number | null>(null);
  const [unplacedOpen, setUnplacedOpen] = useState(false);
  const [unplaced, setUnplaced] = useState<UnplacedPage | null>(null);
  // Bumped on every new request, so an answer for an earlier range, focus or revision is ignored.
  const generation = useRef(0);
  const containerRef = useRef<HTMLDivElement>(null);
  const controlsRef = useRef<TreeControls | null>(null);
  const rowRefs = useRef<(HTMLLIElement | null)[]>([]);
  const callbacks = useRef({ onSelect, onSelectEdge });
  callbacks.current = { onSelect, onSelectEdge };
  const viewText = JSON.stringify({ asOf, audience });
  // The date is not part of it, so a step of the date keeps the drawing until the new answer arrives.
  const viewer = String(audience);
  const requestKey = `${worldPath}|${focusId}|${range}|${revision}|${includeOther}|${filter.includePast}|${filter.includeRumors}|${viewText}`;
  const data = answerForView(loaded ? { view: loaded.view, data: loaded.data } : null, viewer);
  const pagingCurrent = loaded !== null && loaded.key === requestKey;
  const model = useMemo(() => (data ? buildBands(data.nodes) : null), [data]);
  const layout = useMemo(() => {
    if (!data || !model) return null;
    // Only current, canon containment places Nodes (ADR 0015).
    const structural = data.edges.filter((e) => e.containment && e.time_state === "current" && e.certainty === "canon");
    return layoutRows(model.bands, structural);
  }, [data, model]);
  // The Nodes the filter keeps. Layout and the outline read every loaded Node; only what is drawn is filtered.
  const keep = useMemo(
    () => (data && secretsOnly ? secretsOnlyIds(data.nodes.map((n) => n.node), focusId) : null),
    [data, secretsOnly, focusId],
  );
  const rows = useMemo(() => (data ? outlineRows(data.nodes, collapsed, viewAs, keep) : []), [data, collapsed, viewAs, keep]);
  const keptNote = data && keep ? secretsFilterNote(data.nodes.filter((n) => keep.has(n.node.id))) : null;
  const tabRow = rows.findIndex((r) => r.id === activeId);
  const stopIndex = tabRow >= 0 ? tabRow : Math.max(0, rows.findIndex((r) => r.id === focusId));

  useEffect(() => watchTheme(() => setThemeVersion((v) => v + 1)), []);

  useEffect(() => {
    generation.current += 1;
    const current = generation.current;
    setLoadingMore(false);
    const key = requestKey;
    invoke<TreeView>("tree_view", { worldPath, focusId, levels: range, includeOtherLinks: includeOther, ...filterParams(filter), asOf, audience })
      .then((result) => {
        if (current !== generation.current) return;
        setLoaded({ key, view: viewer, data: result });
        setError("");
      })
      .catch((e) => {
        if (current === generation.current) setError(String(e));
      });
  }, [worldPath, focusId, range, revision, includeOther, filter.includePast, filter.includeRumors, viewText]);

  // Show more: the next batch, offset by the Nodes already loaded, unioned in by id.
  function loadMore() {
    if (!data || !pagingCurrent || loadingMore) return;
    const current = generation.current;
    const key = requestKey;
    setLoadingMore(true);
    invoke<TreeView>("tree_view", {
      worldPath,
      focusId,
      levels: range,
      includeOtherLinks: includeOther,
      ...filterParams(filter),
      asOf,
      audience,
      offset: data.nodes.length,
    })
      .then((batch) => {
        if (current !== generation.current) return;
        setLoaded((prev) => {
          if (!prev || prev.key !== key) return prev;
          const merged = mergeTreeBatches(
            { nodes: prev.data.nodes, edges: prev.data.edges },
            { nodes: batch.nodes, edges: batch.edges },
          );
          return { key, view: prev.view, data: { ...batch, nodes: merged.nodes, edges: merged.edges, returned: merged.nodes.length } };
        });
      })
      .catch((e) => {
        if (current === generation.current) setError(String(e));
      })
      .finally(() => {
        if (current === generation.current) setLoadingMore(false);
      });
  }

  // A new Audience leaves no unplaced list of the old one on screen.
  useEffect(() => {
    setUnplaced(null);
  }, [viewer]);

  // The unplaced list loads when opened and again after each write.
  useEffect(() => {
    if (!unplacedOpen) return;
    let live = true;
    invoke<UnplacedPage>("list_unplaced", { worldPath, ...filterParams(filter), asOf, audience })
      .then((page) => {
        if (live) setUnplaced(page);
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [unplacedOpen, revision, worldPath, filter.includePast, filter.includeRumors, viewText]);

  function loadMoreUnplaced() {
    if (!unplaced) return;
    invoke<UnplacedPage>("list_unplaced", { worldPath, offset: unplaced.nodes.length, ...filterParams(filter), asOf, audience })
      .then((page) =>
        setUnplaced((prev) =>
          prev ? { ...page, nodes: [...prev.nodes, ...page.nodes], returned: prev.nodes.length + page.nodes.length } : page,
        ),
      )
      .catch((e) => setError(String(e)));
  }

  useEffect(() => {
    const el = containerRef.current;
    if (!data || !model || !layout || !el) {
      controlsRef.current = null;
      return;
    }
    const reduced = prefersReducedMotion();
    const labelsOn = labelsAlwaysVisible(data.edges.length);
    // The Show more timer, cleared on cleanup so it cannot fit a destroyed canvas.
    let resetTimer: ReturnType<typeof setTimeout> | undefined;
    const cy = cytoscape({
      container: el,
      elements: elementsFor(data, labelsOn, ghost, viewAs, keep),
      style: treeStyle(),
      layout: { name: "preset" },
      minZoom: 0.2,
      maxZoom: 3,
    });
    if (E2E) setCanvasProbe("tree", cy, model.bandIndexOf);
    cyRef.current = cy;
    restyleWhenFontsLoad(cy, treeStyle);
    const stopFollowing = followCanvasPlacement(cy);
    moveTo(cy, targetsFor(cy, layout.rowOf), false);
    cy.fit(cy.elements(), FIT_PADDING_PX);

    const applyZoomClass = () => {
      if (labelsOn) return;
      cy.edges().toggleClass("show-label", cy.zoom() >= ZOOM_SHOWS_LABELS);
    };
    const syncViewport = () => setViewport({ zoom: cy.zoom(), panX: cy.pan().x, panY: cy.pan().y });
    cy.on("viewport", syncViewport);
    cy.on("zoom", applyZoomClass);
    syncViewport();

    // Without motion the fit is applied at once: a zero-length animation would still be queued, and the canvas
    // would report an animation in flight until the next frame.
    const fitCanvas = () => {
      if (reduced) cy.fit(cy.elements(), FIT_PADDING_PX);
      else cy.animate({ fit: { eles: cy.elements(), padding: FIT_PADDING_PX }, duration: MOTION_MS });
    };

    controlsRef.current = {
      // Fit moves the bands back to their places and then fits, so it also does what the old Reset button did.
      fit: () => {
        cy.stop();
        moveTo(cy, targetsFor(cy, layout.rowOf), !reduced);
        clearTimeout(resetTimer);
        if (reduced) fitCanvas();
        else resetTimer = setTimeout(fitCanvas, MOTION_MS);
      },
      zoomBy: (factor) => {
        cy.stop();
        const level = Math.min(cy.maxZoom(), Math.max(cy.minZoom(), cy.zoom() * factor));
        const renderedPosition = { x: cy.width() / 2, y: cy.height() / 2 };
        if (reduced) cy.zoom({ level, renderedPosition });
        else cy.animate({ zoom: { level, renderedPosition }, duration: MOTION_MS });
      },
    };

    cy.on("tap", "node", (evt) => callbacks.current.onSelect(Number(evt.target.id())));
    cy.on("tap", "edge", (evt) => {
      const edge = evt.target;
      callbacks.current.onSelectEdge({
        id: edge.data("edgeId"),
        source: Number(edge.source().id()),
        sourceTitle: edge.source().data("title"),
        targetTitle: edge.target().data("title"),
      });
    });
    cy.on("tap", (evt) => {
      if (evt.target === cy) callbacks.current.onSelectEdge(null);
    });
    cy.on("mouseover", "node", (evt) => {
      if (!labelsOn) evt.target.connectedEdges().addClass("show-label");
    });
    cy.on("mouseout", "node", () => applyZoomClass());

    return () => {
      clearTimeout(resetTimer);
      stopFollowing();
      controlsRef.current = null;
      if (E2E) setCanvasProbe("tree", null);
      cyRef.current = null;
      cy.destroy();
    };
  }, [data, themeVersion, ghost, viewAs, keep]);

  useEffect(() => {
    if (cyRef.current) markBlocked(cyRef.current, blocked);
  }, [blocked, data, themeVersion]);

  function toggleCollapsed(id: number, collapse: boolean) {
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (collapse) next.add(id);
      else next.delete(id);
      return next;
    });
  }

  function onOutlineKey(event: KeyboardEvent<HTMLLIElement>, index: number) {
    const action = outlineKeyAction(rows, index, event.key);
    if (action.type === "none") return;
    event.preventDefault();
    if (action.type === "focus") {
      const target = rows[action.index];
      if (target) setActiveId(target.id);
      rowRefs.current[action.index]?.focus();
    } else if (action.type === "expand") {
      toggleCollapsed(action.id, false);
    } else if (action.type === "collapse") {
      toggleCollapsed(action.id, true);
    } else {
      choose(action.id);
    }
  }

  function choose(id: number) {
    setActiveId(id);
    callbacks.current.onSelect(id);
  }

  const stageHeight = containerRef.current?.clientHeight ?? 0;
  const bandViews = (model?.bands ?? []).map((band, index) => {
    const span = layout!.spans[index];
    const top = viewport.panY + viewport.zoom * span.first * BAND_HEIGHT_PX;
    const height = viewport.zoom * span.count * BAND_HEIGHT_PX;
    return { band, top, height };
  });
  const notice = data ? predicateNotice(data.edges.length) : null;
  const note = treeNote(data ? data.nodes.map((n) => n.node.id) : null, focusId, hiddenFocus);

  return (
    <div className="tree-body">
      <div className="graph-toolbar">
        <label>
          <input type="checkbox" checked={includeOther} onChange={(e) => setIncludeOther(e.target.checked)} /> Show other
          links
        </label>
        <button type="button" aria-expanded={unplacedOpen} onClick={() => setUnplacedOpen((open) => !open)}>
          {unplacedLabel(data?.unplaced_count ?? 0)}
        </button>
      </div>
      {keptNote && <p role="status">{keptNote}</p>}
      {data?.truncated && pagingCurrent && (
        <p className="graph-paging">
          Showing {data.nodes.length} of {data.total},{" "}
          <button type="button" disabled={loadingMore} onClick={loadMore}>
            Show more
          </button>
        </p>
      )}
      <CanvasControls
        disabled={!data}
        onFit={() => controlsRef.current?.fit()}
        onZoomIn={() => controlsRef.current?.zoomBy(ZOOM_STEP)}
        onZoomOut={() => controlsRef.current?.zoomBy(1 / ZOOM_STEP)}
      />
      <ul className="graph-legend" aria-label="Legend">
        <li><VocabHint term="Tier">Tier bands</VocabHint> run from the highest Tier at the top; the Tier name is on each band</li>
        <li>No Tier: a root with no Tier, at the very top</li>
        <li>
          <span className="legend-arrow" aria-hidden="true">&uarr;</span> Arrows point from the contained Node up to its container
        </li>
        <li>
          <span className="legend-mismatch" aria-hidden="true">(!)</span> Contained by the same or a lower Tier
        </li>
        <li>
          <span className="legend-more" aria-hidden="true">(+N more)</span> Containment children not shown
        </li>
        <li>
          <span className="legend-past" aria-hidden="true" /> Dashed, "(past)": past
        </li>
        <li>
          <span className="legend-rumor" aria-hidden="true" /> Dotted, "?": rumored
        </li>
        {viewAs === null && (
          <>
            <li>
              <span className="legend-secret" aria-hidden="true" /> Fine dashes, with the level in brackets: not known to everyone
            </li>
            <li>
              <span className="legend-node-level" aria-hidden="true" /> {NODE_LEVEL_LEGEND}
            </li>
            <li>{HAS_SECRETS_LEGEND}</li>
          </>
        )}
      </ul>
      <div className="graph-stage tree-stage">
        <div className="tree-bands" aria-hidden="true">
          {bandViews.map(({ band, top, height }) => (
            <div
              key={band.key}
              className="tree-band"
              style={{ top, height, background: `var(--${bandToken(band.colourSlot)})` }}
            />
          ))}
        </div>
        <div ref={containerRef} className="graph-canvas tree-canvas" data-testid="tree-canvas" />
        <div className="tree-tags">
          {bandViews.map(({ band, top, height }) => {
            const visible = top + height > 0 && top < stageHeight;
            if (!visible) return null;
            const tagTop = Math.min(Math.max(top + TAG_INSET_PX, TAG_INSET_PX), top + height - TAG_HEIGHT_PX);
            return (
              <span
                key={band.key}
                className="tree-tag"
                style={{ top: tagTop, background: `var(--${bandToken(band.colourSlot)})` }}
              >
                {band.name}
              </span>
            );
          })}
        </div>
        {blank && <FirstStepPrompt overlay onCreate={onCreateFirst} />}
        {note !== null && !blank && <p className="graph-empty">{note}</p>}
        {notice && (
          <p role="status" className="graph-notice">
            {notice}
          </p>
        )}
      </div>
      {unplacedOpen && (
        <section aria-label="Unplaced Nodes" className="unplaced-list">
          <h3>Unplaced Nodes</h3>
          <p className="muted">Nodes in no containment relationship. Choose one to select it.</p>
          <ul>
            {(unplaced?.nodes ?? []).map((n) => (
              <li key={n.id}>
                <button
                  type="button"
                  onClick={() => {
                    setUnplacedOpen(false);
                    choose(n.id);
                  }}
                >
                  {canvasTitle(n, viewAs)}
                </button>
              </li>
            ))}
          </ul>
          {unplaced?.truncated && (
            <button type="button" onClick={loadMoreUnplaced}>
              Show more
            </button>
          )}
        </section>
      )}
      <section aria-label="Outline" className="tree-outline-section">
        <h3>Outline</h3>
        <ul role="tree" aria-label="Tree outline" className="tree-outline">
          {rows.map((row: OutlineRow, index) => (
            <li
              key={row.id}
              ref={(el) => {
                rowRefs.current[index] = el;
              }}
              role="treeitem"
              aria-level={row.level}
              aria-posinset={row.posInSet}
              aria-setsize={row.setSize}
              aria-expanded={row.hasChildren ? row.expanded : undefined}
              aria-selected={row.id === focusId}
              tabIndex={index === stopIndex ? 0 : -1}
              style={{ paddingLeft: 8 + (row.level - 1) * 16 }}
              onKeyDown={(event) => onOutlineKey(event, index)}
              onClick={() => choose(row.id)}
              onFocus={() => setActiveId(row.id)}
            >
              <span className="outline-title">{row.title}</span>
              {row.tierName && (
                <span className="outline-meta">
                  {" "}
                  {row.tierName}
                  {row.inferred ? " (inferred)" : ""}
                </span>
              )}
              {row.mismatch && <span className="outline-warning"> Warning: contained by the same or a lower Tier</span>}
              {row.hiddenChildren > 0 && <span className="outline-meta"> +{row.hiddenChildren} more</span>}
            </li>
          ))}
        </ul>
      </section>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
