import { useEffect, useRef, useState } from "react";
import type { NodeData } from "./Nodes";
import { DEFAULT_CHILD_PREDICATE, predicateSuggestions } from "./containment";
import { useWorldRevision } from "./WorldRevision";
import { VocabHint } from "./VocabHint";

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
  onCreated: (child: NodeData) => void;
  onCancel: () => void;
}) {
  const { mutate } = useWorldRevision();
  const [title, setTitle] = useState("");
  const [predicate, setPredicate] = useState(DEFAULT_CHILD_PREDICATE);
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
      const created = await mutate<{ node: NodeData }>("create_child_node", {
        parentId: parent.id,
        title,
        predicate,
        containment,
      });
      setError("");
      onCreated(created.node);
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
      <p>New child of &quot;{parent.title}&quot;. The selected Node is the container. Tab moves between fields; Enter creates; Esc cancels.</p>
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
        {predicateSuggestions().map((p) => (
          <option key={p} value={p} />
        ))}
      </datalist>{" "}
      <label>
        <input type="checkbox" checked={containment} onChange={(e) => setContainment(e.target.checked)} />{" "}
        <VocabHint term="Containment">Containment</VocabHint> (hierarchy)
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
