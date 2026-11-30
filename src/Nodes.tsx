import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Edges } from "./Edges";

export interface NodeData {
  id: number;
  title: string;
  hook: string;
  traits: string[];
  secrets: string;
  stub: boolean;
  over_trait_nudge: boolean;
}

// Shown beside the hook field so the 200-character limit is visible before saving.
const HOOK_LIMIT = 200;

// The Node list and index card editor. All rules (limits, Stub detection, trait
// nudge) come back from the World Engine; the UI only displays them.
export function Nodes({ worldPath }: { worldPath: string }) {
  const [nodes, setNodes] = useState<NodeData[]>([]);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [newTitle, setNewTitle] = useState("");
  const [error, setError] = useState("");

  async function refresh() {
    setNodes(await invoke<NodeData[]>("list_nodes", { worldPath }));
  }

  useEffect(() => {
    refresh().catch((e) => setError(String(e)));
  }, [worldPath]);

  async function createNode() {
    try {
      const node = await invoke<NodeData>("create_node", { worldPath, title: newTitle });
      setNewTitle("");
      setError("");
      await refresh();
      setSelectedId(node.id);
    } catch (e) {
      setError(String(e));
    }
  }

  const selected = nodes.find((n) => n.id === selectedId) ?? null;

  return (
    <section>
      <h2>Nodes</h2>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (newTitle.trim() !== "") void createNode();
        }}
      >
        <input
          value={newTitle}
          placeholder="New Node title"
          onChange={(e) => setNewTitle(e.target.value)}
        />
        <button type="submit" disabled={newTitle.trim() === ""}>
          Create Node
        </button>
      </form>
      {nodes.length === 0 && <p>No Nodes yet.</p>}
      <ul>
        {nodes.map((n) => (
          <li key={n.id}>
            <button onClick={() => setSelectedId(n.id)} aria-pressed={n.id === selectedId}>
              {n.title}
            </button>{" "}
            {n.stub && <span>(Stub)</span>}
            {n.hook && <span> {n.hook}</span>}
          </li>
        ))}
      </ul>
      {selected && (
        <NodeCard
          key={selected.id}
          node={selected}
          others={nodes.filter((n) => n.id !== selected.id)}
          worldPath={worldPath}
          onSaved={async () => {
            await refresh();
          }}
        />
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}

function NodeCard({
  node,
  others,
  worldPath,
  onSaved,
}: {
  node: NodeData;
  others: NodeData[];
  worldPath: string;
  onSaved: () => Promise<void>;
}) {
  const [title, setTitle] = useState(node.title);
  const [hook, setHook] = useState(node.hook);
  const [traits, setTraits] = useState(node.traits.join("\n"));
  const [secrets, setSecrets] = useState(node.secrets);
  const [nudge, setNudge] = useState(node.over_trait_nudge);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");

  async function save() {
    try {
      const saved = await invoke<NodeData>("update_node", {
        worldPath,
        id: node.id,
        content: {
          title,
          hook,
          traits: traits.split("\n"),
          secrets,
        },
      });
      setNudge(saved.over_trait_nudge);
      setStatus("Saved.");
      setError("");
      await onSaved();
    } catch (e) {
      setStatus("");
      setError(String(e));
    }
  }

  return (
    <article>
      <h3>Index card</h3>
      <label>
        Title
        <input value={title} onChange={(e) => setTitle(e.target.value)} />
      </label>
      <label>
        Hook
        <input value={hook} onChange={(e) => setHook(e.target.value)} />
      </label>
      <p aria-live="polite">
        {[...hook.trim()].length}/{HOOK_LIMIT} characters
      </p>
      <label>
        Traits (one per line)
        <textarea value={traits} onChange={(e) => setTraits(e.target.value)} />
      </label>
      {nudge && <p role="note">More than 5 traits. Consider splitting this card; it was saved anyway.</p>}
      <details>
        <summary>DM Secrets</summary>
        <textarea value={secrets} onChange={(e) => setSecrets(e.target.value)} />
      </details>
      <button onClick={save}>Save</button>
      {status && <span role="status"> {status}</span>}
      {error && <p role="alert">{error}</p>}
      <Edges node={node} worldPath={worldPath} others={others} />
    </article>
  );
}
