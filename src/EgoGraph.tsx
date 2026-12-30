import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import cytoscape, { type Core, type ElementDefinition } from "cytoscape";
import type { NodeData } from "./Nodes";
import { graphStyle, restyleWhenFontsLoad, watchTheme } from "./theme";
import { useWorldRevision } from "./WorldRevision";
import { markBlocked, useLabelHighlight } from "./LabelHighlight";
import {
  longestPredicateByRing,
  predicateNotice,
  labelsAlwaysVisible,
  layoutPredicate,
  viewSpacing,
  widenSpacing,
} from "./predicateLayout";
import { labelsClear, type Box } from "./labelClearance";
import { attachCollapse, OPEN_MIN_ZOOM } from "./collapseCanvas";
import { followCanvasPlacement } from "./canvasPlacement";
import { HopSwitcher } from "./HopSwitcher";
import { CanvasControls } from "./CanvasControls";
import { ModeToggle } from "./ModeToggle";
import { TreeMode } from "./TreeMode";
import { TimelineMode } from "./TimelineMode";
import { canvasPrompt } from "./emptyStates";
import { FirstStepPrompt } from "./FirstStepPrompt";
import { availableModes, type ViewMode } from "./viewMode";
import { mergeBatches, type HopRange } from "./hopRange";
import { filterForWorld, filterParams, rememberFilter, setToggle, type EdgeFilter, type FilterMemory } from "./edgeFilter";
import { edgeClasses, edgeLabel } from "./edgeState";
import { EdgeActionBar, type SelectedEdge } from "./EdgeActionBar";
import { AsOfScrubber } from "./AsOfScrubber";
import { AS_OF_PREFERENCE_KEY, asOfParam, ghostClass, ghostSet, parseAsOfPreference, type AsOfDate, type AsOfPreference, type GhostSet } from "./asOf";
import { ViewAsPicker, type AudienceChoice } from "./ViewAsPicker";
import {
  answerForView,
  audienceParam,
  ghostingActive,
  viewActive,
  viewKey,
  viewerKey,
  DM_EVERYTHING,
  type HiddenInView,
  type ViewAnswer,
  type ViewAs,
} from "./viewAs";
import { canvasTitle, levelClass, NODE_LEVEL_LEGEND } from "./secretNodes";
import { HAS_SECRETS_LEGEND, SECRETS_FILTER_LABEL, secretsFilterNote, secretsFilterOn, secretsOnlyCanvas } from "./secrets";
import { useCalendar } from "./useCalendar";
import { E2E, setCanvasProbe } from "./e2eProbe";

// An Edge as the World Engine returns it inside a neighbourhood. Direction is
// source -> target; the engine has applied the canvas filter (past and rumored Edges as chosen).
interface GraphEdge {
  id: number;
  source: number;
  target: number;
  predicate: string;
  time_state: "current" | "past";
  certainty: "canon" | "rumor";
  containment: boolean;
  secret: boolean;
}

