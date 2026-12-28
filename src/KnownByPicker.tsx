import { useState } from "react";
import {
  findNodeName,
  knownBySummary,
  knowsName,
  pickerChoices,
  toggleAudience,
  type AudienceNode,
} from "./audiences";

// The "Known by" picker for one Edge (ADR 0028) or one DM Secret (ADR 0034): `subject` names which, such as "edge 7".
// Each Node is a native checkbox, so Tab and Space work from the keyboard with no extra handling. Several Nodes may be
// chosen. `summary` words the line under the picker for the chosen Nodes (Edges say "known to everyone" for none).
// Saving is the caller's job: onSave receives the whole new list and returns whether the engine accepted it.
export function KnownByPicker({
  subject,
  nodes,
  audiences,
  onSave,
  summary = knownBySummary,
}: {
  subject: string;
  nodes: AudienceNode[];
  audiences: AudienceNode[];
  onSave: (audienceIds: number[]) => Promise<boolean>;
  summary?: (audiences: AudienceNode[]) => string;
}) {
  const [query, setQuery] = useState("");
  const selected = audiences.map((a) => a.id);
  const choices = pickerChoices(nodes, selected, query);

  return (
    <fieldset className="known-by">
      <legend>Known by</legend>
      <p className="known-by-summary">{summary(audiences)}</p>
      <label>
        Find a Node for Known by
        <input
          type="search"
          aria-label={findNodeName(subject)}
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
                aria-label={knowsName(node.title, subject)}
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
