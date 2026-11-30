import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { EdgeData } from "./Edges";
import { EdgeStateControls } from "./EdgeControls";
import { edgeStateWords } from "./edgeState";
import { useWorldRevision } from "./WorldRevision";

// The Edge the DM tapped on the canvas. Titles come from the canvas answer that was tapped.
export interface SelectedEdge {
  id: number;
  source: number;
  sourceTitle: string;
  targetTitle: string;
}

// A small bar beside the canvas toolbar for the selected Edge: its Predicate and endpoints in text,
// its Time State and Certainty in words, and the same two controls as the Edges list. The Edge is read
// from its source Node's Edges, so it shows even when the canvas filter hides it. Reloads on every write.
export function EdgeActionBar({ worldPath, edge, onClose }: { worldPath: string; edge: SelectedEdge; onClose: () => void }) {
  const { revision } = useWorldRevision();
  const [found, setFound] = useState<EdgeData | null | undefined>(undefined);
  const [error, setError] = useState("");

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

  return (
    <section aria-label="Selected Edge" className="edge-action-bar">
      {found ? (
        <>
          <p>
            {edge.sourceTitle} —{found.predicate}→ {edge.targetTitle}
          </p>
          <p>{edgeStateWords(found)}</p>
          <EdgeStateControls edge={found} />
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