// Where the engine places a Node: its first container under the canvas's filter (ADR 0015).
interface Placement {
  node_id: number;
  container_id: number | null;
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

type Layout = ReturnType<Core["layout"]>;

// Rings are spaced to fit labels, then widened in steps while labels overlap Nodes or each other.
const MAX_WIDEN_STEPS = 8;
const FIT_PADDING_PX = 40;
const MOTION_MS = 250;
const ZOOM_SHOWS_LABELS = 1.4;
const ZOOM_STEP = 1.25;
// Screen pixels kept clear around every label box and Node box in the clearance check.
const LABEL_BOX_MARGIN_PX = 2;

function prefersReducedMotion(): boolean {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

// The ego-graph canvas. Rules (which Nodes and Edges are in range) come from the
// World Engine; this component only lays out and draws the result. It is always
// on screen; with no focus Node it shows an empty state.
export function EgoGraph({
  worldPath,
  focusId,
  nodeCount,
  onCreateFirst,
  onRecentre,
  onOpenCard,
  viewAs,
  onViewAs,
  hiddenFocus,
  secretsOnly,
  onSecretsOnly,
}: {
  worldPath: string;
  focusId: number | null;
  // Every Node in the World, so a blank World can offer its first step on the canvas.
  nodeCount: number;
  onCreateFirst: () => void;
  onRecentre: (id: number) => void;
  onOpenCard: (id: number) => void;
  // "View as" (ADR 0028) is held by the Nodes screen, which also reads it for the card. The canvas only shows it.
  viewAs: ViewAs;
  onViewAs: (view: ViewAs) => void;
  // The note for a focus the View as Audience does not know (ADR 0034), or null when the focus is shown.
  hiddenFocus: string | null;
  // The has secrets filter (ticket 08), held by the Nodes screen. It applies only in the DM's view.
  secretsOnly: boolean;
  onSecretsOnly: (on: boolean) => void;
}) {
  const prompt = canvasPrompt({ nodeCount, focusId });
  // Any World write (Edges, Labels, text, children, deletions) moves the revision, so the canvas redraws at its hop range.
  const { revision } = useWorldRevision();
  const { blocked } = useLabelHighlight();
  // The live graph, so the blocked-by-label marks can follow the highlight without a rebuild.
  const cyRef = useRef<Core | null>(null);
  // The hop range, picked in the switcher. The canvas redraws whenever it changes.
  const [range, setRange] = useState<HopRange>(1);
  // The canvas filter (Show past, Show rumors). Remembered per World path while this World is open; not saved to the file.
  const [filterMemory, setFilterMemory] = useState<FilterMemory>({});
  const filter = filterForWorld(filterMemory, worldPath);
  const filterKey = `${filter.includePast}|${filter.includeRumors}`;
  // The "as of a date" view (ADR 0031): the World's calendar (no calendar, no scrubber), the date held here, and the
  // app preference that hides or ghosts what the date leaves out (remembered across sessions).
  const [asOfDate, setAsOfDate] = useState<AsOfDate | null>(null);
  const [asOfPreference, setAsOfPreferenceState] = useState<AsOfPreference>(() =>
    parseAsOfPreference(window.localStorage.getItem(AS_OF_PREFERENCE_KEY)),
  );
  // "View as" (ADR 0028): the Audience the canvas is seen through (null for DM (everything)), the Nodes it can name, and
  // the Nodes and Edges the view leaves out, as the engine names them. Ghosting fades that set; hiding only counts it.
  const [hiddenInView, setHiddenInView] = useState<ViewAnswer<HiddenInView> | null>(null);
  const [nodeChoices, setNodeChoices] = useState<AudienceChoice[]>([]);
  const asOf = asOfParam(asOfDate, asOfPreference);
  const audience = audienceParam(viewAs, asOfPreference);
  const viewRequest = viewKey(asOfDate, viewAs, asOfPreference);
  const viewer = viewerKey(viewAs, asOfPreference);
  // The hidden set only while it answers the viewer on screen, so an old Audience's chip and ghosts never stay.
  const hiddenNow = answerForView(hiddenInView, viewer);
  const ghost: GhostSet | null = useMemo(
    () => (ghostingActive(asOfDate, viewAs, asOfPreference) ? ghostSet(hiddenNow) : null),
    [hiddenNow, asOfDate, viewAs, asOfPreference],
  );
  // The Edge tapped on the canvas, for the action bar. Cleared when the focus moves.
  const [selectedEdge, setSelectedEdge] = useState<SelectedEdge | null>(null);
  // Graph or tree. The range and the focus are kept when the mode changes.
  const [mode, setMode] = useState<ViewMode>("graph");
  // Whether the World has a calendar: the Timeline mode is offered only then (ADR 0031). A calendar that goes away
  // falls back to the Graph.
  const calendar = useCalendar(worldPath);
  const hasCalendar = calendar !== null;
  useEffect(() => {
    if (!hasCalendar && mode === "timeline") setMode("graph");
  }, [hasCalendar, mode]);
  // The last loaded answer and the request it answers. The canvas keeps drawing it until the next range arrives.
  const [loaded, setLoaded] = useState<{
    key: string;
    view: string;
    data: Neighbourhood;
    containers: Map<number, number | null>;
  } | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  // Bumped on every new request, so an answer for an earlier range, focus or revision is ignored.
  const generation = useRef(0);
  const requestKey = `${worldPath}|${focusId}|${range}|${revision}|${filterKey}|${viewRequest}`;
  // The canvas draws only an answer for the viewer on screen: while a new Audience loads, nothing stale is drawn.
  const hood = answerForView(loaded ? { view: loaded.view, data: loaded.data } : null, viewer);
  // Show more only applies while the loaded batches answer the current request.
  const pagingCurrent = loaded !== null && loaded.key === requestKey;
  // The has secrets filter only narrows what is drawn: the answer stays whole, for Show more and the containment logic.
  const secretsOn = secretsFilterOn(secretsOnly, viewAs);
  const drawn = useMemo(
    () => (hood && secretsOn ? { ...hood, ...secretsOnlyCanvas(hood, hood.focus_id) } : hood),
    [hood, secretsOn],
  );
  const [hover, setHover] = useState<HoverCard | null>(null);
  const [error, setError] = useState("");
  // Bumped when the colour scheme or contrast preference changes, so the canvas is restyled.
  const [themeVersion, setThemeVersion] = useState(0);
  const containerRef = useRef<HTMLDivElement>(null);
  // The live graph and its layout controls, so the toolbar buttons can act on it.
  const controlsRef = useRef<CanvasHandle | null>(null);
  // Cytoscape handlers are bound once per graph, so they read the latest callbacks here.
  const callbacks = useRef({ onRecentre, onOpenCard });
  callbacks.current = { onRecentre, onOpenCard };

  useEffect(() => watchTheme(() => setThemeVersion((v) => v + 1)), []);

  useEffect(() => {
    // A new request makes every earlier answer stale.
    generation.current += 1;
    const current = generation.current;
    setLoadingMore(false);
    // Tree and Timeline load their own answers (TreeMode, TimelineMode).
    if (mode !== "graph") return;
    if (focusId === null) {
      setLoaded(null);
      setError("");
      return;
    }
    const key = requestKey;
    Promise.all([
      invoke<Neighbourhood>("neighbourhood", { worldPath, focusId, hops: range, ...filterParams(filter), asOf, audience }),
      invoke<Placement[]>("resolve_tiers", { worldPath, ...filterParams(filter), asOf, audience }),
    ])
      .then(([result, placements]) => {
        if (current !== generation.current) return;
        setLoaded({
          key,
          view: viewer,
          data: result,
          containers: new Map(placements.map((p) => [p.node_id, p.container_id])),
        });
        setError("");
      })
      .catch((e) => {
        if (current === generation.current) setError(String(e));
      });
  }, [worldPath, focusId, range, revision, mode, filterKey, viewRequest]);

  // A different World starts with the scrubber off. The View as is reset by the Nodes screen, which holds it.
  useEffect(() => {
    setAsOfDate(null);
  }, [worldPath]);

  // The Nodes "View as" can name, reloaded after each write so a new Node is offered at once.
  useEffect(() => {
    let live = true;
    invoke<{ id: number; title: string }[]>("list_nodes", { worldPath })
      .then((all) => {
        if (live) setNodeChoices(all.map((n) => ({ id: n.id, title: n.title })).sort((a, b) => a.title.localeCompare(b.title)));
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [worldPath, revision]);

  // The Nodes and Edges the view leaves out, as the engine names them. Ghosting fades them; hiding needs them for the chip.
  useEffect(() => {
    if (!viewActive(asOfDate, viewAs)) {
      setHiddenInView(null);
      return;
    }
    // An answer that arrives after the View changed is ignored.
    let live = true;
    invoke<HiddenInView>("hidden_in_view", { worldPath, asOf: asOfDate, audience: viewAs })
      .then((data) => {
        if (live) setHiddenInView({ view: viewer, data });
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [worldPath, revision, asOfDate, viewAs, viewRequest]);

  // The chip: back to everything, in one click (the Audience and the date both go).
  function returnToEverything() {
    onViewAs(DM_EVERYTHING);
    setAsOfDate(null);
  }

  function setAsOfPreference(next: AsOfPreference) {
    window.localStorage.setItem(AS_OF_PREFERENCE_KEY, next);
    setAsOfPreferenceState(next);
  }

  // A new focus Node makes the tapped Edge stale.
  useEffect(() => {
    setSelectedEdge(null);
  }, [focusId]);

  // A new View as, or a Hidden or Ghosted change, closes the tapped Edge and the hover card: what is drawn under them may
  // now differ. Only the raw Audience and the preference are compared, so a change of date keeps them as before.
  useEffect(() => {
    setSelectedEdge(null);
    setHover(null);
  }, [viewAs, asOfPreference]);

  function setFilter(next: EdgeFilter) {
    setFilterMemory((prev) => rememberFilter(prev, worldPath, next));
  }

  // Show more: the next batch, offset by the Nodes already loaded, unioned into what is on the canvas.
  function loadMore() {
    if (!hood || focusId === null || !pagingCurrent || loadingMore) return;
    const current = generation.current;
    const key = requestKey;
    setLoadingMore(true);
    invoke<Neighbourhood>("neighbourhood", {
      worldPath,
      focusId,
      hops: range,
      offset: hood.nodes.length,
      ...filterParams(filter),
      asOf,
      audience,
    })
      .then((batch) => {
        if (current !== generation.current) return;
        setLoaded((prev) => {
          if (!prev || prev.key !== key) return prev;
          const merged = mergeBatches(prev.data, batch);
          return { ...prev, data: { ...batch, nodes: merged.nodes, edges: merged.edges, returned: merged.nodes.length } };
        });
      })
      .catch((e) => {
        if (current === generation.current) setError(String(e));
      })
      .finally(() => {
        if (current === generation.current) setLoadingMore(false);
      });
  }

  useEffect(() => {
    if (!drawn || !loaded || !containerRef.current) {
      controlsRef.current = null;
      return;
    }
    const reduced = prefersReducedMotion();
    const labelsOn = labelsAlwaysVisible(drawn.edges.length);
    const cy: Core = cytoscape({
      container: containerRef.current,
      elements: toElements(drawn, labelsOn, ghost, viewAs),
      style: graphStyle(),
      minZoom: OPEN_MIN_ZOOM,
      maxZoom: 3,
    });

    if (E2E) setCanvasProbe("graph", cy);
    cyRef.current = cy;
    restyleWhenFontsLoad(cy, graphStyle);
    const stopFollowing = followCanvasPlacement(cy);

    // The room between rings comes from the longest label on any ring, so every label fits; the widening
    // loop below adds room while a label still touches a Node, a Node title or another label.
    const hopOf = new Map(drawn.nodes.map((n) => [n.node.id, n.hops]));
    const longest = longestPredicateByRing(
      drawn.edges.map((e) => ({ ring: ringOf(hopOf, e), text: labelText(e, viewAs) })),
    );
    const outermost = maxHop(drawn);
    let spacing = viewSpacing(Object.values(longest));

    const layoutOptions = (animate: boolean) => ({
      name: "concentric",
      // The focus sits in the centre; each hop is a ring further out.
      concentric: (node: cytoscape.NodeSingular) => outermost + 1 - (node.data("hops") as number),
      // Concentric values differ by whole hops, so a width of 1 puts each hop on its own ring. The room
      // between rings is minNodeSpacing (plus the Node size), which is where the label room goes.
      levelWidth: () => 1,
      minNodeSpacing: spacing,
      padding: FIT_PADDING_PX,
      animate,
      animationDuration: MOTION_MS,
    });

    let activeLayout: Layout | null = null;
    const runLayout = (animate: boolean, then?: () => void) => {
      // A new layout cancels any layout still animating.
      activeLayout?.stop();
      const layout = cy.layout(layoutOptions(animate) as cytoscape.LayoutOptions);
      activeLayout = layout;
      if (then) layout.one("layoutstop", then);
      layout.run();
    };
    const fit = (animate: boolean, then: () => void) => {
      cy.stop();
      // Without motion the fit is applied at once: a zero-length animation would still be queued, and the canvas
      // would report an animation in flight until the next frame.
      if (animate) cy.animate({ fit: { eles: cy.elements(), padding: FIT_PADDING_PX }, duration: MOTION_MS, complete: then });
      else {
        cy.fit(cy.elements(), FIT_PADDING_PX);
        then();
      }
    };

    // Lay out and fit instantly, then widen while a label touches a Node, a Node title or another label.
    // The check runs on the fitted canvas, on the same rendered boxes the end-to-end probe reads.
    const layoutAndFit = () => {
      runLayout(false);
      cy.fit(cy.elements(), FIT_PADDING_PX);
    };
    layoutAndFit();
    if (labelsOn) {
      for (let step = 0; step < MAX_WIDEN_STEPS && !canvasLabelsClear(cy); step++) {
        spacing = widenSpacing(spacing);
        layoutAndFit();
      }
    }

    // Zooming out folds contained Nodes into their hubs, relative to the zoom just fitted.
    const collapse = attachCollapse(cy, drawn.focus_id, loaded.containers, () => {
      cy.elements().removeClass("lit");
      setHover(null);
      // The action bar goes with its Edge.
      setSelectedEdge((edge) => (edge && cy.getElementById(`e${edge.id}`).hasClass("folded") ? null : edge));
    });

    const applyZoomClass = () => {
      if (labelsOn) return;
      const show = cy.zoom() >= ZOOM_SHOWS_LABELS;
      cy.edges().toggleClass("show-label", show);
    };

    controlsRef.current = {
      // Fit re-lays out the Nodes and then fits them, so it also does what the old Reset button did.
      fit: () => {
        cy.stop();
        collapse.expand();
        runLayout(!reduced, () => fit(!reduced, collapse.fitted));
      },
      zoomBy: (factor) => {
        cy.stop();
        collapse.resume();
        const level = Math.min(cy.maxZoom(), Math.max(cy.minZoom(), cy.zoom() * factor));
        const renderedPosition = { x: cy.width() / 2, y: cy.height() / 2 };
        if (reduced) cy.zoom({ level, renderedPosition });
        else cy.animate({ zoom: { level, renderedPosition }, duration: MOTION_MS });
      },
    };

    cy.on("tap", "node", (evt) => {
      callbacks.current.onRecentre(Number(evt.target.id()));
    });
    // Tapping an Edge selects it for the action bar; tapping the empty canvas clears it.
    cy.on("tap", "edge", (evt) => {
      const edge = evt.target;
      setSelectedEdge({
        id: edge.data("edgeId"),
        source: Number(edge.source().id()),
        sourceTitle: edge.source().data("title"),
        targetTitle: edge.target().data("title"),
      });
    });
    cy.on("tap", (evt) => {
      if (evt.target === cy) setSelectedEdge(null);
    });
    cy.on("mouseover", "node", (evt) => {
      const node = evt.target;
      // Hovering brings the Node, its neighbours and their Edges back to full strength.
      cy.elements().removeClass("lit");
      node.closedNeighborhood().addClass("lit");
      if (!labelsOn) node.connectedEdges().addClass("show-label");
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
      if (!labelsOn) applyZoomClass();
      setHover(null);
    });
    // A Predicate cut at the wrap guard shows its full text on hover.
    cy.on("mouseover", "edge", (evt) => {
      if (!evt.target.data("cut")) return;
      const pos = evt.renderedPosition ?? { x: 0, y: 0 };
      setHover({ title: evt.target.data("full"), labels: "", hook: "", x: pos.x, y: pos.y });
    });
    cy.on("mouseout", "edge", () => setHover(null));
    cy.on("zoom", applyZoomClass);
    cy.on("pan drag", () => setHover(null));

    return () => {
      activeLayout?.stop();
      stopFollowing();
      controlsRef.current = null;
      if (E2E) setCanvasProbe("graph", null);
      cyRef.current = null;
      cy.destroy();
    };
  }, [drawn, themeVersion, mode, ghost, viewAs]);

  useEffect(() => {
    if (cyRef.current) markBlocked(cyRef.current, blocked);
  }, [blocked, hood, themeVersion, mode]);

  const labelsOn = hood ? labelsAlwaysVisible(hood.edges.length) : true;
  const notice = hood ? predicateNotice(hood.edges.length) : null;

  return (
    <section aria-label="Ego-graph" className="graph-section">
      <h2>Neighbourhood</h2>
      <div className="graph-toolbar graph-range-row">
        <ModeToggle mode={mode} modes={availableModes(hasCalendar)} onModeChange={setMode} />
        <HopSwitcher worldPath={worldPath} range={range} onRangeChange={setRange} />
        <div role="group" aria-label="Edge filter" className="filter-toggles">
          <label>
            <input
              type="checkbox"
              checked={filter.includePast}
              onChange={(ev) => setFilter(setToggle(filter, "past", ev.target.checked))}
            />
            Show past
          </label>
          <label>
            <input
              type="checkbox"
              checked={filter.includeRumors}
              onChange={(ev) => setFilter(setToggle(filter, "rumors", ev.target.checked))}
            />
            Show rumors
          </label>
        </div>
        {viewAs === null && (
          <label>
            <input type="checkbox" checked={secretsOnly} onChange={(ev) => onSecretsOnly(ev.target.checked)} />
            {SECRETS_FILTER_LABEL}
          </label>
        )}
        <ViewAsPicker
          nodes={nodeChoices}
          view={viewAs}
          onView={onViewAs}
          date={asOfDate}
          hidden={hiddenNow}
          onReturnToEverything={returnToEverything}
          preference={asOfPreference}
          onPreference={setAsOfPreference}
        />
        {calendar && (
          <AsOfScrubber
            calendar={calendar}
            date={asOfDate}
            onDate={setAsOfDate}
            preference={asOfPreference}
            onPreference={setAsOfPreference}
          />
        )}
      </div>
      {selectedEdge && (
        <EdgeActionBar worldPath={worldPath} edge={selectedEdge} onClose={() => setSelectedEdge(null)} viewAs={viewAs} />
      )}
      {mode === "tree" ? (
        <TreeMode
          worldPath={worldPath}
          focusId={focusId}
          range={range}
          filter={filter}
          viewAs={viewAs}
          secretsOnly={secretsOn}
          blank={prompt === "createFirst"}
          onCreateFirst={onCreateFirst}
          onSelect={onRecentre}
          onSelectEdge={setSelectedEdge}
          asOf={asOf}
          audience={audience}
          ghost={ghost}
          hiddenFocus={hiddenFocus}
        />
      ) : mode === "timeline" ? (
        <TimelineMode
          worldPath={worldPath}
          focusId={focusId}
          viewAs={viewAs}
          onOpenCard={onOpenCard}
          onRecentre={onRecentre}
        />
      ) : (
      <>
      {hood?.truncated && pagingCurrent && (
        <p className="graph-paging">
          Showing {hood.nodes.length} of {hood.total},{" "}
          <button type="button" disabled={loadingMore} onClick={loadMore}>
            Show more
          </button>
        </p>
      )}
      {drawn && secretsOn && secretsFilterNote(drawn.nodes) && <p role="status">{secretsFilterNote(drawn.nodes)}</p>}
      <div className="graph-toolbar">
        <CanvasControls
          disabled={!hood}
          onFit={() => controlsRef.current?.fit()}
          onZoomIn={() => controlsRef.current?.zoomBy(ZOOM_STEP)}
          onZoomOut={() => controlsRef.current?.zoomBy(1 / ZOOM_STEP)}
        />
        <button
          type="button"
          className="graph-open-card"
          disabled={!hood}
          onClick={() => callbacks.current.onOpenCard(focusId as number)}
        >
          Open Full Card
        </button>
      </div>
      <ul className="graph-legend" aria-label="Legend">
        <li>
          <span className="legend-arrow" aria-hidden="true">&rarr;</span> Arrows point from source to target
        </li>
        <li>Label text is the Predicate</li>
        <li>
          <span className="legend-dim" aria-hidden="true" /> Dimmed: further away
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
        <li>Click a Node to re-centre</li>
      </ul>
      <div className="graph-stage">
        <div ref={containerRef} className="graph-canvas" data-testid="ego-graph" />
        {prompt === "createFirst" && <FirstStepPrompt overlay onCreate={onCreateFirst} />}
        {prompt === "pickNode" && <p className="graph-empty">Select a Node to explore its connections</p>}
        {hiddenFocus !== null && <p className="graph-empty">{hiddenFocus}</p>}
        {notice && (
          <p role="status" className="graph-notice">
            {notice}
          </p>
        )}
        {hover && (
          <div role="tooltip" className="graph-tooltip" style={{ left: hover.x + 14, top: hover.y + 14 }}>
            <strong>{hover.title}</strong>
            {hover.labels && <div>{hover.labels}</div>}
            {hover.hook && <div>{hover.hook}</div>}
          </div>
        )}
      </div>
      </>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}

interface CanvasHandle {
  fit: () => void;
  zoomBy: (factor: number) => void;
}

function maxHop(hood: Neighbourhood): number {
  return hood.nodes.reduce((m, n) => Math.max(m, n.hops), 0);
}

// An Edge belongs to the outer ring it reaches, so its label sits between that ring and the one inside.
function ringOf(hopOf: Map<number, number>, edge: GraphEdge): number {
  return Math.max(hopOf.get(edge.source) ?? 0, hopOf.get(edge.target) ?? 0);
}

function labelText(e: GraphEdge, viewer: ViewAs): string {
  // Past and rumored Edges carry text cues in the label: "(past)" and "?". The DM also sees a level in brackets.
  return edgeLabel(e.predicate, e, viewer);
}

// True when no Edge label touches a Node body, a Node title or another label, measured as rendered on the
// canvas (the boxes the end-to-end probe reads).
function canvasLabelsClear(cy: Core): boolean {
  const toBox = (b: { x1: number; y1: number; x2: number; y2: number }): Box => ({ x1: b.x1, y1: b.y1, x2: b.x2, y2: b.y2 });
  const nodes: Box[] = [];
  cy.nodes().forEach((n) => {
    nodes.push(toBox(n.renderedBoundingBox({ includeLabels: false, includeOverlays: false })));
    if (String(n.data("title") ?? "") !== "") {
      nodes.push(toBox(n.renderedBoundingBox({ includeNodes: false, includeEdges: false, includeLabels: true, includeOverlays: false })));
    }
  });
  const labels = cy
    .edges()
    .filter((e) => String(e.data("label") ?? "") !== "")
    .map((e) => toBox(e.renderedBoundingBox({ includeNodes: false, includeEdges: false, includeLabels: true, includeOverlays: false })));
  return labelsClear({ labels, nodes, margin: LABEL_BOX_MARGIN_PX });
}

function toElements(hood: Neighbourhood, labelsOn: boolean, ghost: GhostSet | null, viewAs: ViewAs): ElementDefinition[] {
  const far = new Set(hood.nodes.filter((n) => n.hops === 2).map((n) => n.node.id));
  const nodes: ElementDefinition[] = hood.nodes.map((n) => ({
    data: {
      id: String(n.node.id),
      title: n.node.title,
      // The text the canvas draws: a Node that is not Public carries its marker (ADR 0034). `title` stays plain for the probe.
      label: canvasTitle(n.node, viewAs),
      hook: n.node.hook,
      labels: n.node.labels.map((l) => l.name).join(", "),
      hops: n.hops,
    },
    classes: [
      n.hops === 0 ? "focus" : "",
      n.hops === 2 ? "far" : "",
      levelClass(n.node, viewAs),
      ghostClass(ghost, n.node.id, "nodes"),
    ]
      .filter(Boolean)
      .join(" "),
  }));
  const edges: ElementDefinition[] = hood.edges.map((e) => ({
    data: {
      id: `e${e.id}`,
      source: String(e.source),
      target: String(e.target),
      predicate: e.predicate,
      edgeId: e.id,
      // Wrapped onto as many lines as the text needs, never cut; Cytoscape breaks on the newlines.
      label: layoutPredicate(labelText(e, viewAs)).lines.join("\n"),
      // Only a Predicate past the wrap guard is cut; its full text is shown on hover.
      cut: layoutPredicate(labelText(e, viewAs)).cut,
      full: labelText(e, viewAs),
    },
    classes: [
      far.has(e.source) || far.has(e.target) ? "far" : "",
      ghostClass(ghost, e.id, "edges"),
      ...edgeClasses(e, viewAs),
      labelsOn ? "" : "hide-label",
    ]
      .filter(Boolean)
      .join(" "),
  }));
  return [...nodes, ...edges];
}
