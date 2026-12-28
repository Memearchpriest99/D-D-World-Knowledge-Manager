import { isBlank, type SecretRow } from "./secrets.ts";

// Pure rules for undo and redo (ticket 27). Kept free of the DOM and React so the node test runner
// can load them; the components pass in what they see (focus, text, selection) and act on the answer.

// Elements that keep their own text undo. Ctrl+Z and Ctrl+Y inside them are left to the browser.
export const EDITABLE_SELECTOR = "input, textarea, select, [contenteditable]:not([contenteditable='false'])";

export interface ShortcutEvent {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  // Focus is in a text field, select or other editable element.
  editing: boolean;
}

export type UndoAction = "undo" | "redo";

// Ctrl+Z undoes, Ctrl+Y and Ctrl+Shift+Z redo (Cmd on macOS). Nothing happens inside an editable element.
export function undoShortcut(e: ShortcutEvent): UndoAction | null {
  if (e.editing || e.altKey || !(e.ctrlKey || e.metaKey)) return null;
  const key = e.key.toLowerCase();
  if (key === "z") return e.shiftKey ? "redo" : "undo";
  if (key === "y" && !e.shiftKey) return "redo";
  return null;
}

// The button text: the wording of the next step when there is one, otherwise the bare verb.
export function undoButtonText(verb: "Undo" | "Redo", label: string | null): string {
  return label === null || label.trim() === "" ? verb : `${verb}: ${label}`;
}

// The text fields of a Node card that autosave. Secrets are the rows of the DM Secrets list and group by row.
export type TextField = "title" | "hook" | "traits";

export interface CardText {
  title: string;
  hook: string;
  // One trait per line, as the text area shows them.
  traits: string;
  secrets: SecretRow[];
}

// Autosaves of one text field share this key, so typing then pausing is one undo step.
export function textGroupKey(nodeId: number, field: TextField): string {
  return `node:${nodeId}:${field}`;
}

// Typing in one secret shares a key per row. A new row has its key before the save gives it an id, so the key is the row's.
export function secretGroupKey(nodeId: number, rowKey: string): string {
  return `node:${nodeId}:secret:${rowKey}`;
}

// One change to the secrets between two saves. `textOnly` is a change of text alone, which typing makes.
interface SecretChange {
  key: string;
  textOnly: boolean;
}

// The knowers of a row as sorted ids, so the same Nodes compare equal in any order.
function knowerIds(row: SecretRow): string {
  return row.knowers
    .map((k) => k.id)
    .sort((a, b) => a - b)
    .join(",");
}

// The changes between two lists of secret rows, by row key. A blank row is not a secret, so a blank new row, and a
// row whose id a save gave it, are not changes.
function secretChanges(before: SecretRow[], after: SecretRow[]): SecretChange[] {
  const keys = [...new Set([...after, ...before].map((r) => r.key))];
  const changes: SecretChange[] = [];
  for (const key of keys) {
    const b = before.find((r) => r.key === key);
    const a = after.find((r) => r.key === key);
    if (b && a) {
      const textChanged = b.text !== a.text;
      const knowersChanged = knowerIds(b) !== knowerIds(a);
      if (!textChanged && !knowersChanged) continue;
      if (!knowersChanged && isBlank(b.text) && isBlank(a.text)) continue;
      changes.push({ key, textOnly: textChanged && !knowersChanged });
    } else if (a && !isBlank(a.text)) {
      changes.push({ key, textOnly: true });
    } else if (b && !isBlank(b.text)) {
      changes.push({ key, textOnly: false });
    }
  }
  return changes;
}

// The group key for an autosave: the one field that changed since the last save. Several changed
// fields (or none) give no key, so each save is its own step. A change of who knows a secret, or the removal
// of a secret, is a step of its own, as is a change of more than one secret.
export function autosaveGroup(nodeId: number, saved: CardText, next: CardText): string | undefined {
  const changed: (TextField | "secrets")[] = (["title", "hook", "traits"] as const).filter((f) => saved[f] !== next[f]);
  const changes = secretChanges(saved.secrets, next.secrets);
  if (changes.length > 0) changed.push("secrets");
  if (changed.length !== 1) return undefined;
  if (changed[0] !== "secrets") return textGroupKey(nodeId, changed[0]);
  return changes.length === 1 && changes[0].textOnly ? secretGroupKey(nodeId, changes[0].key) : undefined;
}

// After a reload the selected Node may be gone (its creation was undone, or it was deleted).
// A selection that no longer exists is cleared rather than left pointing at nothing.
export function selectionAfterReload(selectedId: number | null, existingIds: number[]): number | null {
  if (selectedId === null) return null;
  return existingIds.includes(selectedId) ? selectedId : null;
}
