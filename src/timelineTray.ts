// Which Nodes the Timeline shows (ADR 0031, ticket 11): Event and Period Nodes, the Unplaced tray of those with no
// date, the Label chips and the "Neighbours of the focus Node" switch. Pure logic: no DOM, no Tauri.

// A Node as the Timeline sees it: its id, title and the names of its Labels.
export interface TimelineNode {
  id: number;
  title: string;
  labels: string[];
}

export interface TimelineFilter {
  // The Label chips on. A Node passes when it carries at least one of them; none on means every Node passes.
  chips: Set<string>;
  // The "Neighbours of the focus Node" switch, and the focus Node's 1-hop neighbourhood it limits to.
  neighboursOnly: boolean;
  hood: Set<number>;
}

const TIMELINE_LABELS = ["event", "period"];

function lower(name: string): string {
  return name.toLowerCase();
}

// An Event or Period Node, by its Label name (ignoring case, as the engine's built-in Labels are recognised).
export function isTimelineNode(labels: string[]): boolean {
  return labels.some((label) => TIMELINE_LABELS.includes(lower(label)));
}

// The Nodes that pass the chips and the neighbours switch.
export function passesTimelineFilter(node: TimelineNode, filter: TimelineFilter): boolean {
  if (filter.neighboursOnly && !filter.hood.has(node.id)) return false;
  if (filter.chips.size > 0 && !node.labels.some((label) => filter.chips.has(label))) return false;
  return true;
}

// The Unplaced tray: Timeline Nodes with no date, filtered the same way as the axis, in title order.
export function unplacedNodes<N extends TimelineNode>(nodes: N[], datedIds: Set<number>, filter: TimelineFilter): N[] {
  return nodes
    .filter((node) => isTimelineNode(node.labels) && !datedIds.has(node.id) && passesTimelineFilter(node, filter))
    .sort((a, b) => a.title.localeCompare(b.title));
}

// The Label chips offered: the Labels on Timeline Nodes, except Event and Period (they define the Timeline), sorted.
export function labelChipNames(nodes: TimelineNode[]): string[] {
  const names = new Set<string>();
  for (const node of nodes) {
    if (!isTimelineNode(node.labels)) continue;
    for (const label of node.labels) {
      if (!TIMELINE_LABELS.includes(lower(label))) names.add(label);
    }
  }
  return [...names].sort((a, b) => a.localeCompare(b));
}
