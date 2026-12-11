import { useState } from "react";
import { useWorldRevision } from "./WorldRevision";
import { useLabelHighlight } from "./LabelHighlight";
import { refusalText } from "./labelBlock";
import type { LabelData } from "./Nodes";

const BUILTIN_REASON = "Built-in Labels cannot be renamed or deleted.";

// The Label catalogue: Rename and Delete for each Label. Built-in Labels show both disabled, with the reason.
// A refused delete shows the engine's message here and marks the blocking Nodes (see LabelHighlight).
export function LabelCatalogue({
  labels,
  onDeleted,
}: {
  labels: LabelData[];
  onDeleted: (labelId: number) => void;
}) {
  const { mutate } = useWorldRevision();
  const { report } = useLabelHighlight();
  const [editingId, setEditingId] = useState<number | null>(null);
  const [draft, setDraft] = useState("");
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");

  async function save(label: LabelData) {
    try {
      const renamed = await mutate<LabelData>("rename_label", { id: label.id, name: draft });
      setEditingId(null);
      setError("");
      setStatus(`Renamed to ${renamed.name}.`);
    } catch (e) {
      setStatus("");
      setError(refusalText(e));
    }
  }

  async function remove(label: LabelData) {
    try {
      await mutate("delete_label", { id: label.id });
      report({ type: "deleted" });
      setError("");
      setStatus(`Deleted ${label.name}.`);
      onDeleted(label.id);
    } catch (e) {
      report({ type: "refused", error: e });
      setStatus("");
      setError(refusalText(e));
    }
  }

  function dismiss() {
    report({ type: "dismissed" });
    setError("");
  }

  return (
    <details className="label-catalogue">
      <summary>Labels</summary>
      <ul className="label-catalogue-list">
        {labels.map((label) => (
          <li key={label.id} className="label-catalogue-row">
            {editingId === label.id ? (
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  void save(label);
                }}
              >
                <input
                  aria-label={`New name for ${label.name}`}
                  value={draft}
                  onChange={(e) => setDraft(e.target.value)}
                />
                <button type="submit">Save Name</button>
                <button type="button" onClick={() => setEditingId(null)}>
                  Cancel
                </button>
              </form>
            ) : (
              <>
                <span className="chip">{label.name}</span>
                <button
                  type="button"
                  aria-label={`Rename ${label.name}`}
                  disabled={label.builtin}
                  title={label.builtin ? BUILTIN_REASON : undefined}
                  onClick={() => {
                    setDraft(label.name);
                    setEditingId(label.id);
                  }}
                >
                  Rename
                </button>
                <button
                  type="button"
                  aria-label={`Delete ${label.name}`}
                  disabled={label.builtin}
                  title={label.builtin ? BUILTIN_REASON : undefined}
                  onClick={() => void remove(label)}
                >
                  Delete
                </button>
                {label.builtin && <span className="muted">{BUILTIN_REASON}</span>}
              </>
            )}
          </li>
        ))}
      </ul>
      {status && <p role="status">{status}</p>}
      {error && (
        <p role="alert">
          {error} <button type="button" onClick={dismiss}>Dismiss</button>
        </p>
      )}
    </details>
  );
}
