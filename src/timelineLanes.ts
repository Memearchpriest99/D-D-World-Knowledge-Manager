// Lane assignment for the Periods on the Timeline (ADR 0031, ticket 10). A bar takes the first lane whose last bar
// ends before it starts, with a gap, so overlapping Periods stack into separate lanes and separate ones share one.
// Pure logic: no DOM.

export interface LaneBar {
  id: string;
  x0: number;
  x1: number;
}

export interface LaneAssignment {
  lanes: Map<string, number>;
  count: number;
}

const LANE_GAP_PX = 4;

export function assignLanes(bars: LaneBar[]): LaneAssignment {
  const ordered = [...bars].sort((a, b) => a.x0 - b.x0);
  const laneEnds: number[] = [];
  const lanes = new Map<string, number>();
  for (const bar of ordered) {
    let lane = laneEnds.findIndex((end) => end < bar.x0 - LANE_GAP_PX);
    if (lane < 0) {
      lane = laneEnds.length;
      laneEnds.push(bar.x1);
    } else {
      laneEnds[lane] = bar.x1;
    }
    lanes.set(bar.id, lane);
  }
  return { lanes, count: laneEnds.length };
}
