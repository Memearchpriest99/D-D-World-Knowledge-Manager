import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { logUi } from "./diagnostics";
import { useWorldRevision } from "./WorldRevision";
import { withoutSaved, type ConversationSummary } from "./assistant";
import { createdNodesLine, type OnboardingSummaryRecord } from "./onboarding";

interface SavedOnboardingSummary {
  summary: ConversationSummary;
  record: OnboardingSummaryRecord;
}

// The World's onboarding summaries (ADR 0023): kept in place of the onboarding chat, listed to read or delete.
// Deleting is final (not undoable) and also removes the summary from the automatic copies. Shown only when
// the World has one. `refresh` moves when onboarding ends, so a just-saved summary is listed.
export function OnboardingSummaries({ worldPath, refresh }: { worldPath: string; refresh: number }) {
  const { revision } = useWorldRevision();
  const [saved, setSaved] = useState<ConversationSummary[]>([]);
  const [open, setOpen] = useState<SavedOnboardingSummary | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    let current = true;
    invoke<ConversationSummary[]>("list_onboarding_summaries", { worldPath })
      .then((list) => {
        if (current) setSaved(list);
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, revision, refresh]);

  async function read(id: string) {
    setError("");
    setConfirmDelete(null);
    if (open?.summary.id === id) {
      setOpen(null);
      return;
    }
    try {
      const opened = await invoke<SavedOnboardingSummary>("load_onboarding_summary", { worldPath, id });
      logUi("onboarding-summaries.open", { nodes: opened.record.nodes.length });
      setOpen(opened);
    } catch (e) {
      setError(String(e));
    }
  }

  async function remove(id: string) {
    setError("");
    logUi("onboarding-summaries.delete", { open: open?.summary.id === id });
    try {
      await invoke("delete_onboarding_summary", { worldPath, id });
    } catch (e) {
      setError(String(e));
    }
    setConfirmDelete(null);
    setSaved((list) => withoutSaved(list, id));
    if (open?.summary.id === id) setOpen(null);
    // A failed delete may have removed it from the World but not from a Checkpoint: show what is saved now.
    await invoke<ConversationSummary[]>("list_onboarding_summaries", { worldPath })
      .then(setSaved)
      .catch(() => undefined);
  }

  if (saved.length === 0 && !error) return null;
  return (
    <section className="onboarding-summaries" aria-label="Onboarding summaries">
      <h2>Onboarding summaries</h2>
      <ul>
        {saved.map((s) => (
          <li key={s.id}>
            <button type="button" className="saved-open" aria-expanded={open?.summary.id === s.id} onClick={() => void read(s.id)}>
              {s.title}
            </button>{" "}
            <span className="muted">{new Date(s.createdMs).toLocaleDateString()}</span>{" "}
            {confirmDelete === s.id ? (
              <span role="group" aria-label="Confirm delete">
                This deletes it for good, from the World and its automatic copies. It cannot be undone.{" "}
                <button type="button" className="danger" onClick={() => void remove(s.id)}>
                  Delete for good
                </button>{" "}
                <button type="button" onClick={() => setConfirmDelete(null)}>
                  Keep
                </button>
              </span>
            ) : (
              <button type="button" aria-label={`Delete ${s.title}`} onClick={() => setConfirmDelete(s.id)}>
                Delete
              </button>
            )}
            {open?.summary.id === s.id && (
              <div className="onboarding-summary-text" aria-label="Onboarding summary">
                <p>{open.record.text}</p>
                <p className="muted">{createdNodesLine(open.record.nodes)}</p>
              </div>
            )}
          </li>
        ))}
      </ul>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
