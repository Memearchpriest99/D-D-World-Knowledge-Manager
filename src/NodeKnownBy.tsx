import { useState } from "react";
import { KnownByField } from "./KnownByPicker";
import { useWorldRevision } from "./WorldRevision";
import type { AudienceNode } from "./audiences";
import type { KnownBy, KnownByContent } from "./knownBy";

// The Known by section of a Node (ADR 0034, known-by ticket 06): who knows the Node itself, with the same field an Edge
// and a secret use. It is shown on every Node, Public ones too, and never during View as.
export function NodeKnownBy({
  nodeId,
  knownBy,
  candidates,
}: {
  nodeId: number;
  knownBy: KnownBy;
  // Every Node, the card's own included, since a Node may know itself.
  candidates: AudienceNode[];
}) {
  const { mutate } = useWorldRevision();
  const [error, setError] = useState("");

  async function save(content: KnownByContent): Promise<boolean> {
    try {
      await mutate("set_node_known_by", { id: nodeId, knownBy: content });
      setError("");
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  }

  return (
    <section role="region" aria-label="Who knows this Node" className="node-known-by">
      <KnownByField subject="this Node" nodes={candidates} knownBy={knownBy} onSave={save} />
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
