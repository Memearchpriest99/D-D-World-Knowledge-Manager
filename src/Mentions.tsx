import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { NodeData } from "./Nodes";
import { useWorldRevision } from "./WorldRevision";
import { VocabHint } from "./VocabHint";
import type { VocabTerm } from "./vocabulary";

export interface SearchHitData {
  id: number;
  title: string;
  hook: string;
  labels: { id: number; name: string }[];
}

// The stored form of a mention. The Node id is the reference; the title is what the text shows.
// Must match the token the World Engine reads (crates/world-engine/src/mentions.rs).
export function mentionToken(id: number, title: string): string {
  return `@[${title}](node:${id})`;
}

interface Query {
  start: number;
  end: number;
  text: string;
}

// The "@words" typed just before the cursor, if any. The @ must start a word.
function openQuery(value: string, cursor: number): Query | null {
  const before = value.slice(0, cursor);
  const at = before.lastIndexOf("@");
  if (at < 0) return null;
  if (at > 0 && !/\s/.test(before[at - 1])) return null;
  const text = before.slice(at + 1);
  if (/[\n[\]()]/.test(text)) return null;
  return { start: at, end: cursor, text };
}

// A text field with `@` autocomplete. Choosing a Node inserts a mention token; choosing
// "Create Stub" first makes a title-only Node and mentions it.
export function MentionEditor({
  label,
  ariaLabel,
  value,
  onChange,
  worldPath,
  multiline = false,
  excludeId,
  hint,
}: {
  label: string;
  // The field's accessible name when it is not the label's text (a secret's field is named "Secret 1").
  ariaLabel?: string;
  // A vocabulary hint for the field, shown as a trigger beside the label (kept out of the label so its name stays the plain text).
  hint?: VocabTerm;
  value: string;
  onChange: (value: string) => void;
  worldPath: string;
  multiline?: boolean;
  // The Node being edited: it is never offered, since a self-mention creates no Edge.
  excludeId?: number;
}) {
  const [query, setQuery] = useState<Query | null>(null);
  const [hits, setHits] = useState<SearchHitData[]>([]);
  const { revision, mutate } = useWorldRevision();
  const [error, setError] = useState("");

  const queryText = query?.text ?? null;
  useEffect(() => {
    if (queryText === null || queryText.trim() === "") {
      setHits([]);
      return;
    }
    let live = true;
    invoke<SearchHitData[]>("search_nodes", { worldPath, query: queryText, labelId: null })
      .then((found) => live && setHits(found))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [queryText, worldPath, revision]);

  function handleChange(e: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) {
    const next = e.target.value;
    onChange(next);
    setQuery(openQuery(next, e.target.selectionStart ?? next.length));
  }

  function insert(token: string) {
    if (!query) return;
    onChange(value.slice(0, query.start) + token + value.slice(query.end));
    setQuery(null);
    setHits([]);
  }

  async function createStub() {
    if (!query) return;
    try {
      const node = await mutate<NodeData>("create_node", { title: query.text.trim() });
      insert(mentionToken(node.id, node.title));
    } catch (e) {
      setError(String(e));
    }
  }

  const shown = hits.filter((h) => h.id !== excludeId);
  const typed = query?.text.trim() ?? "";
  const exactMatch = shown.some((h) => h.title.toLowerCase() === typed.toLowerCase());

  return (
    <div>
      <label>
        {label}
        {multiline ? (
          <textarea aria-label={ariaLabel} value={value} onChange={handleChange} />
        ) : (
          <input aria-label={ariaLabel} value={value} onChange={handleChange} />
        )}
      </label>
      {hint && <VocabHint term={hint} className="field-hint">?</VocabHint>}
      {query && (
        // Keep focus in the field so the click lands before the list closes.
        <ul className="suggestions" role="listbox" aria-label="Mention suggestions" onMouseDown={(e) => e.preventDefault()}>
          {shown.map((h) => (
            <li key={h.id}>
              <button type="button" onClick={() => insert(mentionToken(h.id, h.title))}>
                {h.title}
              </button>
              {h.labels.map((l) => (
                <span key={l.id}> [{l.name}]</span>
              ))}
              {h.hook && <span> {h.hook}</span>}
            </li>
          ))}
          {typed !== "" && !exactMatch && (
            <li>
              <button type="button" onClick={() => void createStub()}>
                Create Stub "{typed}"
              </button>
            </li>
          )}
        </ul>
      )}
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
