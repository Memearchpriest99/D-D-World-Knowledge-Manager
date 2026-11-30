import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { NodeData } from "./Nodes";

// Nodes that have a title and nothing else, so the DM can fill them in later.
// Reloads whenever refreshKey changes (the Node list passes its own).
export function Stubs({
  worldPath,
  refreshKey,
  onOpen,
}: {
  worldPath: string;
  refreshKey: unknown;
  onOpen: (nodeId: number) => void;
}) {
  const [stubs, setStubs] = useState<NodeData[]>([]);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<NodeData[]>("list_stubs", { worldPath })
      .then(setStubs)
      .catch((e) => setError(String(e)));
  }, [worldPath, refreshKey]);

  return (
    <section>
      <h3>Stubs</h3>
      {stubs.length === 0 && <p>No Stubs.</p>}
      <ul>
        {stubs.map((s) => (
          <li key={s.id}>
            <button onClick={() => onOpen(s.id)}>{s.title}</button>
          </li>
        ))}
      </ul>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
