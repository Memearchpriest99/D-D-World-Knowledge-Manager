import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useWorldRevision } from "./WorldRevision";
import {
  groupLabelsByTier,
  moveMessage,
  tierIdFor,
  type LabelRef,
  type TierGrouping,
  type TierInput,
} from "./tiers";

// The Tier settings panel (ticket 21): a native modal dialog opened from the sidebar. Escape and the
// Close button shut it, and focus goes back to the Tiers button. Every change goes through mutate, so
// tree mode and the other views refresh by revision.
export function TierSettings({ worldPath }: { worldPath: string }) {
  const { revision, mutate } = useWorldRevision();
  const dialogRef = useRef<HTMLDialogElement>(null);
  const openerRef = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [grouping, setGrouping] = useState<TierGrouping | null>(null);
  const [busyLabelId, setBusyLabelId] = useState<number | null>(null);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");

  // Reads the Tiers and Labels only while the panel is open; a write moves the revision and reloads them.
  useEffect(() => {
    if (!open) return;
    let live = true;
    Promise.all([
      invoke<TierInput[]>("list_tiers", { worldPath }),
      invoke<LabelRef[]>("list_labels", { worldPath }),
    ])
      .then(([tiers, labels]) => {
        if (live) setGrouping(groupLabelsByTier(tiers, labels));
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [open, revision, worldPath]);

  function show() {
    setError("");
    setStatus("");
    dialogRef.current?.showModal();
    setOpen(true);
  }

  // Moves a Label to a Tier, or out of its Tier when toTierId is null.
  async function moveLabel(label: LabelRef, toTierId: number | null) {
    if (!grouping) return;
    const fromTierId = tierIdFor(grouping, label.id);
    if (fromTierId === toTierId) return;
    const tierName = (id: number | null) => grouping.tiers.find((t) => t.id === id)?.name ?? null;
    setBusyLabelId(label.id);
    setError("");
    setStatus("");
    try {
      if (toTierId === null) {
        await mutate("unassign_label_from_tier", { labelId: label.id });
      } else {
        await mutate("assign_label_to_tier", { labelId: label.id, tierId: toTierId });
      }
      setStatus(moveMessage({ label: label.name, from: tierName(fromTierId), to: tierName(toTierId) }));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyLabelId(null);
    }
  }

  function labelRows(labels: LabelRef[], currentTierId: number | null) {
    return labels.map((label) => (
      <li key={label.id} className="tier-label-row">
        <span className="chip">{label.name}</span>
        <select
          aria-label={`Tier for ${label.name}`}
          value={currentTierId ?? ""}
          disabled={busyLabelId === label.id}
          onChange={(e) => void moveLabel(label, e.target.value === "" ? null : Number(e.target.value))}
        >
          <option value="">No Tier</option>
          {grouping?.tiers.map((t) => (
            <option key={t.id} value={t.id}>
              {t.name}
            </option>
          ))}
        </select>
      </li>
    ));
  }

  return (
    <div className="tier-entry">
      <button ref={openerRef} type="button" onClick={show}>
        Tiers
      </button>
      <dialog
        ref={dialogRef}
        className="tier-settings"
        aria-labelledby="tier-settings-title"
        onClose={() => {
          setOpen(false);
          openerRef.current?.focus();
        }}
      >
        <h2 id="tier-settings-title">Tiers</h2>
        <p className="muted">Tiers run from the top band down. A Label sits in at most one Tier.</p>
        {grouping?.tiers.map((tier) => (
          <section key={tier.id} aria-labelledby={`tier-${tier.id}`}>
            <h3 id={`tier-${tier.id}`}>
              <span className="tier-swatch" data-slot={tier.colourSlot} aria-hidden="true" /> {tier.name}
            </h3>
            {tier.labels.length === 0 ? (
              <p className="muted">No Labels in this Tier.</p>
            ) : (
              <ul className="tier-labels">{labelRows(tier.labels, tier.id)}</ul>
            )}
          </section>
        ))}
        {grouping && (
          <section aria-labelledby="tier-unassigned">
            <h3 id="tier-unassigned">Labels in no Tier</h3>
            {grouping.unassigned.length === 0 ? (
              <p className="muted">Every Label is in a Tier.</p>
            ) : (
              <ul className="tier-labels">{labelRows(grouping.unassigned, null)}</ul>
            )}
          </section>
        )}
        <p role="status">{status}</p>
        {error && <p role="alert">{error}</p>}
        <button type="button" onClick={() => dialogRef.current?.close()}>
          Close
        </button>
      </dialog>
    </div>
  );
}
