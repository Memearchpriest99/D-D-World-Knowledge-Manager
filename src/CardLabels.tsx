import { useEffect, useRef, useState } from "react";
import type { LabelData, NodeData } from "./Nodes";
import { CardSection } from "./CardSection";
import { useWorldRevision } from "./WorldRevision";
import {
  addableLabels,
  focusAfterRemove,
  labelIdsAfterAdd,
  labelIdsAfterRemove,
  unsortedLabelId,
  type RemoveFocus,
} from "./cardSections";

// The Labels section of an index card: the Node's Labels as removable chips, and an Add label popover that
// lists the other Labels and creates a new one. Each change is one write through the shared write path,
// so each is one undo step. Removing the last Label leaves the Node on Unsorted (the engine refuses an empty set).
export function CardLabels({
  node,
  labels,
  open,
  onToggle,
}: {
  node: NodeData;
  labels: LabelData[];
  open: boolean;
  onToggle: () => void;
}) {
  const { mutate } = useWorldRevision();
  const [adding, setAdding] = useState(false);
  const [newLabel, setNewLabel] = useState("");
  const [error, setError] = useState("");
  const onNode = node.labels.map((l) => l.id);
  const addable = addableLabels(labels, onNode);
  const addButton = useRef<HTMLButtonElement>(null);
  const chipList = useRef<HTMLUListElement>(null);
  // Where focus goes once a removal has shown on the card (the chip list re-renders after the write).
  const pendingFocus = useRef<RemoveFocus | null>(null);

  // A removal takes focus off the chip it removed, so focus moves to the chip that takes its place (or Add label).
  useEffect(() => {
    const target = pendingFocus.current;
    if (target === null) return;
    pendingFocus.current = null;
    if (target.kind === "add") {
      addButton.current?.focus();
    } else {
      chipList.current?.querySelectorAll<HTMLButtonElement>(".chip-remove")[target.index]?.focus();
    }
  }, [node.labels]);

  // Returns whether the write was saved.
  async function setLabelIds(ids: number[]): Promise<boolean> {
    try {
      await mutate("set_node_labels", { id: node.id, labelIds: ids });
      setError("");
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  }

  // Closes the popover and puts focus on its opener, so Escape, a pick and a create all leave the keyboard where it was.
  function closeAdding() {
    setAdding(false);
    addButton.current?.focus();
  }

  async function addLabel(id: number) {
    closeAdding();
    await setLabelIds(labelIdsAfterAdd(onNode, id));
  }

  async function removeLabel(id: number) {
    const index = onNode.indexOf(id);
    const next = labelIdsAfterRemove(onNode, id, unsortedLabelId(labels));
    // Removing Unsorted from a Node that has only Unsorted changes nothing, so it writes nothing (no empty undo step).
    const unchanged = next.length === onNode.length && next.every((x) => onNode.includes(x));
    if (unchanged) return;
    pendingFocus.current = focusAfterRemove(index, next.length);
    if (!(await setLabelIds(next))) pendingFocus.current = null;
  }

  // Creates the Label, then adds it: two writes, so two undo steps, as before.
  async function createAndAdd() {
    try {
      const created = await mutate<LabelData>("create_label", { name: newLabel });
      setNewLabel("");
      closeAdding();
      await setLabelIds(labelIdsAfterAdd(onNode, created.id));
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <CardSection id="labels" title="Labels" open={open} onToggle={onToggle}>
      <ul className="label-chips" aria-label="Labels on this Node" ref={chipList}>
        {node.labels.map((l) => (
          <li key={l.id} className="chip label-chip">
            <span>{l.name}</span>
            <button type="button" className="chip-remove" aria-label={`Remove ${l.name}`} onClick={() => void removeLabel(l.id)}>
              ×
            </button>
          </li>
        ))}
      </ul>
      <div className="label-add">
        <button
          type="button"
          ref={addButton}
          aria-expanded={adding}
          aria-controls="add-label-popover"
          onClick={() => setAdding((a) => !a)}
        >
          Add label
        </button>
        {adding && (
          <div
            id="add-label-popover"
            className="label-popover scroll-frame"
            onKeyDown={(e) => {
              if (e.key === "Escape") closeAdding();
            }}
          >
            {addable.length > 0 ? (
              <ul aria-label="Labels you can add">
                {addable.map((l) => (
                  <li key={l.id}>
                    <button type="button" onClick={() => void addLabel(l.id)}>
                      {l.name}
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="muted">Every Label is already on this Node.</p>
            )}
            <form
              onSubmit={(e) => {
                e.preventDefault();
                if (newLabel.trim() !== "") void createAndAdd();
              }}
            >
              <input
                aria-label="New Label name"
                value={newLabel}
                placeholder="New Label name"
                onChange={(e) => setNewLabel(e.target.value)}
              />
              <button type="submit" disabled={newLabel.trim() === ""}>
                Create Label
              </button>
            </form>
          </div>
        )}
      </div>
      {error && <p role="alert">{error}</p>}
    </CardSection>
  );
}
