// The "as of a date" view (ADR 0031, ticket 12): the date the scrubber holds, the app preference that says whether
// what the date leaves out is hidden or ghosted (ADR 0028, shared with the audience view), and the pure rules the
// canvas needs. Pure: no DOM or Tauri, so node --test can pin it.
import type { Calendar, CalendarDate } from "./calendar";

export type AsOfDate = CalendarDate;

// Hidden leaves the Nodes and Edges out of the query; ghosted keeps them and fades them.
export type AsOfPreference = "hidden" | "ghosted";

export const DEFAULT_AS_OF_PREFERENCE: AsOfPreference = "hidden";

// The app preference is remembered across sessions, not per World.
export const AS_OF_PREFERENCE_KEY = "dm-world.asOfPreference";

// Anything that is not "ghosted" reads as the default, so a stale or edited value never breaks the canvas.
export function parseAsOfPreference(raw: string | null | undefined): AsOfPreference {
  return raw === "ghosted" ? "ghosted" : DEFAULT_AS_OF_PREFERENCE;
}

// The date the engine filters by. A ghosted view asks for everything and fades what the date leaves out, so it sends
// no date; the hidden view sends the date and the engine leaves those Nodes and Edges out.
export function asOfParam(date: AsOfDate | null, preference: AsOfPreference): AsOfDate | null {
  return preference === "hidden" ? date : null;
}

// A stable text key for a date and preference, for request keys that must change when either does.
export function asOfKey(date: AsOfDate | null, preference: AsOfPreference): string {
  return date ? `${preference}:${date.year}-${date.month}-${date.day}` : `${preference}:none`;
}

// The World's present date, the starting point when the scrubber is turned on.
export function presentAsOf(calendar: Calendar): AsOfDate {
  return { ...calendar.present };
}

// One month earlier or later, the day kept where the month is long enough. Years wrap through the month list.
export function stepMonth(calendar: Calendar, date: AsOfDate, delta: 1 | -1): AsOfDate {
  const count = calendar.months.length;
  if (count === 0) return { ...date };
  const index = date.month - 1 + delta;
  const wrapped = ((index % count) + count) % count;
  const year = date.year + Math.floor(index / count);
  const month = calendar.months[wrapped];
  return { year, month: month.number, day: Math.min(date.day, month.days) };
}

// The Nodes and Edges the engine reports as outside the date, as sets the canvas can test by id.
export interface GhostSet {
  nodes: ReadonlySet<number>;
  edges: ReadonlySet<number>;
}

export function ghostSet(hidden: { node_ids: number[]; edge_ids: number[] } | null): GhostSet | null {
  if (!hidden) return null;
  return { nodes: new Set(hidden.node_ids), edges: new Set(hidden.edge_ids) };
}

// The canvas class of a ghosted Node or Edge: faded and dashed, so it does not rely on colour alone.
export const AS_OF_GHOST_CLASS = "as-of-ghost";

export function ghostClass(ghost: GhostSet | null, id: number, kind: "nodes" | "edges"): string {
  return ghost?.[kind].has(id) ? AS_OF_GHOST_CLASS : "";
}
