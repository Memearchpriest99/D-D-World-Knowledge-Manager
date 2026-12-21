// The Timeline axis scale (ADR 0031, ticket 10): day numbers under the calendar's leap rule, the per-Era minimum
// width with break marks, the Fit scale and its availability rule, and the zoom levels. Pure logic: no React, no
// DOM, so node --test can pin it. Scale is linear inside each Era; an Era is never narrower than its minimum.

export const BREAK_PX = 12;
// Fit keeps this much of the viewport free (the prototype's 10 px margin on each side).
export const FIT_MARGIN_PX = 20;
export const DEFAULT_MIN_ERA_PX = 100;

export interface AxisCalendar {
  months: { days: number }[];
  leap: { every: number; month: number; days: number } | null;
}

export interface AxisDate {
  year: number;
  month: number;
  day: number;
}

// Days in a year (the leap month adds its extra days in a leap year). A year is a leap year when the year is a
// multiple of the rule's interval, the same test the engine applies.
export function daysInYear(calendar: AxisCalendar, year: number): number {
  let total = 0;
  for (let month = 1; month <= calendar.months.length; month++) total += daysInMonth(calendar, year, month);
  return total;
}

export function daysInMonth(calendar: AxisCalendar, year: number, month: number): number {
  const base = calendar.months[month - 1]?.days ?? 0;
  const leap = calendar.leap;
  if (leap && leap.month === month && mod(year, leap.every) === 0) return base + leap.days;
  return base;
}

// The day number of a date, counted from the start of year zero (negative before it). Whole years come first; the
// leap years among them are counted in closed form, so a long history costs no loop.
export function dayIndex(calendar: AxisCalendar, date: AxisDate): number {
  const normal = calendar.months.reduce((sum, m) => sum + m.days, 0);
  const leap = calendar.leap;
  const leapYears = leap ? countLeapYearsBefore(date.year, leap.every) : 0;
  let days = date.year * normal + (leap ? leapYears * leap.days : 0);
  for (let month = 1; month < date.month; month++) days += daysInMonth(calendar, date.year, month);
  return days + (date.day - 1);
}

// Leap years in [0, year): for year 0 there are none; before zero the count is negative, matching the day numbers.
function countLeapYearsBefore(year: number, every: number): number {
  return Math.floor((year - 1) / every) + 1 - (Math.floor(-1 / every) + 1);
}

function mod(a: number, n: number): number {
  return ((a % n) + n) % n;
}

export interface AxisEra {
  name: string;
  startDay: number;
  endDay: number;
  secret: boolean;
}

export interface EraLayout extends AxisEra {
  x0: number;
  width: number;
}

export interface AxisLayout {
  eras: EraLayout[];
  width: number;
}

// An Era's on-screen width: its span at the scale, never under the minimum width.
export function eraWidth(spanDays: number, pxPerDay: number, minEraPx: number): number {
  return Math.max(spanDays * pxPerDay, minEraPx);
}

// Eras end to end, each with its own width, separated by a break mark of BREAK_PX.
export function layoutAxis(eras: AxisEra[], pxPerDay: number, minEraPx: number): AxisLayout {
  let x = 0;
  const laid: EraLayout[] = eras.map((era, i) => {
    if (i > 0) x += BREAK_PX;
    const width = eraWidth(era.endDay - era.startDay, pxPerDay, minEraPx);
    const laidEra = { ...era, x0: x, width };
    x += width;
    return laidEra;
  });
  return { eras: laid, width: x };
}

// The x position of a day, linear inside its Era. Null when the day lies outside the axis.
export function dayToX(layout: AxisLayout, day: number): number | null {
  for (const era of layout.eras) {
    if (day >= era.startDay && day < era.endDay) {
      return era.x0 + ((day - era.startDay) / (era.endDay - era.startDay)) * era.width;
    }
  }
  return null;
}

