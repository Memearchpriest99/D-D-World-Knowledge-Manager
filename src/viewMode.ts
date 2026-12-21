// The view mode of the canvas pane: graph (the ego-graph), tree (tier bands) or timeline (the calendar axis, only
// when the World has a calendar, ADR 0031). Switching keeps the selected Node and the hop range, so only the mode
// changes. No DOM or Tauri here.
import type { HopRange } from "./hopRange";

export type ViewMode = "graph" | "tree" | "timeline";

// The two modes every World has. The Timeline is added by availableModes when there is a calendar.
export const VIEW_MODES: readonly ViewMode[] = ["graph", "tree"];

export function availableModes(hasCalendar: boolean): readonly ViewMode[] {
  return hasCalendar ? [...VIEW_MODES, "timeline"] : VIEW_MODES;
}

export function modeLabel(mode: ViewMode): string {
  if (mode === "graph") return "Graph";
  if (mode === "tree") return "Tree";
  return "Timeline";
}

export interface CanvasState {
  mode: ViewMode;
  focusId: number | null;
  range: HopRange;
}

export function switchMode(state: CanvasState, mode: ViewMode): CanvasState {
  return { ...state, mode };
}
