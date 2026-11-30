// The canvas filter: whether past Edges and rumored Edges are included in graph and tree queries.
// Pure: no DOM or Tauri. The default hides past Edges and shows rumors (spec stories 13-17).

export interface EdgeFilter {
  includePast: boolean;
  includeRumors: boolean;
}

export const DEFAULT_EDGE_FILTER: EdgeFilter = { includePast: false, includeRumors: true };

// The query parameters the engine commands take, always explicit so the view never relies on defaults.
export function filterParams(filter: EdgeFilter): { includePast: boolean; includeRumors: boolean } {
  return { includePast: filter.includePast, includeRumors: filter.includeRumors };
}
export type FilterToggle = "past" | "rumors";

// The filter with one toggle changed; the other keeps its value.
export function setToggle(filter: EdgeFilter, toggle: FilterToggle, on: boolean): EdgeFilter {
  return toggle === "past" ? { ...filter, includePast: on } : { ...filter, includeRumors: on };
}

// The filter choices remembered per World path while the World is open. Keyed by path; a World
// with no entry gets the default. Returns a new memory, so the old one is not changed.
export type FilterMemory = Record<string, EdgeFilter>;

export function filterForWorld(memory: FilterMemory, worldPath: string): EdgeFilter {
  return memory[worldPath] ?? DEFAULT_EDGE_FILTER;
}

export function rememberFilter(memory: FilterMemory, worldPath: string, filter: EdgeFilter): FilterMemory {
  return { ...memory, [worldPath]: filter };
}
