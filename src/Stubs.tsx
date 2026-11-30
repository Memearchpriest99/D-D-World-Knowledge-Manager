import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { NodeData } from "./Nodes";
import { useWorldRevision } from "./WorldRevision";

// Nodes that have a title and nothing else, so the DM can fill them in later.
// Reloads whenever the World revision moves.
export function Stubs({ worldPath, onOpen }: { worldPath: string; onOpen: (nodeId: number) => void }) {
  const { revision } = useWorldRevision();
  const [stubs, setStubs] = useState<NodeData[]>([]);
  const [error, setError] = useState("");

  useEffect(() => {
    let current = true;
    invoke<NodeData[]>("list_stubs", { worldPath })
      .then((found) => {
        if (current) setStubs(found);
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, revision]);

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
