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

// The text fields of a Node card that autosave.
export type TextField = "title" | "hook" | "traits" | "secrets";

export interface CardText {
  title: string;
  hook: string;
  // One trait per line, as the text area shows them.
  traits: string;
  secrets: string;
}

// Autosaves of one text field share this key, so typing then pausing is one undo step.
export function textGroupKey(nodeId: number, field: TextField): string {
  return `node:${nodeId}:${field}`;
}

// The group key for an autosave: the one field that changed since the last save. Several changed
// fields (or none) give no key, so each save is its own step.
export function autosaveGroup(nodeId: number, saved: CardText, next: CardText): string | undefined {
  const fields: TextField[] = ["title", "hook", "traits", "secrets"];
  const changed = fields.filter((f) => saved[f] !== next[f]);
  return changed.length === 1 ? textGroupKey(nodeId, changed[0]) : undefined;
}

// After a reload the selected Node may be gone (its creation was undone, or it was deleted).
// A selection that no longer exists is cleared rather than left pointing at nothing.
export function selectionAfterReload(selectedId: number | null, existingIds: number[]): number | null {
  if (selectedId === null) return null;
  return existingIds.includes(selectedId) ? selectedId : null;
}
