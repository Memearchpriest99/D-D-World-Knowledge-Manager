// The Timeline canvas mode (ADR 0031, tickets 10 and 11): Era bands, Epoch and rename markers, Events as markers,
// Periods as lane bars, repeat ticks at month and day zoom, the collapsed Unplaced tray, Label chips, the neighbours
// switch and crowded Nodes stacked into count badges. The layout and filters are pure (timelineAxis, timelineLanes,
// timelineStacks, timelineTray); this file loads the engine's answers and draws them. Edges are not drawn here.
import { useEffect, useMemo, useState, type CSSProperties, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useWorldRevision } from "./WorldRevision";
import { meanYearDays, type Calendar, type DatedRename } from "./calendar";
import { readCalendar } from "./useCalendar";
import type { Era } from "./eras";
import { canvasTitle, datedInView, levelClass, NODE_LEVEL_LEGEND, nodesInView } from "./secretNodes";
import type { KnownBy, KnownByLevel } from "./knownBy";
import type { ViewAs } from "./viewAs";
import {
  DEFAULT_MIN_ERA_PX,
  ZOOM_LEVELS,
  buildAxisEras,
  dateFromDay,
  eraBandStyle,
  epochMarkers,
  fitAvailable,
  fitPxPerDay,
  layoutAxis,
  renameMarkers,
  requestRange,
  rangeCovers,
  showsRepeatTicks,
  tickSpansByItem,
  timelineItems,
  visibleDays,
  xForDay,
  zoomPxPerDay,
  type DatedNodeLike,
  type DayRange,
  type NodeOccurrencesLike,
  type Span,
  type TimelineItem,
  type ZoomLevel,
} from "./timelineAxis";
import { assignLanes } from "./timelineLanes";
import { stackByX, stackMode } from "./timelineStacks";
import {
  labelChipNames,
  passesTimelineFilter,
  unplacedNodes,
  type TimelineFilter,
  type TimelineNode,
} from "./timelineTray";

// The part of a neighbourhood the switch needs: the Nodes within one hop of the focus.
interface Neighbours {
  nodes: { node: { id: number } }[];
}

// The engine's Node list as this view reads it: the Label names are what the chips and the tray need.
interface ListedNode {
  id: number;
  title: string;
  labels: { name: string }[];
  known_by: KnownBy | null;
  level: KnownByLevel;
}

interface Loaded {
  calendar: Calendar;
  eras: Era[];
  dated: DatedNodeLike[];
  renames: DatedRename[];
  nodes: ListedTimelineNode[];
}

// A Node on the Timeline, with what View as needs to leave out a Node that is not Public (ADR 0034).
type ListedTimelineNode = TimelineNode & Pick<ListedNode, "known_by" | "level">;

const EPOCH_TOP_PX = 0;
const RENAME_TOP_PX = 16;
const EVENT_TOP_PX = 36;
const EVENT_ROW_PX = 22;
const PERIOD_ROW_PX = 18;
// An Event marker's half-width, for the lane check: markers closer than this share no lane.
const EVENT_HALF_PX = 4;

