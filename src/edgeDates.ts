// Edge since and until dates (ADR 0026, ticket 06). Pure: no DOM, no Tauri. The engine checks the calendar and the
// order of the two dates, and it decides the Time State warning; this module reads the two forms into the engine's
// shape and words the warning.

import type { DatedView } from "./inWorldDate";

/** An Edge's dates as the engine returns them. */
export interface EdgeDates {
  edgeId: number;
  since: DatedView | null;
  until: DatedView | null;
  timeStateWarning: boolean;
}

/** The gentle warning for a current Edge whose until has passed, or null. Nothing is changed for it. */
export function timeStateWarningText(dates: EdgeDates | null): string | null {
  return dates?.timeStateWarning
    ? "This Edge is marked current, but its until date has passed. Time State is unchanged; change it if the Edge is no longer true."
    : null;
}

/** The batch of a Node's Edge dates, keyed by Edge id, so each Edge row finds its own. */
export function edgeDatesById(list: EdgeDates[]): Map<number, EdgeDates> {
  return new Map(list.map((dates) => [dates.edgeId, dates]));
}
