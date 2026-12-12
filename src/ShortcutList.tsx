// Core keyboard actions. Shown in the settings dialog (ticket 02) and opened from the Shortcuts entry or Ctrl+/.
const SHORTCUTS: [string, string][] = [
  ["Tab", "Create a child Node of the selected Node (Containment on by default)"],
  ["Ctrl+N", "New Node: focus the title field"],
  ["Ctrl+F", "Focus the Node search field (by title, or by meaning with the mode switch)"],
  ["Enter", "Open the selected Node's index card (when nothing is focused)"],
  ["Delete", "Delete the selected Node: opens its card and focuses Delete; confirmation is still required"],
  ["Esc", "Cancel a child Node being typed"],
  ["Ctrl+Z", "Undo the last change (outside text fields; inside a field it is the usual text undo)"],
  ["Ctrl+Y", "Redo (also Ctrl+Shift+Z)"],
  ["Ctrl+/", "Open this list"],
];

export function ShortcutList() {
  return (
    <dl className="shortcut-list">
      {SHORTCUTS.map(([key, what]) => (
        <div key={key}>
          <dt>
            <kbd>{key}</kbd>
          </dt>
          <dd>{what}</dd>
        </div>
      ))}
    </dl>
  );
}
