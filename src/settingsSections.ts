// The settings dialog's sections and the Label filter requests it sends (ticket 02). Pure logic: no React,
// so node --test can pin what each screen offers and how the Node list's Label filter moves.

export type SettingsSection = "tiers" | "ai" | "diagnostics" | "licences" | "labels" | "calendar" | "summaries" | "shortcuts";

// The sections in dialog order. With no World open, only AI and GPU, Diagnostics and Licences apply.
export function settingsSections(worldOpen: boolean): SettingsSection[] {
  return worldOpen
    ? ["tiers", "ai", "diagnostics", "licences", "labels", "calendar", "summaries", "shortcuts"]
    : ["ai", "diagnostics", "licences"];
}

// A request to change the Node list's Label filter. With ifLabelId set, the filter moves only while it is that Label,
// so deleting a Label clears the filter only when the filter was on it.
export interface LabelFilterRequest {
  labelId: number | null;
  ifLabelId?: number;
}

// The Label filter after a request, given the filter now.
export function labelFilterAfter(current: number | null, request: LabelFilterRequest): number | null {
  if (request.ifLabelId !== undefined && current !== request.ifLabelId) return current;
  return request.labelId;
}
