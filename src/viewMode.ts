// The view mode of the canvas pane: graph (the ego-graph) or tree (tier bands). Switching keeps the
// selected Node and the hop range, so only the mode changes. No DOM or Tauri here.
import type { HopRange } from "./hopRange";

export type ViewMode = "graph" | "tree";

export const VIEW_MODES: readonly ViewMode[] = ["graph", "tree"];

export function modeLabel(mode: ViewMode): string {
  return mode === "graph" ? "Graph" : "Tree";
}

export interface CanvasState {
  mode: ViewMode;
  focusId: number | null;
  range: HopRange;
}

export function switchMode(state: CanvasState, mode: ViewMode): CanvasState {
  return { ...state, mode };
}
