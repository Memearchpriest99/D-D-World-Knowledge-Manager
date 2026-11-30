import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { NodeData } from "./Nodes";

// Suggestions only; the Predicate can be any text the DM types.
const PREDICATE_SUGGESTIONS = ["located in", "part of", "member of", "rules", "is related to", "knows"];

// Inline Tab child creation: a title and a Predicate typed on the spot, no form page.
// The engine creates the child Node and its Edge together; this component only sends them.
export function ChildCreator({
  parent,
  worldPath,
  onCreated,
  onCancel,
}: {
  parent: NodeData;
  worldPath: string;
  onCreated: (child: NodeData) => Promise<void>;
  onCancel: () => void;
}) {
  const [title, setTitle] = useState("");
  const [predicate, setPredicate] = useState("");
  const [containment, setContainment] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const titleRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    titleRef.current?.focus();
  }, []);

  async function submit() {
    setBusy(true);
    try {
      const created = await invoke<{ node: NodeData }>("create_child_node", {
        worldPath,
        parentId: parent.id,
        title,
        predicate,
        containment,
      });
      setError("");
      await onCreated(created.node);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form
      className="child-creator"
      aria-label={`New child of ${parent.title}`}
      onSubmit={(e) => {
        e.preventDefault();
        if (title.trim() !== "" && predicate.trim() !== "") void submit();
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") onCancel();
      }}
    >
      <p>New child of &quot;{parent.title}&quot;. Tab moves between fields; Enter creates; Esc cancels.</p>
      <label>
        Title{" "}
        <input ref={titleRef} value={title} onChange={(e) => setTitle(e.target.value)} />
      </label>{" "}
      <label>
        Predicate{" "}
        <input
          list="predicate-suggestions"
          value={predicate}
          onChange={(e) => setPredicate(e.target.value)}
        />
      </label>
      <datalist id="predicate-suggestions">
        {PREDICATE_SUGGESTIONS.map((p) => (
          <option key={p} value={p} />
        ))}
      </datalist>{" "}
      <label>
        <input type="checkbox" checked={containment} onChange={(e) => setContainment(e.target.checked)} />{" "}
        Containment (hierarchy)
      </label>{" "}
      <button type="submit" disabled={busy || title.trim() === "" || predicate.trim() === ""}>
        Create Child
      </button>{" "}
      <button type="button" onClick={onCancel}>
        Cancel
      </button>
      {error && <p role="alert">{error}</p>}
    </form>
  );
}
