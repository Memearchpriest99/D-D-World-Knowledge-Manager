import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { LabelData } from "./Nodes";
import { useWorldRevision } from "./WorldRevision";

export interface SearchHit {
  id: number;
  title: string;
  hook: string;
  labels: LabelData[];
}

// Title search with an optional Label filter. All matching rules come back from the
// World Engine. Picking a result calls onJump with the Node id; the canvas can later
// focus that Node, until then the Nodes list opens its card.
export function Search({ worldPath, onJump }: { worldPath: string; onJump: (nodeId: number) => void }) {
  const [query, setQuery] = useState("");
  const [labelId, setLabelId] = useState<number | null>(null);
  const [labels, setLabels] = useState<LabelData[]>([]);
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [error, setError] = useState("");
  const { revision } = useWorldRevision();

  useEffect(() => {
    invoke<LabelData[]>("list_labels", { worldPath })
      .then(setLabels)
      .catch((e) => setError(String(e)));
  }, [worldPath, revision]);

  useEffect(() => {
    let current = true;
    invoke<SearchHit[]>("search_nodes", { worldPath, query, labelId })
      .then((found) => {
        if (current) {
          setHits(found);
          setError("");
        }
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, query, labelId, revision]);

  return (
    <section>
      <h2>Search Nodes</h2>
      <input
        type="search"
        id="search-nodes"
        aria-label="Search Nodes by title"
        placeholder="Search by title"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      <label>
        Label{" "}
        <select value={labelId ?? ""} onChange={(e) => setLabelId(e.target.value === "" ? null : Number(e.target.value))}>
          <option value="">All Labels</option>
          {labels.map((l) => (
            <option key={l.id} value={l.id}>
              {l.name}
            </option>
          ))}
        </select>
      </label>
      {query.trim() !== "" && hits.length === 0 && <p>No Nodes match.</p>}
      <ul>
        {hits.map((h) => (
          <li key={h.id} className="node-row">
            <div className="node-row-title">
              <button onClick={() => onJump(h.id)}>{h.title}</button>
              {h.labels.map((l) => (
                <span key={l.id} className="chip">
                  {l.name}
                </span>
              ))}
            </div>
            {h.hook && <div className="node-row-hook">{h.hook}</div>}
          </li>
        ))}
      </ul>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
