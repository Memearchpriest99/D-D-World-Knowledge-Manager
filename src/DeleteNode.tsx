import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { NodeData } from "./Nodes";
import { useWorldRevision } from "./WorldRevision";
import { useLabelHighlight } from "./LabelHighlight";
import { soleAudienceRefusal, soleAudienceRows, soleAudienceText } from "./soleAudience";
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
  const { highlight, blocked, reportSoleAudience, soleAudience } = useLabelHighlight();
  const [edgeCount, setEdgeCount] = useState<number | null>(null);
  // The Known by entries on secrets that deleting the Node removes with it.
  const [knownBy, setKnownBy] = useState(0);
  const [error, setError] = useState("");

  async function askFirst() {
    try {
      setError("");
      const [edges, entries] = await Promise.all([
        invoke<number>("node_deletion_impact", { worldPath, id: node.id }),
        invoke<number>("node_known_by_count", { worldPath, id: node.id }),
      ]);
      setEdgeCount(edges);
      setKnownBy(entries);
    } catch (e) {
      setError(String(e));
    }
  }

  async function confirm() {
    try {
      await mutate<number>("delete_node", { id: node.id });
      setEdgeCount(null);
      reportSoleAudience(null);
      await onDeleted();
    } catch (e) {
      // A sole-Audience refusal names the Edges it would leave unknown; they are marked in the Edge list.
      const refusal = soleAudienceRefusal(e);
      reportSoleAudience(refusal);
      setError(soleAudienceText(e));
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
        {knownByLossText(knownBy) ? ` ${knownByLossText(knownBy)}` : ""} This cannot be undone.
      </p>
      {soleAudience && soleAudienceRows(soleAudience).length > 0 && (
        <ul aria-label="Edges that would lose their only Audience">
          {soleAudienceRows(soleAudience).map((row) => (
            <li key={row.key}>{row.text}</li>
          ))}
        </ul>
      )}
      <button type="button" className="danger" onClick={() => void confirm()}>
        Yes, Delete Node
      </button>{" "}
      <button
        type="button"
        onClick={() => {
          setEdgeCount(null);
          reportSoleAudience(null);
        }}
      >
        Cancel
      </button>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
