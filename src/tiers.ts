// Pure rules for the Tier settings panel (ticket 21). No React here, so the node test runner can load it.

// A Label as the panel shows it: enough to name it and to move it.
export interface LabelRef {
  id: number;
  name: string;
}

// One Tier as the World Engine's list_tiers returns it.
export interface TierInput {
  id: number;
  name: string;
  position: number;
  colour_slot: number;
  labels: LabelRef[];
}

export interface TierGroup {
  id: number;
  name: string;
  position: number;
  colourSlot: number;
  labels: LabelRef[];
}

export interface TierGrouping {
  // Tiers from the top band down.
  tiers: TierGroup[];
  // Labels that are in no Tier, by name.
  unassigned: LabelRef[];
}

// Groups the Labels by Tier. Tiers keep the engine's height order; Labels inside a Tier and the
// unassigned list are sorted by name.
export function groupLabelsByTier(tiers: TierInput[], labels: LabelRef[]): TierGrouping {
  const byName = (a: LabelRef, b: LabelRef) => a.name.localeCompare(b.name);
  const ordered = [...tiers]
    .sort((a, b) => a.position - b.position)
    .map((t) => ({
      id: t.id,
      name: t.name,
      position: t.position,
      colourSlot: t.colour_slot,
      labels: [...t.labels].sort(byName),
    }));
  const tiered = new Set(ordered.flatMap((t) => t.labels.map((l) => l.id)));
  const unassigned = labels.filter((l) => !tiered.has(l.id)).sort(byName);
  return { tiers: ordered, unassigned };
}

// The short confirmation after a Label moves. from is the Tier it left (null when it was in no Tier);
// to is the Tier it joined (null when it was removed from its Tier).
export function moveMessage(move: { label: string; from: string | null; to: string | null }): string {
  if (move.to === null) return `Removed ${move.label} from ${move.from}`;
  if (move.from === null) return `Assigned ${move.label} to ${move.to}`;
  return `Moved ${move.label} to ${move.to}`;
}

// The Tier a Label is in, or null when it is in no Tier.
export function tierIdFor(grouping: TierGrouping, labelId: number): number | null {
  const holder = grouping.tiers.find((t) => t.labels.some((l) => l.id === labelId));
  return holder ? holder.id : null;
}
