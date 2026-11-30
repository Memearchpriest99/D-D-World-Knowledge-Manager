// Pure layout arithmetic for graph-mode Predicate labels. No DOM or Cytoscape here, so the
// spacing rules can be tested with node --test.

// Labels are 11 px system-ui. An average lowercase glyph is about 0.55 em wide; this is an
// estimate, and the canvas overlap check uses real Cytoscape boxes to catch what it misses.
export const LABEL_FONT_PX = 11;
const AVG_GLYPH_EM = 0.55;

export const LABEL_MAX_LINE_WIDTH_PX = 120;
export const LABEL_MAX_LINES = 3;
export const LABEL_PADDING_PX = 4;
export const NODE_SIZE_PX = 24;
export const NODE_CLEARANCE_PX = 16;
export const MIN_SPACING_PX = 48;
export const MAX_SPACING_PX = 240;

export function estimateTextWidth(text: string, fontPx = LABEL_FONT_PX): number {
  return [...text].length * fontPx * AVG_GLYPH_EM;
}

// Greedy word wrap. Words longer than the line are broken by character. When the text needs more
// than maxLines, the last kept line ends with an ellipsis.
export function wrapPredicate(
  text: string,
  maxLineWidth = LABEL_MAX_LINE_WIDTH_PX,
  maxLines = LABEL_MAX_LINES,
): string[] {
  const lines: string[] = [];
  let current = "";
  const push = (word: string) => {
    const candidate = current === "" ? word : current + " " + word;
    if (estimateTextWidth(candidate) <= maxLineWidth) {
      current = candidate;
      return;
    }
    if (current !== "") lines.push(current);
    current = "";
    for (const ch of word) {
      if (estimateTextWidth(current + ch) > maxLineWidth && current !== "") {
        lines.push(current);
        current = "";
      }
      current += ch;
    }
  };
  for (const word of text.split(/\s+/).filter(Boolean)) push(word);
  if (current !== "") lines.push(current);

  if (lines.length <= maxLines) return lines;
  const kept = lines.slice(0, maxLines);
  let last = kept[maxLines - 1];
  while (last.length > 0 && estimateTextWidth(last + "…") > maxLineWidth) last = last.slice(0, -1);
  kept[maxLines - 1] = last.trimEnd() + "…";
  return kept;
}

// Room a ring needs so its longest Predicate fits between two Nodes: the single-line estimate
// plus the Node and clearance, bounded so one very long Predicate cannot push the view apart.
export function ringSpacing(longestPredicate: string): number {
  const room = estimateTextWidth(longestPredicate) + LABEL_PADDING_PX * 2 + NODE_SIZE_PX + NODE_CLEARANCE_PX;
  return Math.min(MAX_SPACING_PX, Math.max(MIN_SPACING_PX, Math.round(room)));
}

export const ALWAYS_LABEL_EDGE_LIMIT = 40;

// The widest ring's room, so every ring's longest Predicate fits.
export function viewSpacing(longestPerRing: string[]): number {
  return longestPerRing.reduce((widest, text) => Math.max(widest, ringSpacing(text)), MIN_SPACING_PX);
}

const SPACING_STEP_PX = 12;

// One step wider for the overlap check, capped at the maximum.
export function widenSpacing(current: number): number {
  return Math.min(MAX_SPACING_PX, current + SPACING_STEP_PX);
}

export function labelsAlwaysVisible(edgeCount: number): boolean {
  return edgeCount <= ALWAYS_LABEL_EDGE_LIMIT;
}

// Shown above the threshold, where Predicates appear on hover or zoom instead.
export function predicateNotice(edgeCount: number): string | null {
  if (labelsAlwaysVisible(edgeCount)) return null;
  return `Predicates shown on hover because this view has ${edgeCount} links`;
}

// The longest label per ring, where an Edge belongs to the outer ring it reaches.
export function longestPredicateByRing(edges: { ring: number; text: string }[]): Record<number, string> {
  const byRing: Record<number, string> = {};
  for (const { ring, text } of edges) {
    const current = byRing[ring];
    if (current === undefined || estimateTextWidth(text) > estimateTextWidth(current)) byRing[ring] = text;
  }
  return byRing;
}
