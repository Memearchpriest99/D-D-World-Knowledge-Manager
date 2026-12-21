import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import type { Core } from "cytoscape";
import { useWorldRevision } from "./WorldRevision";
import { blockedNodeIds, nextHighlight, type BlockedByLabel, type HighlightEvent } from "./labelBlock";
import { blockedEdgeIds as calendarEdgeIds, blockedNodeIds as calendarNodeIds, type CalendarRefusal } from "./calendarBlock";
import { soleAudienceEdgeIds, type SoleAudienceRefusal } from "./soleAudience";

interface LabelHighlightValue {
  // The refusal that is highlighted, or null when no Node is marked.
  highlight: BlockedByLabel | null;
  // The Node ids the canvas and the Node list mark as blocked: by a Label delete or a calendar edit (ticket 14).
  blocked: Set<number>;
  report: (event: HighlightEvent) => void;
  // The calendar edit refused most recently, or null. Its Edges are marked in the Edge list.
  calendar: CalendarRefusal | null;
  reportCalendar: (refusal: CalendarRefusal | null) => void;
  // The Edge ids the Edge list marks as blocked by a calendar edit.
  blockedEdges: Set<number>;
  // The sole-Audience refusal most recently shown for a Node delete, or null. Its Edges are marked in the Edge list.
  soleAudience: SoleAudienceRefusal | null;
  reportSoleAudience: (refusal: SoleAudienceRefusal | null) => void;
  // The Edge ids the Edge list marks as blocked by a Node delete (sole Audience).
  audienceEdges: Set<number>;
}

const LabelHighlightContext = createContext<LabelHighlightValue | null>(null);

// Holds the blocked-by-label highlight for the open World. Any World revision change clears it, since the blocking Nodes may have moved.
export function LabelHighlightProvider({ children }: { children: ReactNode }) {
  const { revision } = useWorldRevision();
  const [highlight, setHighlight] = useState<BlockedByLabel | null>(null);
  const [calendar, setCalendar] = useState<CalendarRefusal | null>(null);
  const [soleAudience, setSoleAudience] = useState<SoleAudienceRefusal | null>(null);
  const report = useCallback((event: HighlightEvent) => setHighlight((prev) => nextHighlight(prev, event)), []);
  const reportCalendar = useCallback((refusal: CalendarRefusal | null) => setCalendar(refusal), []);
  const reportSoleAudience = useCallback((refusal: SoleAudienceRefusal | null) => setSoleAudience(refusal), []);

  useEffect(() => {
    report({ type: "revisionChanged" });
    setCalendar(null);
    setSoleAudience(null);
  }, [revision, report]);

  const blocked = useMemo(() => {
    const ids = blockedNodeIds(highlight);
    for (const id of calendarNodeIds(calendar)) ids.add(id);
    return ids;
  }, [highlight, calendar]);
  const blockedEdges = useMemo(() => calendarEdgeIds(calendar), [calendar]);
  const audienceEdges = useMemo(() => soleAudienceEdgeIds(soleAudience), [soleAudience]);
  const value = useMemo(
    () => ({
      highlight,
      blocked,
      report,
      calendar,
      reportCalendar,
      blockedEdges,
      soleAudience,
      reportSoleAudience,
      audienceEdges,
    }),
    [highlight, blocked, report, calendar, reportCalendar, blockedEdges, soleAudience, reportSoleAudience, audienceEdges],
  );
  return <LabelHighlightContext.Provider value={value}>{children}</LabelHighlightContext.Provider>;
}

export function useLabelHighlight(): LabelHighlightValue {
  const value = useContext(LabelHighlightContext);
  if (value === null) throw new Error("useLabelHighlight must be used inside LabelHighlightProvider");
  return value;
}

// Sets the blocked class on every Node of a canvas, so the glow and badge follow the highlight.
export function markBlocked(cy: Core, blocked: Set<number>) {
  cy.nodes().forEach((n) => {
    n.toggleClass("blocked", blocked.has(Number(n.id())));
  });
}
