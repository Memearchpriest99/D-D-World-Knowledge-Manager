import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import type { Core } from "cytoscape";
import { useWorldRevision } from "./WorldRevision";
import { blockedNodeIds, nextHighlight, type BlockedByLabel, type HighlightEvent } from "./labelBlock";

interface LabelHighlightValue {
  // The refusal that is highlighted, or null when no Node is marked.
  highlight: BlockedByLabel | null;
  // The Node ids the canvas and the Node list mark as blocked-by-label.
  blocked: Set<number>;
  report: (event: HighlightEvent) => void;
}

const LabelHighlightContext = createContext<LabelHighlightValue | null>(null);

// Holds the blocked-by-label highlight for the open World. Any World revision change clears it, since the blocking Nodes may have moved.
export function LabelHighlightProvider({ children }: { children: ReactNode }) {
  const { revision } = useWorldRevision();
  const [highlight, setHighlight] = useState<BlockedByLabel | null>(null);
  const report = useCallback((event: HighlightEvent) => setHighlight((prev) => nextHighlight(prev, event)), []);

  useEffect(() => {
    report({ type: "revisionChanged" });
  }, [revision, report]);

  const blocked = useMemo(() => blockedNodeIds(highlight), [highlight]);
  const value = useMemo(() => ({ highlight, blocked, report }), [highlight, blocked, report]);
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
