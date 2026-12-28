import { useState } from "react";
import { KnownByPicker } from "./KnownByPicker";
import { useWorldRevision } from "./WorldRevision";
import type { AudienceNode } from "./audiences";
import { SECRET_NODE_NOTE } from "./secretNodes";
import { secretKnownBySummary } from "./secrets";

// The Known by section of a secret Node (ADR 0034): who knows the Node itself. Only the Node's own list is edited here;
// an empty list means nobody. Shown only while the Node carries the Secret Label, and not during View as.
export function SecretNode({
  nodeId,
  knowers,
  candidates,
}: {
  nodeId: number;
  knowers: AudienceNode[];
  // Every Node, the card's own included, since a Node may know itself.
  candidates: AudienceNode[];
}) {
  const { mutate } = useWorldRevision();
  const [error, setError] = useState("");

  async function save(ids: number[]): Promise<boolean> {
    try {
      await mutate("set_node_knowers", { id: nodeId, knowerIds: ids });
      setError("");
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  }

  return (
    <section role="region" aria-label="Who knows this Node" className="secret-node">
      <p>{SECRET_NODE_NOTE}</p>
      <KnownByPicker
        subject="this Node"
        nodes={candidates}
        audiences={knowers}
        summary={secretKnownBySummary}
        onSave={save}
      />
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
