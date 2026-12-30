import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { EdgeData } from "./Edges";
import { EdgeStateControls } from "./EdgeControls";
import { edgeEnds, edgeStateWords } from "./edgeState";
import { edgeBadge } from "./knownBy";
import { useWorldRevision } from "./WorldRevision";
import { useFlushRegistry } from "./FlushContext";
import { flushThen } from "./flush";
import { showsKnownBy } from "./secretNodes";
import type { ViewAs } from "./viewAs";

// The Edge the DM tapped on the canvas. Titles come from the canvas answer that was tapped.
export interface SelectedEdge {
  id: number;
  source: number;
  sourceTitle: string;
  targetTitle: string;
}

// A small bar beside the canvas toolbar for the selected Edge: its Predicate and endpoints in text,
// its Time State and Certainty in words, the same two controls as the Edges list, and Reverse direction.
// The Edge is read from its source Node's Edges, so it shows even when the canvas filter hides it. Reloads on every write.
// In View as the Known by badge is not drawn, as on the card and the canvas (ADR 0028, 0034).
export function EdgeActionBar({
  worldPath,
  edge,
  onClose,
  viewAs,
}: {
  worldPath: string;
  edge: SelectedEdge;
  onClose: () => void;
  viewAs: ViewAs;
}) {
  const { revision, mutate } = useWorldRevision();
  // Pending card typing is saved before the write, as the state controls do (ticket 30).
  const flushes = useFlushRegistry();
  const [found, setFound] = useState<EdgeData | null | undefined>(undefined);
  const [error, setError] = useState("");

  // Swaps source and target. The bar reloads from the revision, so its wording follows the new direction.
  async function reverse(id: number) {
    try {
      await flushThen(flushes, () => mutate("reverse_edge", { id }));
      setError("");
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => {
    let live = true;
    invoke<EdgeData[]>("node_edges", { worldPath, nodeId: edge.source })
      .then((list) => {
        if (live) setFound(list.find((e) => e.id === edge.id) ?? null);
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [worldPath, edge.id, edge.source, revision]);

  const ends = found ? edgeEnds(found.direction, edge.sourceTitle, edge.targetTitle) : null;
  // The level in the bar, as on the list. None during View as (showsKnownBy is then false).
  const badge = found && showsKnownBy(viewAs) ? edgeBadge(found, viewAs) : null;

  return (
    <section aria-label="Selected Edge" className="edge-action-bar">
      {found ? (
        <>
          <p>
            {ends?.from} —{found.predicate}→ {ends?.to}
          </p>
          <p>{edgeStateWords(found)}</p>
          {badge && <p className="audience-badge">[{badge}]</p>}
          <EdgeStateControls edge={found} />
          <p>
            <button type="button" onClick={() => void reverse(found.id)}>
              Reverse direction
            </button>
          </p>
        </>
      ) : (
        found === null && <p className="muted">This Edge is no longer in the World.</p>
      )}
      <button type="button" onClick={onClose}>
        Close Edge
      </button>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
