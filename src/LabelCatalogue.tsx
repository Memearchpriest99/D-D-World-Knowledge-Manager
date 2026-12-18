import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useWorldRevision } from "./WorldRevision";
import { useLabelHighlight } from "./LabelHighlight";
import { blockedFromRefusal, filterForRefusal, refusalText } from "./labelBlock";
import type { LabelData } from "./Nodes";
import type { LabelFilterRequest } from "./settingsSections";
import { leftOutWarning, type WorldRulesStatus } from "./worldRules";

const BUILTIN_REASON = "Built-in Labels cannot be renamed or deleted.";

// The Label catalogue (the Labels section of the settings dialog): Rename and Delete for each Label. Built-in Labels show
// both disabled, with the reason. A refused delete shows the engine's message here and marks the blocking Nodes (see
// LabelHighlight). A refusal that blocks Nodes also points the Node list's Label filter at the Label, so the blocking Nodes
// are listed. A deleted Label clears the filter only when the filter was on it.
export function LabelCatalogue({
  worldPath,
  onFilterTo,
}: {
  worldPath: string;
  onFilterTo: (request: LabelFilterRequest) => void;
}) {
  const { mutate, revision } = useWorldRevision();
  const { report } = useLabelHighlight();
  const [labels, setLabels] = useState<LabelData[]>([]);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [draft, setDraft] = useState("");
  const [status, setStatus] = useState("");
  // The red alert. glow is true when the refusal marked Nodes, so a World revision change that clears the glow clears it too.
  const [alert, setAlert] = useState<{ text: string; glow: boolean } | null>(null);
  // The World Rules budget warning (ADR 0027): names the rules the pinned text leaves out. Null when all fit.
  const [rulesWarning, setRulesWarning] = useState<string | null>(null);

  // A World revision change clears the glow, so the alert that came with it goes too. Other messages stay.
  useEffect(() => {
    setAlert((current) => (current?.glow ? null : current));
  }, [revision]);

  async function save(label: LabelData) {
    try {
      const renamed = await mutate<LabelData>("rename_label", { id: label.id, name: draft });
      setEditingId(null);
      setAlert(null);
      setStatus(`Renamed to ${renamed.name}.`);
    } catch (e) {
      setStatus("");
      setAlert({ text: refusalText(e), glow: blockedFromRefusal(e) !== null });
    }
  }

  async function remove(label: LabelData) {
    try {
      await mutate("delete_label", { id: label.id });
      report({ type: "deleted" });
      setAlert(null);
      setStatus(`Deleted ${label.name}.`);
      onFilterTo({ labelId: null, ifLabelId: label.id });
    } catch (e) {
      report({ type: "refused", error: e });
      setStatus("");
      setAlert({ text: refusalText(e), glow: blockedFromRefusal(e) !== null });
      const filter = filterForRefusal(e, label.id);
      if (filter !== null) onFilterTo({ labelId: filter });
    }
  }

  // Reads the Labels when the section mounts, and again after any World change.
  useEffect(() => {
    let live = true;
    invoke<LabelData[]>("list_labels", { worldPath })
      .then((list) => {
        if (live) setLabels(list);
      })
      .catch((e) => {
        if (live) setAlert({ text: String(e), glow: false });
      });
    // The World Rules budget, read with the Labels: a rule edit or a tier change shows at once.
    invoke<WorldRulesStatus>("world_rules_status", { worldPath })
      .then((status) => {
        if (live) setRulesWarning(leftOutWarning(status));
      })
      .catch(() => {
        if (live) setRulesWarning(null);
      });
    return () => {
      live = false;
    };
  }, [worldPath, revision]);

  function dismiss() {
    report({ type: "dismissed" });
    setAlert(null);
  }

  return (
    <div className="label-catalogue">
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
      {rulesWarning && <p role="note">{rulesWarning}</p>}
      {status && <p role="status">{status}</p>}
      {alert && (
        <p role="alert">
          {alert.text} <button type="button" onClick={dismiss}>Dismiss</button>
        </p>
      )}
    </div>
  );
}
