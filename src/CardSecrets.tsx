import { useState } from "react";
import { MentionEditor } from "./Mentions";
import { KnownByField } from "./KnownByPicker";
import type { AudienceNode } from "./audiences";
import { levelBadge, type KnownByContent } from "./knownBy";
import { REMOVE_SECRET_WARNING, removalNeedsWarning, type SecretRow } from "./secrets";

// The DM Secrets part of the index card (ADR 0034): each secret with its text, its Known by field and a remove control,
// and a control to add another. The rows and their saving belong to the card; this part only edits them through the
// callbacks. `candidates` is every Node, the card's own included, since a Node may know its own secret.
export function CardSecrets({
  worldPath,
  nodeId,
  rows,
  candidates,
  knownBy,
  onText,
  onKnownBy,
  onAdd,
  onRemove,
}: {
  worldPath: string;
  nodeId: number;
  rows: SecretRow[];
  candidates: AudienceNode[];
  // False during View as: no Known by list is drawn for an Audience (ADR 0034).
  knownBy: boolean;
  onText: (key: string, text: string) => void;
  // Saves one secret's Known by as its own step, and says whether the engine accepted it.
  onKnownBy: (key: string, content: KnownByContent) => Promise<boolean>;
  onAdd: () => void;
  onRemove: (key: string) => void;
}) {
  // The row whose removal waits for the DM's confirmation, when the removal needs a warning.
  const [confirming, setConfirming] = useState<string | null>(null);
  const pending = rows.find((r) => r.key === confirming) ?? null;

  function askRemove(row: SecretRow) {
    if (removalNeedsWarning(row)) setConfirming(row.key);
    else onRemove(row.key);
  }

  return (
    <details className="card-secrets">
      <summary>
        DM Secrets <span className="chip chip-secret">Hidden at the table</span>
      </summary>
      <ol className="secret-rows">
        {rows.map((row, index) => {
          const n = index + 1;
          return (
            <li key={row.key} className="secret-row">
              <MentionEditor
                label={`Secret ${n}`}
                ariaLabel={`Secret ${n}`}
                multiline
                value={row.text}
                onChange={(text) => onText(row.key, text)}
                worldPath={worldPath}
                excludeId={nodeId}
              />
              {knownBy && levelBadge(row.knownBy.level) !== null && (
                <span className="audience-badge">[{levelBadge(row.knownBy.level)}]</span>
              )}
              {knownBy && (
                <KnownByField
                  subject={`secret ${n}`}
                  nodes={candidates}
                  knownBy={row.knownBy}
                  onSave={(content) => onKnownBy(row.key, content)}
                />
              )}
              <button type="button" onClick={() => askRemove(row)}>
                Remove Secret {n}
              </button>
            </li>
          );
        })}
      </ol>
      {pending && (
        <div role="alertdialog" aria-label="Confirm secret removal">
          <p>Remove this secret? {REMOVE_SECRET_WARNING}</p>
          <button
            type="button"
            className="danger"
            onClick={() => {
              onRemove(pending.key);
              setConfirming(null);
            }}
          >
            Yes, Remove Secret
          </button>{" "}
          <button type="button" onClick={() => setConfirming(null)}>
            Cancel
          </button>
        </div>
      )}
      {knownBy && (
        <button type="button" onClick={onAdd}>
          Add Secret
        </button>
      )}
    </details>
  );
}