// Fit is offered only when every Era keeps its minimum width on screen: n minimum widths plus the breaks must fit
// the viewport less its margin (the prototype's rule). Below that the toggle is hidden.
export function fitAvailable(eraCount: number, viewportPx: number, minEraPx: number): boolean {
  if (eraCount === 0) return true;
  const need = eraCount * minEraPx + (eraCount - 1) * BREAK_PX;
  return need <= viewportPx - FIT_MARGIN_PX;
}

// The scale (px per day) at which the whole axis exactly fills the viewport, with each Era at least its minimum.
// Found by bisection, since the total width only grows with the scale.
export function fitPxPerDay(spansDays: number[], viewportPx: number, minEraPx: number): number {
  const available = viewportPx - FIT_MARGIN_PX;
  const breaks = Math.max(0, spansDays.length - 1) * BREAK_PX;
  const total = (k: number) => spansDays.reduce((sum, span) => sum + eraWidth(span, k, minEraPx), 0) + breaks;
  let lo = 0;
  let hi = available;
  for (let i = 0; i < 80; i++) {
    const mid = (lo + hi) / 2;
    if (total(mid) > available) hi = mid;
    else lo = mid;
  }
  return lo;
}

export const ZOOM_LEVELS = ["era", "year", "month", "day"] as const;
export type ZoomLevel = (typeof ZOOM_LEVELS)[number];

const ZOOM_PX_PER_DAY: Record<ZoomLevel, number> = {
  // Under 2 px a year on an Earth-length year, so the default view stacks Events into badges (ticket 14).
  era: 0.005,
  year: 0.5,
  month: 2,
  day: 12,
};

export function zoomPxPerDay(zoom: ZoomLevel): number {
  return ZOOM_PX_PER_DAY[zoom];
}

// Repeating Events and Periods are drawn as ticks only at the two closest zooms, as ADR 0031 asks.
export function showsRepeatTicks(zoom: ZoomLevel): boolean {
  return zoom === "month" || zoom === "day";
}

// ---- Model: engine data to positioned items ----

export type DatePrecisionLike = "day" | "month" | "year";

// The engine's InWorldDate: a year may be unknown, and the month and day are those the precision asks for.
export interface DateLike {
  year: number | null;
  month: number | null;
  day: number | null;
  precision: DatePrecisionLike;
  about: boolean;
}

export interface DatedViewLike {
  date: DateLike;
  display: string;
}

// The engine's DatedNode: an Event or Period with a start, and an end only on a Period. The repeat is set on a
// Node that repeats; the Timeline asks for occurrences only of those.
export interface DatedNodeLike {
  nodeId: number;
  title: string;
  kind: "event" | "period";
  start: DatedViewLike | null;
  end: DatedViewLike | null;
  repeat: { everyYears: number; until: { year: number; month: number; day: number } | null } | null;
}

// The engine's answer to the bulk occurrences request: the occurrences of one repeating Node in the range.
export interface NodeOccurrencesLike {
  nodeId: number;
  occurrences: { start: AxisDate; end: AxisDate | null }[];
}

export interface TimelineItem {
  id: number;
  title: string;
  kind: "event" | "period";
  startDay: number;
  endDay: number;
}

export interface EraInputLike {
  name: string;
  start: AxisDate | null;
  secret: boolean;
}

export interface EpochEraLike {
  name: string;
  start: AxisDate | null;
  epoch: { beforeLabel: string; afterLabel: string; yearZero: boolean } | null;
}

export interface RenameLike {
  kind: "month" | "weekday";
  number: number;
  name: string;
  effective: AxisDate;
}

export interface MarkerDay {
  day: number;
  label: string;
}

export interface Span {
  startDay: number;
  endDay: number;
}

