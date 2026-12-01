import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { flushThen } from "./flush";
import { useFlushRegistry } from "./FlushContext";
import {
  checkpointLabel,
  checkpointWhen,
  restoreChatsChoices,
  restoreConfirmText,
  type CheckpointEntry,
  type RestoreChats,
} from "./checkpointLabel";

export interface RestoredWorld {
  path: string;
  name: string;
  schema_version: number;
  upgrade_notes: string[];
}

// "Restore an earlier version" (ticket 30): a native modal dialog listing Checkpoints newest first.
// Choosing one asks for confirmation; restoring checkpoints the current state in the engine, then the
// App remounts the whole World (onRestored). Errors stay in the dialog and leave the World untouched.
export function RestoreDialog({
  worldPath,
  onClosed,
  onRestored,
}: {
  worldPath: string;
  onClosed: () => void;
  onRestored: (world: RestoredWorld, when: string) => void;
}) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const flushes = useFlushRegistry();
  const [entries, setEntries] = useState<CheckpointEntry[] | null>(null);
  const [chosen, setChosen] = useState<CheckpointEntry | null>(null);
  // What the restore does with the Lore Assistant's chats (ADR 0023); keeping them is the default.
  const [chats, setChats] = useState<RestoreChats>("keep_current");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    dialogRef.current?.showModal();
    let live = true;
    invoke<CheckpointEntry[]>("list_checkpoints", { worldPath })
      .then((found) => {
        if (live) setEntries(found);
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [worldPath]);

  const now = new Date();

  async function restore(entry: CheckpointEntry) {
    setBusy(true);
    setError("");
    try {
      const world = await flushThen(flushes, () =>
        invoke<RestoredWorld>("restore_checkpoint", { worldPath, id: entry.id, chats }),
      );
      onRestored(world, checkpointWhen(entry.taken_at, new Date()));
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  }

  return (
    <dialog
      ref={dialogRef}
      className="restore-dialog"
      aria-labelledby="restore-title"
      onClose={onClosed}
    >
      <h2 id="restore-title">Restore an earlier version</h2>
      {chosen === null ? (
        <>
          {entries === null && !error && <p>Loading…</p>}
          {entries !== null && entries.length === 0 && <p>There are no earlier versions yet.</p>}
          {entries !== null && entries.length > 0 && (
            <ul className="checkpoint-list">
              {entries.map((entry) => (
                <li key={entry.id}>
                  <button
                    type="button"
                    onClick={() => {
                      setChosen(entry);
                      setChats("keep_current");
                    }}
                  >
                    {checkpointLabel(entry, now)}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </>
      ) : (
        <div role="group" aria-label="Confirm restore">
          <p>{restoreConfirmText(checkpointWhen(chosen.taken_at, now))}</p>
          <fieldset className="restore-chats" disabled={busy}>
            <legend>Lore Assistant chats</legend>
            {restoreChatsChoices.map((choice) => (
              <label key={choice.value}>
                <input
                  type="radio"
                  name="restore-chats"
                  value={choice.value}
                  checked={chats === choice.value}
                  onChange={() => setChats(choice.value)}
                />
                <span>
                  {choice.label}
                  <small>{choice.detail}</small>
                </span>
              </label>
            ))}
          </fieldset>
          <button type="button" onClick={() => void restore(chosen)} disabled={busy}>
            Restore
          </button>{" "}
          <button type="button" onClick={() => setChosen(null)} disabled={busy}>
            Back
          </button>
        </div>
      )}
      {error && <p role="alert">{error}</p>}
      <p>
        <button type="button" onClick={() => dialogRef.current?.close()}>
          Close
        </button>
      </p>
    </dialog>
  );
}
