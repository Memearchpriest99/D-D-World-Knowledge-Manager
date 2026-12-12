// Core keyboard actions, shown under the Nodes heading so they can be found.
const SHORTCUTS: [string, string][] = [
  ["Tab", "Create a child Node of the selected Node (Containment on by default)"],
  ["Ctrl+N", "New Node: focus the title field"],
  ["Ctrl+F", "Search Nodes by title"],
  ["Enter", "Open the selected Node's index card (when nothing is focused)"],
  ["Delete", "Delete the selected Node: opens its card and focuses Delete; confirmation is still required"],
  ["Esc", "Cancel a child Node being typed"],
  ["Ctrl+Z", "Undo the last change (outside text fields; inside a field it is the usual text undo)"],
  ["Ctrl+Y", "Redo (also Ctrl+Shift+Z)"],
];

export function ShortcutHint() {
  return (
    <details>
      <summary>Keyboard shortcuts (Tab adds a child Node)</summary>
      <dl>
        {SHORTCUTS.map(([key, what]) => (
          <div key={key}>
            <dt>
              <kbd>{key}</kbd>
            </dt>
            <dd>{what}</dd>
          </div>
        ))}
      </dl>
    </details>
  );
}
