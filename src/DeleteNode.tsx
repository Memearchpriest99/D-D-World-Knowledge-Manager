import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { NodeData } from "./Nodes";
import { useWorldRevision } from "./WorldRevision";
import { useLabelHighlight } from "./LabelHighlight";
import { soleKnowerText } from "./soleAudience";
import { knownByLossText } from "./secrets";

// Deleting a Node is two steps: the engine reports how many Edges would go with it,
// and nothing is deleted until the DM confirms that count.
export function DeleteNode({
  node,
  worldPath,
  onDeleted,
}: {
  node: NodeData;
  worldPath: string;
  onDeleted: () => Promise<void>;
}) {
  const { mutate } = useWorldRevision();
  const { highlight, blocked } = useLabelHighlight();
  const [edgeCount, setEdgeCount] = useState<number | null>(null);
  // The Known by entries on secrets that deleting the Node removes with it.
  const [knownBy, setKnownBy] = useState(0);
  // The facts that only this Node knows, which deleting it leaves known to nobody.
  const [leftToNobody, setLeftToNobody] = useState(0);
  const [error, setError] = useState("");

  async function askFirst() {
    try {
      setError("");
      const [edges, entries, sole] = await Promise.all([
        invoke<number>("node_deletion_impact", { worldPath, id: node.id }),
        invoke<number>("node_known_by_count", { worldPath, id: node.id }),
        invoke<number>("facts_left_to_nobody", { worldPath, id: node.id }),
      ]);
      setEdgeCount(edges);
      setKnownBy(entries);
      setLeftToNobody(sole);
    } catch (e) {
      setError(String(e));
    }
  }

  async function confirm() {
    try {
      await mutate<number>("delete_node", { id: node.id });
      setEdgeCount(null);
      await onDeleted();
    } catch (e) {
      setError(String(e));
    }
  }

  if (edgeCount === null) {
    return (
      <div>
        <button id="delete-node" type="button" className="danger" onClick={() => void askFirst()}>
          Delete Node
        </button>
        {error && <p role="alert">{error}</p>}
      </div>
    );
  }

  const edgeText =
    edgeCount === 0
      ? "It has no Edges."
      : `${edgeCount} Edge${edgeCount === 1 ? "" : "s"} will be removed with it.`;
  // A Node that is blocking a refused Label delete names that Label here, where the DM is deleting.
  const labelText =
    highlight && blocked.has(node.id)
      ? ` It is on ${highlight.labelName}, which cannot be deleted while Nodes use it.`
      : "";

  return (
    <div role="alertdialog" aria-label="Confirm Node deletion">
      <p>
        Delete &quot;{node.title}&quot;? {edgeText}
        {labelText}
        {knownByLossText(knownBy) ? ` ${knownByLossText(knownBy)}` : ""}
        {soleKnowerText(leftToNobody) ? ` ${soleKnowerText(leftToNobody)}` : ""}
      </p>
      <button type="button" className="danger" onClick={() => void confirm()}>
        Yes, Delete Node
      </button>{" "}
      <button
        type="button"
        onClick={() => setEdgeCount(null)}
      >
        Cancel
      </button>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
