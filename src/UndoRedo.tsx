import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { EDITABLE_SELECTOR, undoButtonText, undoShortcut } from "./undo";
import { useWorldRevision } from "./WorldRevision";
import { flushThen } from "./flush";
import { useFlushRegistry } from "./FlushContext";

// What the engine says the next undo and redo would do (the wording names the step).
interface HistoryLabels {
  undo_label: string | null;
  redo_label: string | null;
}

// Undo and Redo for the open World. Both are writes, so they go through mutate and every view reloads.
// Ctrl+Z and Ctrl+Y act here too, but only outside text fields (see undo.ts).
export function UndoRedo({ worldPath }: { worldPath: string }) {
  const { revision, mutate } = useWorldRevision();
  const flushes = useFlushRegistry();
  const [labels, setLabels] = useState<HistoryLabels>({ undo_label: null, redo_label: null });
  const [error, setError] = useState("");

  // Any write moves the revision, so the wording is read again after each one. The read is cheap.
  useEffect(() => {
    let live = true;
    invoke<HistoryLabels>("history_labels", { worldPath })
      .then((found) => {
        if (live) setLabels(found);
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [worldPath, revision]);

  const run = useCallback(
    async (action: "undo" | "redo") => {
      try {
        // Pending card typing is saved first, so an autosave never lands after the undo or redo.
        await flushThen(flushes, () => mutate<HistoryLabels>(action));
        setError("");
      } catch (e) {
        setError(String(e));
      }
    },
    [mutate, flushes],
  );

  useEffect(() => {
    function onKey(ev: KeyboardEvent) {
      const el = ev.target instanceof Element ? ev.target : null;
      const action = undoShortcut({
        key: ev.key,
        ctrlKey: ev.ctrlKey,
        metaKey: ev.metaKey,
        shiftKey: ev.shiftKey,
        altKey: ev.altKey,
        editing: el?.closest(EDITABLE_SELECTOR) != null,
      });
      if (action === null) return;
      ev.preventDefault();
      void run(action);
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [run]);

  const undoText = undoButtonText("Undo", labels.undo_label);
  const redoText = undoButtonText("Redo", labels.redo_label);

  return (
    <div className="undo-controls" role="group" aria-label="Undo and redo">
      <button
        type="button"
        onClick={() => void run("undo")}
        disabled={labels.undo_label === null}
        aria-keyshortcuts="Control+Z"
        title="Undo (Ctrl+Z)"
      >
        <span aria-hidden="true">↶</span> {undoText}
      </button>
      <button
        type="button"
        onClick={() => void run("redo")}
        disabled={labels.redo_label === null}
        aria-keyshortcuts="Control+Y Control+Shift+Z"
        title="Redo (Ctrl+Y or Ctrl+Shift+Z)"
      >
        <span aria-hidden="true">↷</span> {redoText}
      </button>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
