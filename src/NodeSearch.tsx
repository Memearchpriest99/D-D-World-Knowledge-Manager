import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { indexText, progressFor, type IndexProgress } from "./loreIndex";
import type { SearchMode } from "./nodeList";

// The one search field above the Node list (ticket 03). It owns no results: Nodes shows them through nodeListView.
// Title mode updates as the DM types; meaning mode searches on Enter and shows the index progress.
export function NodeSearch({
  worldPath,
  query,
  onQueryChange,
  mode,
  onModeChange,
  onSubmitMeaning,
  includeSecrets,
  onIncludeSecrets,
  labels,
  labelId,
  onLabel,
}: {
  worldPath: string;
  query: string;
  onQueryChange: (query: string) => void;
  mode: SearchMode;
  onModeChange: (mode: SearchMode) => void;
  onSubmitMeaning: () => void;
  includeSecrets: boolean;
  onIncludeSecrets: (on: boolean) => void;
  labels: { id: number; name: string }[];
  labelId: number | null;
  onLabel: (labelId: number | null) => void;
}) {
  const [progress, setProgress] = useState<IndexProgress | null>(null);

  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | null = null;
    // Listen first, then read: progress that changed in between arrives as an event.
    listen<IndexProgress>("embedding-progress", (e) => setProgress(e.payload))
      .then((stop) => {
        if (!live) return stop();
        unlisten = stop;
        return invoke<IndexProgress | null>("embedding_status").then((p) => {
          if (live) setProgress((current) => current ?? p);
        });
      })
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
  }, [worldPath]);

  const mine = progressFor(progress, worldPath);
  return (
    <section className="node-search" aria-label="Search and Label filter">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (mode === "meaning" && query.trim() !== "") onSubmitMeaning();
        }}
      >
        <input
          type="search"
          id="search-nodes"
          aria-label="Search Nodes"
          placeholder={mode === "title" ? "Search by title" : "Search by meaning, then Enter"}
          value={query}
          onChange={(e) => onQueryChange(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape" && query !== "") {
              e.preventDefault();
              onQueryChange("");
            }
          }}
        />
        <fieldset className="search-mode">
          <legend>Search mode</legend>
          <label>
            <input type="radio" name="search-mode" checked={mode === "title"} onChange={() => onModeChange("title")} /> By
            title
          </label>
          <label>
            <input type="radio" name="search-mode" checked={mode === "meaning"} onChange={() => onModeChange("meaning")} /> By
            meaning
          </label>
        </fieldset>
        {mode === "meaning" && (
          <label className={includeSecrets ? "secrets-on" : undefined}>
            <input type="checkbox" checked={includeSecrets} onChange={(e) => onIncludeSecrets(e.target.checked)} /> Include
            DM Secrets
          </label>
        )}
      </form>
      {mode === "meaning" && (
        <>
          <p role="status" aria-label="Search index" className="muted">
            {indexText(mine)}
          </p>
          {mine?.backfilling && <progress aria-label="Indexing progress" max={Math.max(mine.nodes, 1)} value={mine.embedded} />}
        </>
      )}
      {labels.length > 0 && (
        <div className="label-chips" role="group" aria-label="Filter by Label">
          {labels.map((l) => (
            <button
              key={l.id}
              type="button"
              className="chip chip-filter"
              aria-pressed={labelId === l.id}
              onClick={() => onLabel(labelId === l.id ? null : l.id)}
            >
              {l.name}
            </button>
          ))}
        </div>
      )}
    </section>
  );
}
