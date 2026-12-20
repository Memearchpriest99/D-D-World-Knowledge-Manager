import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useWorldRevision } from "./WorldRevision";
import { needsDetailView, type NeedsDetailItem } from "./needsDetail";

// Nodes the DM has marked Needs detail (ADR 0030): provisional, with the open question still unsettled. Shown beside
// the Stubs list and reloaded whenever the World revision moves, so removing the Label closes the item.
export function NeedsDetailList({ worldPath, onOpen }: { worldPath: string; onOpen: (nodeId: number) => void }) {
  const { revision } = useWorldRevision();
  const [nodes, setNodes] = useState<NeedsDetailItem[]>([]);
  const [error, setError] = useState("");

  useEffect(() => {
    let current = true;
    invoke<NeedsDetailItem[]>("list_needs_detail", { worldPath })
      .then((found) => {
        if (current) setNodes(found);
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, revision]);

  const view = needsDetailView(nodes);

  return (
    <section aria-label="Needs detail">
      <h3>Needs detail</h3>
      {view.emptyMessage !== null ? (
        <p className="muted">{view.emptyMessage}</p>
      ) : (
        <ul>
          {view.items.map((n) => (
            <li key={n.id}>
              <button onClick={() => onOpen(n.id)}>{n.title}</button>
            </li>
          ))}
        </ul>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
