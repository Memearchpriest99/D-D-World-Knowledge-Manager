// Which empty state each part of the World screen shows (ticket 06). Pure logic: no React and no invoke, so
// node --test can pin it. The screen decides nothing else; it only renders what these rules return.

/** The first step the DM can take from an empty part of the screen. */
export type FirstStep = "createFirst" | "pickNode";

/** The Node list shows the "Create your first Node" prompt in a blank World, unless a search is showing results. */
export function listShowsFirstStep(input: { nodeCount: number; showingResults: boolean }): boolean {
  return input.nodeCount === 0 && !input.showingResults;
}

/** The canvas: the first-step prompt in a blank World, a pointer to the list when nothing is focused, else nothing. */
export function canvasPrompt(input: { nodeCount: number; focusId: number | null }): FirstStep | null {
  if (input.nodeCount === 0) return "createFirst";
  return input.focusId === null ? "pickNode" : null;
}

/** The card area: a hint pointing at the list and canvas while nothing is selected, else nothing. */
export function cardPrompt(input: { nodeCount: number; selected: boolean }): FirstStep | null {
  if (input.selected) return null;
  return input.nodeCount === 0 ? "createFirst" : "pickNode";
}

/** The Stubs section is shown only when the World has Stubs, so no empty heading appears. */
export function showStubsSection(stubCount: number): boolean {
  return stubCount > 0;
}
