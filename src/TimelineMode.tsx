// The Timeline canvas mode (ADR 0031, ticket 10): Era bands, Epoch and rename markers, Events as markers, Periods as
// lane bars, and repeat ticks at month and day zoom. The layout is pure (timelineAxis, timelineLanes); this file loads
// the engine's answers and draws them. Click, stacking, filters and the Unplaced tray are not here (ticket 11).
import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useWorldRevision } from "./WorldRevision";
import type { Calendar, DatedRename } from "./calendar";
import type { Era } from "./eras";
import {
  DEFAULT_MIN_ERA_PX,
  ZOOM_LEVELS,
  buildAxisEras,
  dateFromDay,
  epochMarkers,
  fitAvailable,
  fitPxPerDay,
  layoutAxis,
  renameMarkers,
  showsRepeatTicks,
  tickSpans,
  timelineItems,
  xForDay,
  zoomPxPerDay,
  type AxisDate,
  type DatedNodeLike,
  type Span,
  type TimelineItem,
  type ZoomLevel,
} from "./timelineAxis";
import { assignLanes } from "./timelineLanes";

interface Occurrence {
  start: AxisDate;
  end: AxisDate | null;
}

interface Loaded {
  calendar: Calendar;
  eras: Era[];
  dated: DatedNodeLike[];
  renames: DatedRename[];
}

const PERIOD_ROW_PX = 18;
const EVENT_ROW_PX = 24;

