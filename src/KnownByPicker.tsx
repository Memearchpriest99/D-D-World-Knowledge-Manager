import { useState } from "react";
import { knownBySummary, pickerChoices, toggleAudience, type AudienceNode } from "./audiences";

// The "Known by" picker for one Edge (ADR 0028). Each Node is a native checkbox, so Tab and Space work from the
// keyboard with no extra handling. Several Nodes may be chosen; none means the Edge is known to everyone.
// Saving is the caller's job: onSave receives the whole new list and returns whether the engine accepted it.
export function KnownByPicker({
  edgeId,
  nodes,
  audiences,
  onSave,
}: {
  edgeId: number;
  nodes: AudienceNode[];
  audiences: AudienceNode[];
  onSave: (audienceIds: number[]) => Promise<boolean>;
}) {
  const [query, setQuery] = useState("");
  const selected = audiences.map((a) => a.id);
  const choices = pickerChoices(nodes, selected, query);

  return (
    <fieldset className="known-by">
      <legend>Known by</legend>
      <p className="known-by-summary">{knownBySummary(audiences)}</p>
      <label>
        Find a Node for Known by
        <input
          type="search"
          aria-label={`Find a Node for Known by, edge ${edgeId}`}
          value={query}
          onChange={(ev) => setQuery(ev.target.value)}
        />
      </label>
      <ul>
        {choices.map((node) => (
          <li key={node.id}>
            <label>
              <input
                type="checkbox"
                aria-label={`${node.title} knows edge ${edgeId}`}
                checked={selected.includes(node.id)}
                onChange={() => void onSave(toggleAudience(selected, node.id))}
              />{" "}
              {node.title}
            </label>
          </li>
        ))}
      </ul>
    </fieldset>
  );
}
