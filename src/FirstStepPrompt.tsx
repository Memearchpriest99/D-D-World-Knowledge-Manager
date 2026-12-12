// The first step in a blank World (ticket 06): the list and the canvas both offer it, and it focuses the New Node field.
// Plain secondary button: New Node stays the only primary action in the sidebar.
export function focusNewNode() {
  document.getElementById("new-node-title")?.focus();
}

export function FirstStepPrompt({ onCreate, overlay = false }: { onCreate: () => void; overlay?: boolean }) {
  return (
    <div className={overlay ? "first-step first-step-overlay" : "first-step"}>
      <p>This World has no Nodes yet.</p>
      <button type="button" onClick={onCreate}>
        Create your first Node
      </button>
    </div>
  );
}