// The first and last day (exclusive end) that a date covers at its precision: a day, a whole month or a whole year.
export function intervalOf(calendar: AxisCalendar, date: DateLike): Span | null {
  if (date.year === null) return null;
  const year = date.year;
  const month = date.month ?? 1;
  const day = date.day ?? 1;
  if (date.precision === "day") {
    const start = dayIndex(calendar, { year, month, day });
    return { startDay: start, endDay: start + 1 };
  }
  if (date.precision === "month") {
    const start = dayIndex(calendar, { year, month, day: 1 });
    return { startDay: start, endDay: start + daysInMonth(calendar, year, month) };
  }
  const start = dayIndex(calendar, { year, month: 1, day: 1 });
  return { startDay: start, endDay: start + daysInYear(calendar, year) };
}

// The items with a known year. An Event is a marker on its start; a Period spans to the end of its end date. Nodes
// with no year are left out here: the unplaced tray (ticket 11) takes them.
export function timelineItems(calendar: AxisCalendar, nodes: DatedNodeLike[]): TimelineItem[] {
  const items: TimelineItem[] = [];
  for (const node of nodes) {
    const start = node.start ? intervalOf(calendar, node.start.date) : null;
    if (!start) continue;
    const end = node.end ? intervalOf(calendar, node.end.date) : null;
    if (end) {
      items.push({ id: node.nodeId, title: node.title, kind: "period", startDay: start.startDay, endDay: end.endDay });
    } else {
      items.push({ id: node.nodeId, title: node.title, kind: "event", startDay: start.startDay, endDay: start.startDay + 1 });
    }
  }
  return items;
}

// The Eras along the axis. The first Era opens at the earliest item (or one year before the present when there is
// none); each Era runs to the next one's start, and the last runs to the latest of its own year, the latest item and
// the present date, so the whole axis is visible.
export function buildAxisEras(
  calendar: AxisCalendar,
  eras: EraInputLike[],
  items: Span[],
  present: AxisDate,
): AxisEra[] {
  if (eras.length === 0) return [];
  const starts = eras.map((era) => (era.start ? dayIndex(calendar, era.start) : null));
  const presentDay = dayIndex(calendar, present);
  const second = starts[1] ?? null;
  const candidates = [...items.map((item) => item.startDay), ...(second === null ? [] : [second])];
  const axisStart =
    candidates.length > 0 ? Math.min(...candidates) : presentDay - daysInYear(calendar, present.year);
  const last = eras.length - 1;
  const lastStart = starts[last] ?? axisStart;
  const lastYear = eras[last].start?.year ?? present.year;
  const axisEnd = Math.max(
    lastStart + daysInYear(calendar, lastYear),
    presentDay,
    ...items.map((item) => item.endDay),
  );
  return eras.map((era, i) => {
    const startDay = i === 0 ? axisStart : (starts[i] as number);
    const endDay = i < last ? (starts[i + 1] as number) : axisEnd;
    return { name: era.name, startDay, endDay, secret: era.secret };
  });
}

// An Epoch marker sits where its Era begins; the first Era has no start and so no marker.
export function epochMarkers(calendar: AxisCalendar, eras: EpochEraLike[]): MarkerDay[] {
  const markers: MarkerDay[] = [];
  for (const era of eras) {
    if (!era.start || !era.epoch) continue;
    markers.push({ day: dayIndex(calendar, era.start), label: `Epoch ${era.epoch.afterLabel}` });
  }
  return markers;
}

// A month rename marks the day it takes effect on. Weekday renames have no place on the axis.
export function renameMarkers(calendar: AxisCalendar, renames: RenameLike[]): MarkerDay[] {
  return renames
    .filter((rename) => rename.kind === "month")
    .map((rename) => ({
      day: dayIndex(calendar, rename.effective),
      label: `Month ${rename.number} is ${rename.name}`,
    }));
}

// The repeat ticks of every repeating item, by item id, from the engine's one bulk answer. An answer entry for an item
// not on the axis is left out.
export function tickSpansByItem(
  calendar: AxisCalendar,
  items: TimelineItem[],
  found: NodeOccurrencesLike[],
): Map<number, Span[]> {
  const ownStart = new Map(items.map((item) => [item.id, item.startDay] as const));
  const spans = new Map<number, Span[]>();
  for (const node of found) {
    const own = ownStart.get(node.nodeId);
    if (own === undefined) continue;
    spans.set(node.nodeId, tickSpans(calendar, node.occurrences, own));
  }
  return spans;
}