export function TimelineMode({
  worldPath,
  focusId,
  viewAs,
  onOpenCard,
  onRecentre,
}: {
  worldPath: string;
  focusId: number | null;
  // The "View as" Audience, raw: the Timeline cannot fade a Node, so it leaves out what the Audience does not know
  // whatever the canvas does with ghosting.
  viewAs: ViewAs;
  // A click or Enter opens a Node's card; a double-click or Shift+Enter makes it the Graph focus.
  onOpenCard: (id: number) => void;
  onRecentre: (id: number) => void;
}) {
  const { revision } = useWorldRevision();
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const [requested, setRequested] = useState<DayRange | null>(null);
  const [ticks, setTicks] = useState<Map<number, Span[]>>(new Map());
  const [zoom, setZoom] = useState<ZoomLevel>("era");
  const [fitOn, setFitOn] = useState(false);
  const [viewport, setViewport] = useState(0);
  const [scrollLeft, setScrollLeft] = useState(0);
  const [scrollEl, setScrollEl] = useState<HTMLDivElement | null>(null);
  const [error, setError] = useState("");
  const [trayOpen, setTrayOpen] = useState(false);
  const [chips, setChips] = useState<Set<string>>(new Set());
  const [neighboursOn, setNeighboursOn] = useState(false);
  const [hood, setHood] = useState<Set<number>>(new Set());
  const [openStacks, setOpenStacks] = useState<Set<number>>(new Set());

  useEffect(() => {
    let stale = false;
    Promise.all([
      readCalendar(worldPath),
      invoke<Era[]>("list_eras", { worldPath }),
      invoke<DatedNodeLike[]>("list_dated", { worldPath }),
      invoke<DatedRename[]>("list_calendar_renames", { worldPath }),
      invoke<ListedNode[]>("list_nodes", { worldPath }),
    ])
      .then(([calendar, eras, dated, renames, nodes]) => {
        if (stale) return;
        const listed = nodes.map((n) => ({
          id: n.id,
          title: n.title,
          labels: n.labels.map((l) => l.name),
          known_by: n.known_by,
          level: n.level,
        }));
        setLoaded(calendar ? { calendar, eras, dated, renames, nodes: listed } : null);
        setError("");
      })
      .catch((e) => {
        if (!stale) setError(String(e));
      });
    return () => {
      stale = true;
    };
  }, [worldPath, revision]);

  // The focus Node's 1-hop neighbourhood, asked only while the switch is on.
  useEffect(() => {
    if (!neighboursOn || focusId === null) {
      setHood(new Set());
      return;
    }
    let stale = false;
    setHood(new Set());
    invoke<Neighbours>("neighbourhood", { worldPath, focusId, hops: 1, audience: viewAs })
      .then((found) => {
        if (!stale) setHood(new Set(found.nodes.map((n) => n.node.id)));
      })
      .catch((e) => {
        if (!stale) setError(String(e));
      });
    return () => {
      stale = true;
    };
  }, [neighboursOn, focusId, worldPath, revision, viewAs]);

  const model = useMemo(() => {
    if (!loaded) return null;
    // An Audience's axis and Eras come from what it may see: a hidden dated Node stretches neither (ADR 0034).
    const items = timelineItems(loaded.calendar, datedInView(loaded.dated, loaded.nodes, viewAs));
    const eras = buildAxisEras(
      loaded.calendar,
      loaded.eras.map((era) => ({ name: era.name, start: era.start, secret: era.secret })),
      items,
      loaded.calendar.present,
    );
    return {
      items,
      eras,
      epochs: epochMarkers(loaded.calendar, loaded.eras),
      renames: renameMarkers(loaded.calendar, loaded.renames),
    };
  }, [loaded, viewAs]);

  // The scale, the layout and the Fit rule. Null until the calendar and the viewport are known.
  const scene = useMemo(() => {
    if (!loaded || !model) return null;
    const fitShown = fitAvailable(model.eras.length, viewport, DEFAULT_MIN_ERA_PX);
    const fitting = fitOn && fitShown;
    const pxPerDay = fitting
      ? fitPxPerDay(model.eras.map((era) => era.endDay - era.startDay), viewport, DEFAULT_MIN_ERA_PX)
      : zoomPxPerDay(zoom);
    const layout = layoutAxis(model.eras, pxPerDay, DEFAULT_MIN_ERA_PX);
    const axisWidth = fitting ? viewport : layout.width;
    return { fitShown, fitting, pxPerDay, layout, axisWidth };
  }, [loaded, model, viewport, fitOn, zoom]);

  // Repeat ticks are asked only for the days on screen, padded by one viewport each side (ADR 0031: computed, never
  // stored). A scroll inside the requested days asks nothing new.
  const ticksOn = showsRepeatTicks(zoom);
  const visibleFrom = scene ? visibleDays(scene.layout, scrollLeft, viewport).from : null;
  const visibleTo = scene ? visibleDays(scene.layout, scrollLeft, viewport).to : null;
  const pxPerDay = scene?.pxPerDay ?? 0;
  useEffect(() => {
    if (visibleFrom === null || visibleTo === null || !ticksOn) return;
    const seen = { from: visibleFrom, to: visibleTo };
    const pad = Math.max(1, Math.ceil(viewport / Math.max(pxPerDay, 1e-9)));
    setRequested((prev) => (prev && rangeCovers(prev, seen) ? prev : requestRange(seen, pad)));
  }, [visibleFrom, visibleTo, ticksOn, viewport, pxPerDay]);

  const requestedFrom = requested?.from ?? null;
  const requestedTo = requested?.to ?? null;
  // One call for every repeating Node in the requested days. Nothing is asked when no dated Node repeats.
  useEffect(() => {
    const anyRepeats = loaded?.dated.some((node) => node.repeat !== null) ?? false;
    if (!loaded || !model || !ticksOn || !anyRepeats || requestedFrom === null || requestedTo === null) {
      setTicks(new Map());
      return;
    }
    let stale = false;
    const from = dateFromDay(loaded.calendar, requestedFrom);
    const to = dateFromDay(loaded.calendar, requestedTo);
    invoke<NodeOccurrencesLike[]>("repeat_occurrences_in_range", { worldPath, from, to })
      .then((found) => {
        if (!stale) setTicks(tickSpansByItem(loaded.calendar, model.items, found));
      })
      .catch((e) => {
        if (!stale) setError(String(e));
      });
    return () => {
      stale = true;
    };
  }, [loaded, model, ticksOn, worldPath, requestedFrom, requestedTo]);

  useEffect(() => {
    if (!scrollEl) return;
    const measure = () => setViewport(scrollEl.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(scrollEl);
    return () => observer.disconnect();
  }, [scrollEl]);

  if (!loaded || !model || !scene) {
    return error ? <p role="alert">{error}</p> : <p className="timeline-empty">This World has no calendar.</p>;
  }

  const { layout, fitShown, fitting, axisWidth, pxPerDay: scale } = scene;
  // What the Audience may see: a Node that is not Public and that it does not know is out of the Timeline, its Events and its tray alike.
  const visibleNodes = nodesInView(loaded.nodes, viewAs);
  const nodeById = new Map(visibleNodes.map((node) => [node.id, node]));
  const datedIds = new Set(model.items.map((item) => item.id));
  const filter: TimelineFilter = { chips, neighboursOnly: neighboursOn, hood };
  const shownItems = model.items.filter((item) => {
    const node = nodeById.get(item.id);
    return node !== undefined && passesTimelineFilter(node, filter);
  });
  const tray = unplacedNodes(visibleNodes, datedIds, filter);
  const chipNames = labelChipNames(visibleNodes);

  const periods = shownItems.filter((item) => item.kind === "period");
  const events = shownItems.filter((item) => item.kind === "event");
  const pxPerYear = scale * meanYearDays(loaded.calendar);
  const lanesMode = stackMode(pxPerYear) === "lanes";

  // Events: stacked into badges below 2 px a year, each in its own lane above it.
  const eventX = events.map((item) => ({ id: item.id, x: xForDay(layout, item.startDay), title: item.title }));
  const eventStacks = lanesMode ? eventX.map((e) => ({ x: e.x, ids: [e.id] })) : stackByX(eventX);
  const eventLanes = assignLanes(
    eventX.map((e) => ({ id: String(e.id), x0: e.x - EVENT_HALF_PX, x1: e.x + EVENT_HALF_PX })),
  );
  const eventRows = lanesMode ? Math.max(1, eventLanes.count) : 1;

  const periodTop = EVENT_TOP_PX + eventRows * EVENT_ROW_PX + 8;
  const periodBars = periods.map((item) => ({
    id: String(item.id),
    x0: xForDay(layout, item.startDay),
    x1: xForDay(layout, item.endDay),
  }));
  const periodLanes = assignLanes(periodBars);
  const axisHeight = periodTop + Math.max(1, periodLanes.count) * PERIOD_ROW_PX + 24;
  // The title of a Node that is not Public carries its marker on the Timeline too (ADR 0034).
  const titleOf = (id: number) => {
    const node = nodeById.get(id);
    return node ? canvasTitle(node, viewAs) : "";
  };
  // The class that marks a Node not known to everyone (known-by ticket 07), added to its button's own class.
  const withLevel = (base: string, id: number) => {
    const node = nodeById.get(id);
    const mark = node ? levelClass(node) : "";
    return [base, mark].filter(Boolean).join(" ");
  };

  return (
    <section aria-label="Timeline" className="timeline">
      <div className="timeline-toolbar">
        <div role="group" aria-label="Zoom" className="timeline-zoom">
          {ZOOM_LEVELS.map((level) => (
            <button key={level} type="button" aria-pressed={zoom === level} onClick={() => setZoom(level)}>
              {level[0].toUpperCase() + level.slice(1)}
            </button>
          ))}
        </div>
        {fitShown && (
          <button type="button" aria-pressed={fitting} onClick={() => setFitOn(!fitOn)}>
            Fit: {fitting ? "on" : "off"}
          </button>
        )}
        <label>
          <input
            type="checkbox"
            role="switch"
            checked={neighboursOn}
            disabled={focusId === null}
            onChange={(event) => setNeighboursOn(event.target.checked)}
          />
          Neighbours of the focus Node
        </label>
      </div>
      <ul className="graph-legend" aria-label="Legend">
        <li>
          <span className="legend-node-level" aria-hidden="true" /> {NODE_LEVEL_LEGEND}
        </li>
      </ul>
      {chipNames.length > 0 && (
        <div role="group" aria-label="Labels" className="timeline-chips">
          {chipNames.map((name) => {
            const on = chips.has(name);
            return (
              <button
                key={name}
                type="button"
                aria-pressed={on}
                onClick={() => {
                  const next = new Set(chips);
                  if (on) next.delete(name);
                  else next.add(name);
                  setChips(next);
                }}
              >
                {name}
              </button>
            );
          })}
        </div>
      )}
      <div className="timeline-tray">
        <button type="button" aria-expanded={trayOpen} onClick={() => setTrayOpen(!trayOpen)}>
          Unplaced ({tray.length})
        </button>
        {trayOpen && (
          <ul aria-label="Unplaced" className="timeline-tray-list">
            {tray.map((node) => (
              <li key={node.id}>
                <ItemButton
                  className={levelClass(node)}
                  title={canvasTitle(node, viewAs)}
                  label={canvasTitle(node, viewAs)}
                  onOpen={() => onOpenCard(node.id)}
                  onRecentre={() => onRecentre(node.id)}
                />
              </li>
            ))}
          </ul>
        )}
      </div>
      <div
        ref={setScrollEl}
        className="timeline-scroll"
        style={{ overflowX: "auto" }}
        onScroll={(event) => setScrollLeft(event.currentTarget.scrollLeft)}
      >
        <div className="timeline-axis" style={{ position: "relative", width: axisWidth, height: axisHeight }}>
          {layout.eras.map((era, i) => (
            <div key={`era-${i}`}>
              <div
                className="timeline-era"
                data-band={eraBandStyle(era)}
                style={{ position: "absolute", left: era.x0, width: era.width, top: 0, bottom: 0 }}
              >
                <span className="timeline-era-name">
                  {era.name}
                  {era.secret ? " (secret)" : ""}
                </span>
              </div>
              {i > 0 && (
                <div
                  className="timeline-break"
                  aria-hidden="true"
                  style={{ position: "absolute", left: era.x0 - 12, width: 12, top: 0, bottom: 0 }}
                />
              )}
            </div>
          ))}
          {model.epochs.map((marker) => (
            <span
              key={`epoch-${marker.day}`}
              className="timeline-marker timeline-epoch"
              style={{ position: "absolute", left: xForDay(layout, marker.day), top: EPOCH_TOP_PX }}
            >
              {marker.label}
            </span>
          ))}
          {model.renames.map((marker) => (
            <span
              key={`rename-${marker.day}-${marker.label}`}
              className="timeline-marker timeline-rename"
              style={{ position: "absolute", left: xForDay(layout, marker.day), top: RENAME_TOP_PX }}
            >
              {marker.label}
            </span>
          ))}
          {eventStacks.map((stack) => {
            const key = stack.ids[0];
            if (stack.ids.length === 1) {
              const id = stack.ids[0];
              const row = lanesMode ? (eventLanes.lanes.get(String(id)) ?? 0) : 0;
              return (
                <ItemButton
                  key={`event-${id}`}
                  className={withLevel("timeline-event", id)}
                  style={{ position: "absolute", left: stack.x - EVENT_HALF_PX, top: EVENT_TOP_PX + row * EVENT_ROW_PX }}
                  title={titleOf(id)}
                  label={titleOf(id)}
                  onOpen={() => onOpenCard(id)}
                  onRecentre={() => onRecentre(id)}
                />
              );
            }
            const open = openStacks.has(key);
            return (
              <div key={`stack-${key}`}>
                <button
                  type="button"
                  className="timeline-badge"
                  aria-expanded={open}
                  aria-label={`${stack.ids.length} Nodes: ${stack.ids.map(titleOf).join(", ")}`}
                  style={{ position: "absolute", left: stack.x - 10, top: EVENT_TOP_PX }}
                  onClick={() => {
                    const next = new Set(openStacks);
                    if (open) next.delete(key);
                    else next.add(key);
                    setOpenStacks(next);
                  }}
                >
                  {stack.ids.length}
                </button>
                {open && (
                  <ul
                    aria-label="Stacked Nodes"
                    className="timeline-stack-list"
                    style={{ position: "absolute", left: stack.x, top: EVENT_TOP_PX + EVENT_ROW_PX }}
                  >
                    {stack.ids.map((id) => (
                      <li key={id}>
                        <ItemButton
                          className={withLevel("", id)}
                          label={titleOf(id)}
                          title={titleOf(id)}
                          onOpen={() => onOpenCard(id)}
                          onRecentre={() => onRecentre(id)}
                        />
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            );
          })}
          {periods.map((item: TimelineItem) => {
            const lane = periodLanes.lanes.get(String(item.id)) ?? 0;
            const x0 = xForDay(layout, item.startDay);
            const x1 = xForDay(layout, item.endDay);
            return (
              <ItemButton
                key={`period-${item.id}`}
                className={withLevel("timeline-period", item.id)}
                style={{ position: "absolute", left: x0, width: Math.max(2, x1 - x0), top: periodTop + lane * PERIOD_ROW_PX }}
                title={titleOf(item.id)}
                label={titleOf(item.id)}
                onOpen={() => onOpenCard(item.id)}
                onRecentre={() => onRecentre(item.id)}
              />
            );
          })}
          {ticksOn &&
            [...ticks.entries()]
              .filter(([id]) => shownItems.some((item) => item.id === id))
              .flatMap(([id, spans]) =>
                spans.map((span, i) => {
                  const x0 = xForDay(layout, span.startDay);
                  const x1 = xForDay(layout, span.endDay);
                  return (
                    <span
                      key={`tick-${id}-${i}`}
                      className="timeline-tick"
                      aria-hidden="true"
                      style={{ position: "absolute", left: x0, width: Math.max(1, x1 - x0), top: periodTop, height: axisHeight - periodTop }}
                    />
                  );
                }),
              )}
        </div>
      </div>
    </section>
  );
}

// A Node on the Timeline: a button, so Tab reaches it. Enter (a click) opens the card; Shift+Enter or a double-click
// makes the Node the Graph focus.
function ItemButton({
  label,
  title,
  className,
  style,
  onOpen,
  onRecentre,
}: {
  label: string;
  title?: string;
  className?: string;
  style?: CSSProperties;
  onOpen: () => void;
  onRecentre: () => void;
}) {
  function onKey(event: KeyboardEvent<HTMLButtonElement>) {
    if (event.key === "Enter" && event.shiftKey) {
      event.preventDefault();
      onRecentre();
    }
  }
  return (
    <button
      type="button"
      className={className}
      title={title}
      style={style}
      onClick={onOpen}
      onDoubleClick={onRecentre}
      onKeyDown={onKey}
    >
      {label}
    </button>
  );
}
