// Saved onboarding summaries (ADR 0023, ADR 0037): the shapes the Settings section reads. Summaries are read and
// deleted here; no new ones are made.

/** A Node onboarding created, as a saved summary lists it. */
export interface CreatedNode {
  id: number;
  title: string;
}

/** A saved summary as the shell returns it (load_onboarding_summary). */
export interface OnboardingSummaryRecord {
  mode: string;
  modeName: string;
  text: string;
  nodes: CreatedNode[];
}

export function createdNodesLine(nodes: CreatedNode[]): string {
  if (nodes.length === 0) return "No Nodes were created.";
  return `${nodes.length === 1 ? "Node" : "Nodes"} created: ${nodes.map((n) => n.title).join(", ")}`;
}
