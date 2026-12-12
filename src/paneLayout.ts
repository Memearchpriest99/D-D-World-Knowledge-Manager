// The widths of the sidebar and the index card, which the DM drags to taste. Pure logic: clamping,
// keyboard steps, and reading and writing the saved layout, so the next launch starts the same way.

export interface PaneWidths {
  side: number;
  card: number;
}

export const DEFAULT_WIDTHS: PaneWidths = { side: 280, card: 380 };
export const MIN_SIDE = 180;
export const MIN_CARD = 240;
/** The canvas always keeps at least this much room. */
export const MIN_CANVAS = 320;
/** Width taken by the two splitter handles. */
export const SPLITTER_TOTAL = 12;
export const STORAGE_KEY = "dm-world.pane-widths";
export const KEY_STEP = 16;
export const KEY_STEP_BIG = 64;

/** Which splitter moves: the one right of the sidebar, or the one left of the card. */
export type Edge = "side" | "card";

/** Keeps both widths within their minimums and leaves the canvas its minimum, shrinking the one not being dragged first. */
export function clampWidths(widths: PaneWidths, total: number, dragging: Edge | null = null): PaneWidths {
  let side = Math.max(MIN_SIDE, Math.round(widths.side));
  let card = Math.max(MIN_CARD, Math.round(widths.card));
  const room = total - SPLITTER_TOTAL - MIN_CANVAS;
  if (room < MIN_SIDE + MIN_CARD) return { side: MIN_SIDE, card: MIN_CARD };
  let over = side + card - room;
  if (over > 0) {
    // Take the excess from the pane the DM is not dragging, then from the other.
    const first: Edge = dragging === "side" ? "card" : "side";
    const min = { side: MIN_SIDE, card: MIN_CARD };
    const sizes = { side, card };
    for (const edge of [first, first === "side" ? "card" : "side"] as Edge[]) {
      const take = Math.min(over, sizes[edge] - min[edge]);
      sizes[edge] -= take;
      over -= take;
    }
    side = sizes.side;
    card = sizes.card;
  }
  return { side, card };
}

/** The widths after dragging `edge` to a pointer at `x` (pixels from the left of the World), in a World `total` wide. */
export function dragTo(widths: PaneWidths, edge: Edge, x: number, total: number): PaneWidths {
  const next = edge === "side" ? { ...widths, side: x } : { ...widths, card: total - x };
  return clampWidths(next, total, edge);
}

/** The widths after an arrow key on a focused splitter; Left and Right move the handle that way. */
export function nudge(widths: PaneWidths, edge: Edge, key: string, big: boolean, total: number): PaneWidths | null {
  if (key !== "ArrowLeft" && key !== "ArrowRight") return null;
  const step = (big ? KEY_STEP_BIG : KEY_STEP) * (key === "ArrowRight" ? 1 : -1);
  // The card's edge moves opposite to its width: dragging it right shrinks the card.
  const delta = edge === "side" ? step : -step;
  const next = edge === "side" ? { ...widths, side: widths.side + delta } : { ...widths, card: widths.card + delta };
  return clampWidths(next, total, edge);
}

/** Reads a saved layout; anything missing or damaged gives the defaults. */
export function parseWidths(raw: string | null): PaneWidths {
  if (raw === null) return DEFAULT_WIDTHS;
  try {
    const value: unknown = JSON.parse(raw);
    if (typeof value === "object" && value !== null) {
      const { side, card } = value as Record<string, unknown>;
      if (typeof side === "number" && typeof card === "number" && Number.isFinite(side) && Number.isFinite(card)) {
        return { side, card };
      }
    }
  } catch {
    // fall through to the defaults
  }
  return DEFAULT_WIDTHS;
}

export function serializeWidths(widths: PaneWidths): string {
  return JSON.stringify({ side: Math.round(widths.side), card: Math.round(widths.card) });
}
