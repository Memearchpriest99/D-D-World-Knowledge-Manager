import { useEffect, useState, type FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  fallbackNotice,
  indexText,
  matchText,
  progressFor,
  type IndexProgress,
  type LoreSearchResult,
} from "./loreIndex";
import { logUi } from "./diagnostics";

// Search by meaning (ticket 04). The shell keeps the open World's vectors fresh in the background and
// reports progress; a search embeds the query, or falls back to keywords in titles and hooks when AI is off.
export function LoreSearch({ worldPath, onJump }: { worldPath: string; onJump: (nodeId: number) => void }) {
  const [progress, setProgress] = useState<IndexProgress | null>(null);
  const [query, setQuery] = useState("");
  const [includeSecrets, setIncludeSecrets] = useState(false);
  const [result, setResult] = useState<LoreSearchResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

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

  async function search(e: FormEvent) {
    e.preventDefault();
    if (query.trim() === "") return;
    setBusy(true);
    setError("");
    logUi("lore.search", { includeSecrets });
    try {
      setResult(await invoke<LoreSearchResult>("search_lore", { worldPath, query, includeSecrets }));
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  const mine = progressFor(progress, worldPath);
  const notice = result ? fallbackNotice(result) : null;
  return (
    <section className="lore-search">
      <h2>Search by Meaning</h2>
      <p role="status" aria-label="Search index" className="muted">
        {indexText(mine)}
      </p>
      {mine?.backfilling && (
        <progress aria-label="Indexing progress" max={Math.max(mine.nodes, 1)} value={mine.embedded} />
      )}
      <form onSubmit={(e) => void search(e)}>
        <input
          type="search"
          aria-label="Search lore by meaning"
          placeholder="Ask about your lore"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <button type="submit" disabled={busy || query.trim() === ""}>
          Search
        </button>
        <label className={includeSecrets ? "secrets-on" : undefined}>
          <input type="checkbox" checked={includeSecrets} onChange={(e) => setIncludeSecrets(e.target.checked)} /> Include
          DM Secrets
        </label>
      </form>
      {notice && (
        <p role="status" className="lore-fallback">
          {notice}
        </p>
      )}
      {result && result.hits.length === 0 && <p>Nothing in this World matches.</p>}
      {result && result.hits.length > 0 && (
        <ul aria-label="Lore search results">
          {result.hits.map((h) => (
            <li key={h.id} className="node-row">
              <div className="node-row-title">
                <button onClick={() => onJump(h.id)}>{h.title}</button>
                {h.labels.map((l) => (
                  <span key={l.id} className="chip">
                    {l.name}
                  </span>
                ))}
                {matchText(h) && <span className="muted">{matchText(h)}</span>}
              </div>
              {h.hook && <div className="node-row-hook">{h.hook}</div>}
            </li>
          ))}
        </ul>
      )}
      {result?.includeSecrets && <p className="secrets-on">These results searched DM Secrets too.</p>}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
