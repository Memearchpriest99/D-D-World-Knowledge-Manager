import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Edges } from "./Edges";
import { EgoGraph } from "./EgoGraph";
import { DeleteNode } from "./DeleteNode";
import { MentionEditor } from "./Mentions";
import { Stubs } from "./Stubs";
import { ChildCreator } from "./ChildCreator";
import { ShortcutHint } from "./ShortcutHint";

export interface LabelData {
  id: number;
  name: string;
  builtin: boolean;
}

export interface NodeData {
  id: number;
  title: string;
  hook: string;
  labels: LabelData[];
  traits: string[];
  secrets: string;
  stub: boolean;
  over_trait_nudge: boolean;
}

// Shown beside the hook field so the 200-character limit is visible before saving.
const HOOK_LIMIT = 200;

// The Node list and index card editor. All rules (limits, Stub detection, trait
// nudge) come back from the World Engine; the UI only displays them.
export function Nodes({ worldPath, jump }: { worldPath: string; jump?: { nodeId: number } | null }) {
  const [nodes, setNodes] = useState<NodeData[]>([]);
  const [labels, setLabels] = useState<LabelData[]>([]);
  const [filterLabelId, setFilterLabelId] = useState<number | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [newTitle, setNewTitle] = useState("");
  // True while the inline child creator is open under the selected Node.
  const [childOpen, setChildOpen] = useState(false);
  const [error, setError] = useState("");

  async function refresh() {
    setLabels(await invoke<LabelData[]>("list_labels", { worldPath }));
    setNodes(
      filterLabelId === null
        ? await invoke<NodeData[]>("list_nodes", { worldPath })
        : await invoke<NodeData[]>("list_nodes_with_label", { worldPath, labelId: filterLabelId }),
    );
  }

  useEffect(() => {
    refresh().catch((e) => setError(String(e)));
  }, [worldPath, filterLabelId]);

  // A jump opens the Node's card, clearing the Label filter so the Node is listed.
  useEffect(() => {
    if (jump) {
      setFilterLabelId(null);
      setSelectedId(jump.nodeId);
    }
  }, [jump]);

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
  const selectedVisible = selected !== null;

  // Any selection change closes an open child creator.
  useEffect(() => {
    setChildOpen(false);
  }, [selectedId]);

  // A jump to a Node's card: clears the Label filter so the Node is listed, then scrolls to the card.
  function openCard(id: number) {
    setFilterLabelId(null);
    setSelectedId(id);
    setTimeout(() => document.getElementById("index-card")?.scrollIntoView({ behavior: "smooth" }), 0);
  }

  // The child is listed and selected; the canvas re-centres on it through its focus Node.
  async function childCreated(child: NodeData) {
    setChildOpen(false);
    if (filterLabelId === null) {
      await refresh();
    } else {
      setFilterLabelId(null);
    }
    setSelectedId(child.id);
  }

  // Keyboard flow. Ctrl shortcuts work anywhere; Tab works unless a text field has focus;
  // Enter and Delete act on the selection only when nothing is focused.
  useEffect(() => {
    function onKey(ev: KeyboardEvent) {
      const el = ev.target instanceof Element ? ev.target : null;
      const editing = el?.closest("input, textarea, select, [contenteditable='true']") != null;
      if (ev.ctrlKey || ev.metaKey) {
        const key = ev.key.toLowerCase();
        if (key === "n") {
          ev.preventDefault();
          document.getElementById("new-node-title")?.focus();
        } else if (key === "f") {
          ev.preventDefault();
          document.getElementById("search-nodes")?.focus();
        }
        return;
      }
      if (ev.key === "Tab" && !ev.shiftKey && !editing && selectedVisible && !childOpen) {
        ev.preventDefault();
        setChildOpen(true);
      } else if (ev.key === "Enter" && el === document.body && selectedId !== null) {
        ev.preventDefault();
        openCard(selectedId);
      } else if (ev.key === "Delete" && el === document.body && selectedId !== null) {
        ev.preventDefault();
        openCard(selectedId);
        setTimeout(() => document.getElementById("delete-node")?.focus(), 0);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selectedId, selectedVisible, childOpen, filterLabelId]);

  return (
    <section>
      <h2>Nodes</h2>
      <ShortcutHint />
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (newTitle.trim() !== "") void createNode();
        }}
      >
        <input
          id="new-node-title"
          value={newTitle}
          placeholder="New Node title"
          onChange={(e) => setNewTitle(e.target.value)}
        />
        <button type="submit" disabled={newTitle.trim() === ""}>
          Create Node
        </button>
      </form>
      <label>
        Show Nodes with Label{" "}
        <select
          value={filterLabelId ?? ""}
          onChange={(e) => setFilterLabelId(e.target.value === "" ? null : Number(e.target.value))}
        >
          <option value="">All Nodes</option>
          {labels.map((l) => (
            <option key={l.id} value={l.id}>
              {l.name}
            </option>
          ))}
        </select>
      </label>
      {nodes.length === 0 && <p>{filterLabelId === null ? "No Nodes yet." : "No Nodes with this Label."}</p>}
      <ul>
        {nodes.map((n) => (
          <li key={n.id}>
            <button onClick={() => setSelectedId(n.id)} aria-pressed={n.id === selectedId}>
              {n.title}
            </button>{" "}
            {n.stub && <span>(Stub)</span>}
            {n.labels.map((l) => (
              <span key={l.id}> [{l.name}]</span>
            ))}
            {n.hook && <span> {n.hook}</span>}
          </li>
        ))}
      </ul>
      <Stubs worldPath={worldPath} refreshKey={nodes} onOpen={(id) => setSelectedId(id)} />
      {selectedId !== null && (
        <EgoGraph
          worldPath={worldPath}
          focusId={selectedId}
          onRecentre={(id) => setSelectedId(id)}
          onOpenCard={openCard}
        />
      )}
      {selected && childOpen && (
        <ChildCreator
          parent={selected}
          worldPath={worldPath}
          onCreated={childCreated}
          onCancel={() => setChildOpen(false)}
        />
      )}
      {selected && (
        <NodeCard
          key={selected.id}
          node={selected}
          labels={labels}
          others={nodes.filter((n) => n.id !== selected.id)}
          worldPath={worldPath}
          onSaved={async () => {
            await refresh();
          }}
          onDeleted={async () => {
            setSelectedId(null);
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
  labels,
  others,
  worldPath,
  onSaved,
  onDeleted,
}: {
  node: NodeData;
  labels: LabelData[];
  others: NodeData[];
  worldPath: string;
  onSaved: () => Promise<void>;
  onDeleted: () => Promise<void>;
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
      // The engine may have rewritten mention titles; show what it stored.
      setHook(saved.hook);
      setTraits(saved.traits.join("\n"));
      setSecrets(saved.secrets);
      setStatus("Saved.");
      setError("");
      await onSaved();
    } catch (e) {
      setStatus("");
      setError(String(e));
    }
  }

  return (
    <article id="index-card">
      <h3>Index card</h3>
      <label>
        Title
        <input value={title} onChange={(e) => setTitle(e.target.value)} />
      </label>
      <MentionEditor label="Hook" value={hook} onChange={setHook} worldPath={worldPath} />
      <p aria-live="polite">
        {[...hook.trim()].length}/{HOOK_LIMIT} characters
      </p>
      <MentionEditor label="Traits (one per line)" multiline value={traits} onChange={setTraits} worldPath={worldPath} />
      {nudge && <p role="note">More than 5 traits. Consider splitting this card; it was saved anyway.</p>}
      <details>
        <summary>DM Secrets</summary>
        <MentionEditor label="Secrets" multiline value={secrets} onChange={setSecrets} worldPath={worldPath} />
      </details>
      <LabelPicker node={node} labels={labels} worldPath={worldPath} onChanged={onSaved} />
      <button onClick={save}>Save</button>
      {status && <span role="status"> {status}</span>}
      {error && <p role="alert">{error}</p>}
      <Edges node={node} worldPath={worldPath} others={others} />
      <DeleteNode node={node} worldPath={worldPath} onDeleted={onDeleted} />
    </article>
  );
}

// Labels are plain tags: toggling one just saves the Node's new Label set.
function LabelPicker({
  node,
  labels,
  worldPath,
  onChanged,
}: {
  node: NodeData;
  labels: LabelData[];
  worldPath: string;
  onChanged: () => Promise<void>;
}) {
  const [newLabel, setNewLabel] = useState("");
  const [error, setError] = useState("");
  const onNode = new Set(node.labels.map((l) => l.id));

  async function setLabelIds(ids: number[]) {
    try {
      await invoke<NodeData>("set_node_labels", { worldPath, id: node.id, labelIds: ids });
      setError("");
      await onChanged();
    } catch (e) {
      setError(String(e));
    }
  }

  async function createAndAdd() {
    try {
      const created = await invoke<LabelData>("create_label", { worldPath, name: newLabel });
      setNewLabel("");
      await setLabelIds([...onNode, created.id]);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <fieldset>
      <legend>Labels</legend>
      {labels.map((l) => (
        <label key={l.id}>
          <input
            type="checkbox"
            checked={onNode.has(l.id)}
            onChange={(e) => {
              const ids = labels.filter((x) => (x.id === l.id ? e.target.checked : onNode.has(x.id))).map((x) => x.id);
              void setLabelIds(ids);
            }}
          />{" "}
          {l.name}
        </label>
      ))}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (newLabel.trim() !== "") void createAndAdd();
        }}
      >
        <input value={newLabel} placeholder="New custom Label" onChange={(e) => setNewLabel(e.target.value)} />
        <button type="submit" disabled={newLabel.trim() === ""}>
          Create Label
        </button>
      </form>
      {error && <p role="alert">{error}</p>}
    </fieldset>
  );
}