export function TimelineMode({ worldPath }: { worldPath: string }) {
  const { revision } = useWorldRevision();
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const [ticks, setTicks] = useState<Map<number, Span[]>>(new Map());
  const [zoom, setZoom] = useState<ZoomLevel>("era");
  const [fitOn, setFitOn] = useState(false);
  const [viewport, setViewport] = useState(0);
  const [error, setError] = useState("");
  const [scrollEl, setScrollEl] = useState<HTMLDivElement | null>(null);

  useEffect(() => {
    let stale = false;
    Promise.all([
      invoke<Calendar | null>("read_calendar", { worldPath }),
      invoke<Era[]>("list_eras", { worldPath }),
      invoke<DatedNodeLike[]>("list_dated", { worldPath }),
      invoke<DatedRename[]>("list_calendar_renames", { worldPath }),
    ])
      .then(([calendar, eras, dated, renames]) => {
        if (stale) return;
        setLoaded(calendar ? { calendar, eras, dated, renames } : null);
        setError("");
      })
      .catch((e) => {
        if (!stale) setError(String(e));
      });
    return () => {
      stale = true;
    };
  }, [worldPath, revision]);

  const model = useMemo(() => {
    if (!loaded) return null;
    const items = timelineItems(loaded.calendar, loaded.dated);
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
  }, [loaded]);

  // Repeat ticks are asked for only at month and day zoom, over the whole axis (ADR 0031: computed, never stored).
  const ticksOn = zoom === "month" || zoom === "day" ? showsRepeatTicks(zoom) : false;
  useEffect(() => {
    if (!loaded || !model || !ticksOn || model.eras.length === 0) {
      setTicks(new Map());
      return;
    }
    let stale = false;
    const first = dateFromDay(loaded.calendar, model.eras[0].startDay);
    const last = dateFromDay(loaded.calendar, model.eras[model.eras.length - 1].endDay - 1);
    Promise.all(
      model.items.map((item) =>
        invoke<Occurrence[]>("repeat_occurrences", { worldPath, nodeId: item.id, from: first, to: last }).then(
          (found) => [item, tickSpans(loaded.calendar, found, item.startDay)] as const,
        ),
      ),
    )
      .then((rows) => {
        if (!stale) setTicks(new Map(rows.map(([item, spans]) => [item.id, spans])));
      })
      .catch((e) => {
        if (!stale) setError(String(e));
      });
    return () => {
      stale = true;
    };
  }, [loaded, model, ticksOn, worldPath]);

  useEffect(() => {
    if (!scrollEl) return;
    const measure = () => setViewport(scrollEl.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(scrollEl);
    return () => observer.disconnect();
  }, [scrollEl]);

  if (!loaded || !model) {
    return error ? <p role="alert">{error}</p> : <p className="timeline-empty">This World has no calendar.</p>;
  }

  const eraCount = model.eras.length;
  const fitShown = fitAvailable(eraCount, viewport, DEFAULT_MIN_ERA_PX);
  const fitting = fitOn && fitShown;
  const pxPerDay = fitting
    ? fitPxPerDay(model.eras.map((era) => era.endDay - era.startDay), viewport, DEFAULT_MIN_ERA_PX)
    : zoomPxPerDay(zoom);
  const layout = layoutAxis(model.eras, pxPerDay, DEFAULT_MIN_ERA_PX);
  const axisWidth = fitting ? viewport : layout.width;

  const periods = model.items.filter((item) => item.kind === "period");
  const events = model.items.filter((item) => item.kind === "event");
  const periodBars = periods.map((item) => ({
    id: String(item.id),
    x0: xForDay(layout, item.startDay),
    x1: xForDay(layout, item.endDay),
  }));
  const lanes = assignLanes(periodBars);
  const periodTop = EVENT_ROW_PX + 8;
  const axisHeight = periodTop + Math.max(1, lanes.count) * PERIOD_ROW_PX + 24;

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
      </div>
      <div ref={setScrollEl} className="timeline-scroll" style={{ overflowX: "auto" }}>
        <div className="timeline-axis" style={{ position: "relative", width: axisWidth, height: axisHeight }}>
          {layout.eras.map((era, i) => (
            <div key={`era-${i}`}>
              <div
                className={`timeline-era${era.secret ? " timeline-era-secret" : ""}`}
                style={{ position: "absolute", left: era.x0, width: era.width, top: 0, bottom: 0 }}
              >
                <span className="timeline-era-name">
                  {era.name}
                  {era.secret ? " (secret)" : ""}
                </span>
              </div>
              {i > 0 && (
                <div className="timeline-break" aria-hidden="true" style={{ position: "absolute", left: era.x0 - 12, width: 12, top: 0, bottom: 0 }} />
              )}
            </div>
          ))}
          {model.epochs.map((marker) => (
            <span key={`epoch-${marker.day}`} className="timeline-marker timeline-epoch" style={{ position: "absolute", left: xForDay(layout, marker.day), top: 0 }}>
              {marker.label}
            </span>
          ))}
          {model.renames.map((marker) => (
            <span key={`rename-${marker.day}-${marker.label}`} className="timeline-marker timeline-rename" style={{ position: "absolute", left: xForDay(layout, marker.day), top: 16 }}>
              {marker.label}
            </span>
          ))}
          {events.map((item: TimelineItem) => (
            <span key={`event-${item.id}`} className="timeline-event" title={item.title} style={{ position: "absolute", left: xForDay(layout, item.startDay) - 4, top: EVENT_ROW_PX }}>
              {item.title}
            </span>
          ))}
          {periods.map((item) => {
            const lane = lanes.lanes.get(String(item.id)) ?? 0;
            const x0 = xForDay(layout, item.startDay);
            const x1 = xForDay(layout, item.endDay);
            return (
              <span key={`period-${item.id}`} className="timeline-period" title={item.title} style={{ position: "absolute", left: x0, width: Math.max(2, x1 - x0), top: periodTop + lane * PERIOD_ROW_PX }}>
                {item.title}
              </span>
            );
          })}
          {ticksOn &&
            [...ticks.entries()].flatMap(([id, spans]) =>
              spans.map((span, i) => {
                const x0 = xForDay(layout, span.startDay);
                const x1 = xForDay(layout, span.endDay);
                return (
                  <span key={`tick-${id}-${i}`} className="timeline-tick" aria-hidden="true" style={{ position: "absolute", left: x0, width: Math.max(1, x1 - x0), top: periodTop, height: axisHeight - periodTop }} />
                );
              }),
            )}
        </div>
      </div>
    </section>
  );
}
