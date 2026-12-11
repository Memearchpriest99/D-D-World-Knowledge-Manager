// Tree mode link routing on a fixed sample layout: no drawn link may pass through a Node. The layout
// has a Node with two containers, a containment link that skips two bands (a shortcut), a link within
// one band, and a plain link across bands. The drawn line is rebuilt from the segment weights and
// distances TreeMode hands to Cytoscape, so the test checks what is drawn, not only the waypoints.
import { test } from "node:test";
import assert from "node:assert/strict";
import { BAND_HEIGHT_PX, routeWaypoints, segmentParams, type Point } from "../../src/treeModel.ts";

// TreeMode's lane clearance and the Node box: a 24px ellipse, 36px for the focus Node.
const LANE_CLEARANCE_PX = 36;
const NODE_HALF_PX = 12;
const FOCUS_HALF_PX = 18;

const bandCentreY = (band: number) => band * BAND_HEIGHT_PX + BAND_HEIGHT_PX / 2;
const bandAt = (y: number) => Math.floor(y / BAND_HEIGHT_PX);

interface Placed {
  id: string;
  band: number;
  x: number;
  half: number;
}

// Band 0 is the top. Port Vell is inside both Southreach and Khazan. Ashford sits in Khazan and, as a
// shortcut, directly in Eldermarch two bands up.
const LAYOUT: Record<string, Placed> = {
  eldermarch: { id: "eldermarch", band: 0, x: 360, half: NODE_HALF_PX },
  king: { id: "king", band: 0, x: 760, half: FOCUS_HALF_PX },
  northmarch: { id: "northmarch", band: 1, x: 180, half: NODE_HALF_PX },
  southreach: { id: "southreach", band: 1, x: 540, half: NODE_HALF_PX },
  khazan: { id: "khazan", band: 2, x: 180, half: NODE_HALF_PX },
  port_vell: { id: "port_vell", band: 2, x: 540, half: NODE_HALF_PX },
  ashford: { id: "ashford", band: 3, x: 180, half: NODE_HALF_PX },
  lord_mire: { id: "lord_mire", band: 3, x: 360, half: NODE_HALF_PX },
  sable: { id: "sable", band: 3, x: 540, half: NODE_HALF_PX },
};

// [source, target, kind]: containment links run child to container, as the engine stores them.
const EDGES: [string, string, string][] = [
  ["northmarch", "eldermarch", "containment"],
  ["southreach", "eldermarch", "containment"],
  ["khazan", "northmarch", "containment"],
  ["port_vell", "southreach", "containment"],
  ["port_vell", "khazan", "containment"], // second container, within one band
  ["ashford", "khazan", "containment"],
  ["lord_mire", "ashford", "containment"], // within one band
  ["ashford", "eldermarch", "containment"], // shortcut across two bands
  ["sable", "port_vell", "containment"],
  ["king", "lord_mire", "plain"], // across bands, not containment
  ["khazan", "port_vell", "plain"], // within one band
];

// The waypoints TreeMode's moveTo computes for one link: the Nodes of each band are the occupied lanes.
function waypointsFor(source: Placed, target: Placed): Point[] {
  const occupied = new Map<number, number[]>();
  for (const node of Object.values(LAYOUT)) {
    occupied.set(node.band, [...(occupied.get(node.band) ?? []), node.x]);
  }
  return routeWaypoints({
    from: { x: source.x, band: source.band },
    to: { x: target.x, band: target.band },
    bandY: bandCentreY,
    occupied: (band) => occupied.get(band) ?? [],
    clearance: LANE_CLEARANCE_PX,
  });
}

// The drawn polyline, rebuilt from the weights and distances the segments curve style is given.
function drawnPolyline(p0: Point, p1: Point, points: Point[]): Point[] {
  if (points.length === 0) return [p0, p1];
  const { weights, distances } = segmentParams(p0, p1, points);
  const ws = weights.split(" ").map(Number);
  const ds = distances.split(" ").map(Number);
  const dx = p1.x - p0.x;
  const dy = p1.y - p0.y;
  const len = Math.hypot(dx, dy);
  const nx = -dy / len;
  const ny = dx / len;
  const bends = ws.map((w, i) => ({ x: p0.x + w * dx + ds[i] * nx, y: p0.y + w * dy + ds[i] * ny }));
  return [p0, ...bends, p1];
}

// Liang-Barsky: true when the segment from a to b touches the square centred on c with half-width r.
function segmentTouchesBox(a: Point, b: Point, c: Point, r: number): boolean {
  let t0 = 0;
  let t1 = 1;
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const edges: [number, number][] = [
    [-dx, a.x - (c.x - r)],
    [dx, c.x + r - a.x],
    [-dy, a.y - (c.y - r)],
    [dy, c.y + r - a.y],
  ];
  for (const [p, q] of edges) {
    if (p === 0) {
      if (q < 0) return false;
      continue;
    }
    const t = q / p;
    if (p < 0) {
      if (t > t1) return false;
      t0 = Math.max(t0, t);
    } else {
      if (t < t0) return false;
      t1 = Math.min(t1, t);
    }
  }
  return t0 <= t1;
}

const centre = (n: Placed): Point => ({ x: n.x, y: bandCentreY(n.band) });

test("every sample link is drawn through the bands it crosses and never through a Node box", () => {
  const offenders: string[] = [];
  for (const [sourceId, targetId, kind] of EDGES) {
    const source = LAYOUT[sourceId];
    const target = LAYOUT[targetId];
    const points = waypointsFor(source, target);
    const line = drawnPolyline(centre(source), centre(target), points);
    for (const node of Object.values(LAYOUT)) {
      if (node.id === sourceId || node.id === targetId) continue;
      for (let i = 0; i + 1 < line.length; i++) {
        if (segmentTouchesBox(line[i], line[i + 1], centre(node), node.half)) {
          offenders.push(`${kind} link ${sourceId} -> ${targetId} passes through ${node.id}`);
        }
      }
    }
  }
  assert.deepEqual(offenders, []);
});

test("the sample layout exercises each routing case: adjacent, within one band, and across bands", () => {
  const waypointCount = (s: string, t: string) => waypointsFor(LAYOUT[s], LAYOUT[t]).length;
  assert.equal(waypointCount("northmarch", "eldermarch"), 0, "adjacent bands need no bend point");
  assert.equal(waypointCount("ashford", "eldermarch"), 2, "the shortcut bends once per band it crosses");
  assert.equal(waypointCount("king", "lord_mire"), 2, "a plain link across bands bends once per band it crosses");
  assert.equal(waypointCount("khazan", "port_vell"), 1, "a link within one band goes above its Nodes");
});
