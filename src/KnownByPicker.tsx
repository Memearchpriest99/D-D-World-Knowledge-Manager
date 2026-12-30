import { useEffect, useRef, useState, type CSSProperties } from "react";
import {
  findNodeName,
  knownBySummary,
  knowsName,
  pickerChoices,
  toggleAudience,
  type AudienceNode,
} from "./audiences";

// How close to the screen a waiting list is filled in: about two window heights, so scrolling and Tab meet it filled.
const NEAR_SCREEN = "2000px";

// The "Known by" picker for one Edge (ADR 0028) or one DM Secret (ADR 0034): `subject` names which, such as "edge 7".
// Each Node is a native checkbox, so Tab and Space work from the keyboard with no extra handling. Several Nodes may be
// chosen. `summary` words the line under the picker for the chosen Nodes (Edges say "known to everyone" for none).
// Saving is the caller's job: onSave receives the whole new list and returns whether the engine accepted it.
// With `waits`, the checkboxes are left out until the picker comes near the screen, and their room is kept. A card with
// hundreds of Edges otherwise puts 50 checkboxes per Edge in the page at once (30,000 for a Node with 599 Edges).
export function KnownByPicker({
  subject,
  nodes,
  audiences,
  onSave,
  summary = knownBySummary,
  waits = false,
}: {
  subject: string;
  nodes: AudienceNode[];
  audiences: AudienceNode[];
  onSave: (audienceIds: number[]) => Promise<boolean>;
  summary?: (audiences: AudienceNode[]) => string;
  waits?: boolean;
}) {
  const [query, setQuery] = useState("");
  const selected = audiences.map((a) => a.id);
  const choices = pickerChoices(nodes, selected, query);
  const list = useRef<HTMLUListElement>(null);
  // Once filled in, a list stays, also when its row moves down past the first ones.
  const [reached, setReached] = useState(!waits);
  const waiting = waits && !reached;

  useEffect(() => {
    if (!waiting || !list.current) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) setReached(true);
      },
      // The card scrolls inside its own pane, which scrollMargin covers; rootMargin covers the stacked narrow layout.
      { rootMargin: NEAR_SCREEN, scrollMargin: NEAR_SCREEN },
    );
    observer.observe(list.current);
    return () => observer.disconnect();
  }, [waiting]);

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
      <ul
        ref={list}
        className={waiting ? "known-by-waiting" : undefined}
        style={waiting ? ({ "--choices": choices.length } as CSSProperties) : undefined}
      >
        {(waiting ? [] : choices).map((node) => (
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
