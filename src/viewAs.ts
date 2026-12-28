// "View as" (ADR 0028, ticket 02): the canvas as one Audience knows it. Pure: no DOM or Tauri, so node --test can pin it.
// The engine decides what each filter leaves out. This module decides what the canvas asks for: hidden queries send the
// filters, ghosted queries send none and fade the set the engine names as hidden (the same preference as the as-of view).
import type { AsOfDate, AsOfPreference } from "./asOf";

// The Audience the canvas is viewed as: a Node id, or null for "DM (everything)".
export type ViewAs = number | null;

export const DM_EVERYTHING: ViewAs = null;

// The Nodes and Edges the view leaves out, by id, as the engine names them (hidden_in_view, camelCase on the wire).
export interface HiddenInView {
  nodeIds: number[];
  edgeIds: number[];
}

// The Audience the engine filters by: the Audience when hiding, none when ghosting (the canvas fades what is hidden).
export function audienceParam(view: ViewAs, preference: AsOfPreference): number | null {
  return preference === "hidden" ? view : null;
}

// Whether either view filter is on: the as-of date, or an Audience. With neither, nothing is left out.
export function viewActive(date: AsOfDate | null, view: ViewAs): boolean {
  return date !== null || view !== null;
}

// Whether the canvas fades what the view leaves out (ghosted, with a filter on) rather than removing it.
export function ghostingActive(date: AsOfDate | null, view: ViewAs, preference: AsOfPreference): boolean {
  return preference === "ghosted" && viewActive(date, view);
}

// The number of Nodes and Edges the view leaves out.
export function hiddenCount(hidden: HiddenInView | null): number {
  return hidden ? hidden.nodeIds.length + hidden.edgeIds.length : 0;
}

// The "N hidden" chip text, or null when no view is on (there is nothing to return from).
export function hiddenChipLabel(date: AsOfDate | null, view: ViewAs, hidden: HiddenInView | null): string | null {
  if (!viewActive(date, view)) return null;
  return `${hiddenCount(hidden)} hidden`;
}

// A stable text key for the view, for request keys that must change when any part of it does.
export function viewKey(date: AsOfDate | null, view: ViewAs, preference: AsOfPreference): string {
  const dateText = date ? `${date.year}-${date.month}-${date.day}` : "none";
  return `${preference}:${dateText}:${view ?? "dm"}`;
}

// Whose view a drawing belongs to, without the date: a step of the date keeps the old drawing until the new one arrives,
// and a change of Audience does not. The preference counts only for an Audience, whose ghosted answer holds everything.
export function viewerKey(view: ViewAs, preference: AsOfPreference): string {
  return view === null ? "dm" : `${preference}:${view}`;
}

// An answer to a query, with the viewer it was asked for (viewerKey). The canvas, the Tree and the hidden count draw an
// answer only while it belongs to the viewer on screen, so an old Audience never stays drawn while the new one loads.
export interface ViewAnswer<T> {
  view: string;
  data: T;
}

// The answer to draw for the View now, or null while the answer for it is still loading.
export function answerForView<T>(answer: ViewAnswer<T> | null, view: string): T | null {
  return answer !== null && answer.view === view ? answer.data : null;
}
