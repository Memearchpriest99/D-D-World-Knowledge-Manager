import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Edges } from "./Edges";
import { EgoGraph } from "./EgoGraph";
import { DeleteNode } from "./DeleteNode";
import { MentionEditor } from "./Mentions";
import { Stubs } from "./Stubs";
import { ChildCreator } from "./ChildCreator";
import { ShortcutHint } from "./ShortcutHint";
import { tabStartsChild } from "./tabScope";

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

// Edits save on their own this long after the DM stops typing.
const AUTOSAVE_MS = 600;

// The visible hook length and the limit, both computed by the World Engine.
interface HookLength {
  length: number;
  limit: number;
}

// The Node list and index card editor. All rules (limits, Stub detection, trait
// nudge) come back from the World Engine; the UI only displays them.
export function Nodes({
  worldPath,
  jump,
  head,
}: {
  worldPath: string;
  jump?: { nodeId: number } | null;
  // Rendered at the top of the sidebar (World title, close, search).
  head?: ReactNode;
}) {
  // The list, narrowed by the Label filter.
  const [nodes, setNodes] = useState<NodeData[]>([]);
  // Every Node, unfiltered: the card, the Target dropdown and the canvas use this.
  const [allNodes, setAllNodes] = useState<NodeData[]>([]);
  const [labels, setLabels] = useState<LabelData[]>([]);
  const [filterLabelId, setFilterLabelId] = useState<number | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [newTitle, setNewTitle] = useState("");
  // True while the inline child creator is open under the selected Node.
  const [childOpen, setChildOpen] = useState(false);
  const [error, setError] = useState("");

  async function refresh() {
    setLabels(await invoke<LabelData[]>("list_labels", { worldPath }));
    if (filterLabelId === null) {
      const everyNode = await invoke<NodeData[]>("list_nodes", { worldPath });
      setNodes(everyNode);
      setAllNodes(everyNode);
      return;
    }
    // The Label filter only narrows the list; the card and the canvas still see every Node.
    setNodes(await invoke<NodeData[]>("list_nodes_with_label", { worldPath, labelId: filterLabelId }));
    setAllNodes(await invoke<NodeData[]>("list_nodes", { worldPath }));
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

  const selected = allNodes.find((n) => n.id === selectedId) ?? null;
  const selectedVisible = selected !== null;

  // Any selection change closes an open child creator.
  useEffect(() => {
    setChildOpen(false);
  }, [selectedId]);

  // A jump to a Node's card: clears the Label filter so the Node is listed, then scrolls to the card.
  function openCard(id: number) {
    setFilterLabelId(null);
    setSelectedId(id);
    setTimeout(() => document.getElementById("index-card")?.scrollIntoView({ behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" }), 0);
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

  // Keyboard flow. Ctrl shortcuts work anywhere. Tab creates a child only from the canvas, a
  // Node list item or the body (see tabScope.ts); everywhere else Tab moves focus as usual.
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
      const onNodeItem = el?.closest("li[data-node-item]") != null;
      const onCanvas = el?.closest("[data-testid='ego-graph']") != null;
      const onBody = el === document.body;
      const startsChild = tabStartsChild({
        key: ev.key,
        shiftKey: ev.shiftKey,
        editing,
        onCanvas,
        onNodeItem,
        onBody,
        nodeSelected: selectedVisible,
        childOpen,
      });
      if (startsChild) {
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
    <>
      <section className="pane pane-side">
        {head}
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
        <ul className="node-list">
          {nodes.map((n) => (
            <li key={n.id} data-node-item="true" className="node-row">
              <div className="node-row-title">
                <button onClick={() => setSelectedId(n.id)} aria-pressed={n.id === selectedId}>
                  {n.title}
                </button>
                {n.stub && <span className="chip chip-stub">Stub</span>}
                {n.labels.map((l) => (
                  <span key={l.id} className="chip">
                    {l.name}
                  </span>
                ))}
              </div>
              {n.hook && <div className="node-row-hook">{n.hook}</div>}
            </li>
          ))}
        </ul>
        <Stubs worldPath={worldPath} refreshKey={nodes} onOpen={(id) => setSelectedId(id)} />
        {error && <p role="alert">{error}</p>}
      </section>
      <div className="pane pane-canvas">
        {selectedId !== null ? (
          <EgoGraph
            worldPath={worldPath}
            focusId={selectedId}
            onRecentre={(id) => setSelectedId(id)}
            onOpenCard={openCard}
            refreshKey={allNodes}
          />
        ) : (
          <p className="empty">Select a Node to see its neighbourhood.</p>
        )}
      </div>
      <div className="pane pane-card">
        {selected && childOpen && (
          <ChildCreator
            parent={selected}
            worldPath={worldPath}
            onCreated={childCreated}
            onCancel={() => setChildOpen(false)}
          />
        )}
        {selected ? (
          <NodeCard
            key={selected.id}
            node={selected}
            labels={labels}
            others={allNodes.filter((n) => n.id !== selected.id)}
            refreshKey={allNodes}
            worldPath={worldPath}
            onSaved={async () => {
              await refresh();
            }}
            onDeleted={async () => {
              setSelectedId(null);
              await refresh();
            }}
          />
        ) : (
          <p className="empty">Select a Node to open its index card.</p>
        )}
      </div>
    </>
  );
}
function NodeCard({
  node,
  labels,
  others,
  refreshKey,
  worldPath,
  onSaved,
  onDeleted,
}: {
  node: NodeData;
  labels: LabelData[];
  others: NodeData[];
  refreshKey: unknown;
  worldPath: string;
  onSaved: () => Promise<void>;
  onDeleted: () => Promise<void>;
}) {
  const [title, setTitle] = useState(node.title);
  const [hook, setHook] = useState(node.hook);
  const [traits, setTraits] = useState(node.traits.join("\n"));
  const [secrets, setSecrets] = useState(node.secrets);
  const [nudge, setNudge] = useState(node.over_trait_nudge);
  const [hookLength, setHookLength] = useState<HookLength | null>(null);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");

  const content = { title, hook, traits: traits.split("\n"), secrets };
  const key = JSON.stringify(content);
  // The newest text, read by the save paths that run outside a render (the timer and unmount).
  const latest = useRef({ content, key });
  latest.current = { content, key };
  // The text the engine last accepted. It starts as the text the card was opened with.
  const accepted = useRef(key);
  const gone = useRef(false);
  const savedCallback = useRef(onSaved);
  savedCallback.current = onSaved;

  async function persist() {
    const current = latest.current;
    if (gone.current || current.key === accepted.current) return;
    setStatus("Saving…");
    try {
      const saved = await invoke<NodeData>("update_node", { worldPath, id: node.id, content: current.content });
      accepted.current = current.key;
      setNudge(saved.over_trait_nudge);
      setStatus("Saved.");
      setError("");
      await savedCallback.current();
    } catch (e) {
      setStatus("");
      setError(String(e));
    }
  }

  // Autosave: once typing pauses, save the card.
  useEffect(() => {
    if (key === accepted.current) return;
    const timer = setTimeout(() => void persist(), AUTOSAVE_MS);
    return () => clearTimeout(timer);
  }, [key]);

  // Closing the card (selecting another Node, or closing the World) saves what is still pending.
  useEffect(() => {
    return () => {
      void persist();
    };
  }, []);

  // The hook length comes from the engine, so mention tokens count as the titles they show.
  useEffect(() => {
    let live = true;
    invoke<HookLength>("hook_length", { text: hook })
      .then((found) => {
        if (live) setHookLength(found);
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [hook]);

  return (
    <article id="index-card" className="card">
      <h3>Index card</h3>
      <label>
        Title
        <input className="card-title" value={title} onChange={(e) => setTitle(e.target.value)} />
      </label>
      <MentionEditor label="Hook" value={hook} onChange={setHook} worldPath={worldPath} excludeId={node.id} />
      {hookLength && (
        <p aria-live="polite">
          {hookLength.length}/{hookLength.limit} characters
        </p>
      )}
      <MentionEditor
        label="Traits (one per line)"
        multiline
        value={traits}
        onChange={setTraits}
        worldPath={worldPath}
        excludeId={node.id}
      />
      {nudge && <p role="note">More than 5 traits. Consider splitting this card; it was saved anyway.</p>}
      <details>
        <summary>DM Secrets</summary>
        <MentionEditor
          label="Secrets"
          multiline
          value={secrets}
          onChange={setSecrets}
          worldPath={worldPath}
          excludeId={node.id}
        />
      </details>
      <LabelPicker node={node} labels={labels} worldPath={worldPath} onChanged={onSaved} />
      <button type="button" onClick={() => void persist()}>
        Save Now
      </button>
      {status && <span role="status"> {status}</span>}
      {error && <p role="alert">{error}</p>}
      <Edges node={node} worldPath={worldPath} others={others} refreshKey={refreshKey} />
      <DeleteNode
        node={node}
        worldPath={worldPath}
        onDeleted={async () => {
          // A deleted Node must not be saved again while the card unmounts.
          gone.current = true;
          await onDeleted();
        }}
      />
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
