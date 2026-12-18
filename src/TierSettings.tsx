import { useCallback, useEffect, useRef, useState } from "react";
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
import { VocabHint } from "./VocabHint";

// The Tiers section of the settings dialog (ticket 21 content): the Tier order and the Label each Tier holds, with a
// select per Label. The dialog mounts it only while open, so it reads the Tiers and Labels then. Every change goes
// through mutate, so tree mode and the other views refresh by revision.
export function TierSettings({ worldPath }: { worldPath: string }) {
  const { revision, mutate } = useWorldRevision();
  const [grouping, setGrouping] = useState<TierGrouping | null>(null);
  const [busyLabelId, setBusyLabelId] = useState<number | null>(null);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  // The select of each Label, and the Label whose select keeps focus across a move. A move unmounts the select and
  // mounts it again under the other Tier's list, so focus is put back on the new select once it is enabled.
  const selects = useRef(new Map<number, HTMLSelectElement>());
  const focusAfterMove = useRef<number | null>(null);

  const readGrouping = useCallback(
    () =>
      Promise.all([
        invoke<TierInput[]>("list_tiers", { worldPath }),
        invoke<LabelRef[]>("list_labels", { worldPath }),
      ]).then(([tiers, labels]) => groupLabelsByTier(tiers, labels)),
    [worldPath],
  );

  // Reads the Tiers and Labels again after any World change.
  useEffect(() => {
    let live = true;
    readGrouping()
      .then((next) => {
        if (live) setGrouping(next);
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [revision, readGrouping]);

  // After a keyboard move, puts focus back on the moved Label's select once it is enabled on the new Tier. Focus is
  // only restored when the page lost it (the body): a user who moved focus elsewhere while the move was saving keeps it.
  useEffect(() => {
    const id = focusAfterMove.current;
    const select = id === null ? undefined : selects.current.get(id);
    // A request for a Label that is not listed any more is stale: drop it. A select still busy is mid-save, so the
    // request waits for it; dropping it there would lose the focus when the move's own read lands first.
    if (!select) {
      focusAfterMove.current = null;
      return;
    }
    if (select.disabled) return;
    // The user moved focus elsewhere during the save: the request is stale and must not steal focus later.
    if (document.activeElement && document.activeElement !== document.body) {
      focusAfterMove.current = null;
      return;
    }
    select.focus();
    focusAfterMove.current = null;
  }, [grouping, busyLabelId]);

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
      focusAfterMove.current = label.id;
      // The select stays busy until the Tiers read after the write has landed. Enabling it on the write alone shows the old
      // Tier until the list reloads, and a key pressed in that gap acts on the old Tier.
      setGrouping(await readGrouping());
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
          ref={(el) => {
            if (el) selects.current.set(label.id, el);
            else selects.current.delete(label.id);
          }}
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
    <>
      <p className="muted"><VocabHint term="Tier">Tiers</VocabHint> run from the top band down. A Label sits in at most one Tier.</p>
      {grouping?.tiers.map((tier) => (
        <section key={tier.id} aria-labelledby={`tier-${tier.id}`}>
          <h4 id={`tier-${tier.id}`}>
            <span className="tier-swatch" data-slot={tier.colourSlot} aria-hidden="true" /> {tier.name}
          </h4>
          {tier.labels.length === 0 ? (
            <p className="muted">No Labels in this Tier.</p>
          ) : (
            <ul className="tier-labels">{labelRows(tier.labels, tier.id)}</ul>
          )}
        </section>
      ))}
      {grouping && (
        <section aria-labelledby="tier-unassigned">
          <h4 id="tier-unassigned">Labels in no Tier</h4>
          {grouping.unassigned.length === 0 ? (
            <p className="muted">Every Label is in a Tier.</p>
          ) : (
            <ul className="tier-labels">{labelRows(grouping.unassigned, null)}</ul>
          )}
        </section>
      )}
      <p role="status">{status}</p>
      {error && <p role="alert">{error}</p>}
    </>
  );
}