// The repeat ticks for one Node: every occurrence from the engine except the Node's own first day, which is already
// drawn as the item itself.
export function tickSpans(
  calendar: AxisCalendar,
  occurrences: { start: AxisDate; end: AxisDate | null }[],
  ownStartDay: number,
): Span[] {
  const spans: Span[] = [];
  for (const occurrence of occurrences) {
    const startDay = dayIndex(calendar, occurrence.start);
    if (startDay === ownStartDay) continue;
    const endDay = occurrence.end ? dayIndex(calendar, occurrence.end) + 1 : startDay + 1;
    spans.push({ startDay, endDay });
  }
  return spans;
}

// The calendar date of a day number: the inverse of dayIndex. The year is estimated from the average year length,
// then corrected, so it stays exact under any leap rule.
export function dateFromDay(calendar: AxisCalendar, day: number): AxisDate {
  const normal = calendar.months.reduce((sum, m) => sum + m.days, 0);
  const average = normal + (calendar.leap ? calendar.leap.days / calendar.leap.every : 0);
  let year = Math.floor(day / average);
  while (dayIndex(calendar, { year, month: 1, day: 1 }) > day) year--;
  while (dayIndex(calendar, { year: year + 1, month: 1, day: 1 }) <= day) year++;
  let remaining = day - dayIndex(calendar, { year, month: 1, day: 1 });
  let month = 1;
  while (remaining >= daysInMonth(calendar, year, month)) {
    remaining -= daysInMonth(calendar, year, month);
    month++;
  }
  return { year, month, day: remaining + 1 };
}

// The x position of a day on the axis, with the two ends clamped: a day before the axis sits at its left edge and a
// day at or after its end sits at the right edge, so a Period that ends on the last day still has a width.
export function xForDay(layout: AxisLayout, day: number): number {
  const first = layout.eras[0];
  if (!first) return 0;
  if (day <= first.startDay) return first.x0;
  const last = layout.eras[layout.eras.length - 1];
  if (day >= last.endDay) return layout.width;
  return dayToX(layout, day) ?? layout.width;
}

// ---- Visible range (ticket 11): the day under an x position, and the days on screen ----

export interface DayRange {
  from: number;
  to: number;
}

// The day under an x position. A position in a break mark reads the start of the Era after it; past the axis it reads
// the axis end, so the clamp matches xForDay.
export function dayAtX(layout: AxisLayout, x: number): number {
  const eras = layout.eras;
  if (eras.length === 0) return 0;
  if (x <= eras[0].x0) return eras[0].startDay;
  for (const era of eras) {
    if (x < era.x0) return era.startDay;
    if (x <= era.x0 + era.width) {
      return era.startDay + Math.floor(((x - era.x0) / era.width) * (era.endDay - era.startDay));
    }
  }
  return eras[eras.length - 1].endDay;
}

// The days under the scrolled viewport: from its left edge to its right edge.
export function visibleDays(layout: AxisLayout, scrollLeft: number, viewportPx: number): DayRange {
  return { from: dayAtX(layout, scrollLeft), to: dayAtX(layout, scrollLeft + viewportPx) };
}

// The days asked of the engine: the visible days padded on each side, so a small scroll needs no new request.
export function requestRange(visible: DayRange, padDays: number): DayRange {
  return { from: visible.from - padDays, to: visible.to + padDays };
}

// True while the visible days lie inside the days already requested.
export function rangeCovers(requested: DayRange, visible: DayRange): boolean {
  return visible.from >= requested.from && visible.to <= requested.to;
}

// How an Era's band is drawn: a secret Era is hatched, so it reads as a gap without its name being hidden (ADR 0026).
export type EraBandStyle = "solid" | "hatched";

export function eraBandStyle(era: AxisEra): EraBandStyle {
  return era.secret ? "hatched" : "solid";
}
