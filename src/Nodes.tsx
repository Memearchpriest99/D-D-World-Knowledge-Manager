import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Edges } from "./Edges";
import { EgoGraph } from "./EgoGraph";
import { DeleteNode } from "./DeleteNode";
import { MentionEditor } from "./Mentions";
import { Stubs } from "./Stubs";
import { ChildCreator } from "./ChildCreator";
import { tabStartsChild } from "./tabScope";
import { autosaveGroup, selectionAfterReload, type CardText } from "./undo";
import { useWorldRevision } from "./WorldRevision";
import { useRegisterFlush } from "./FlushContext";
import { SessionProposalsSection } from "./SessionProposals";
import { useLabelHighlight } from "./LabelHighlight";
import { labelFilterAfter, type LabelFilterRequest } from "./settingsSections";
import { nodeListView, type ListNode, type MeaningSearch, type SearchMode, type TitleSearch } from "./nodeList";
import { NodeSearch } from "./NodeSearch";
import { matchPercent, type LoreSearchResult } from "./loreIndex";
import { logUi } from "./diagnostics";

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
  // True when the World Engine sees the Session Log Label (ignoring case).
  is_session_log: boolean;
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
  labelFilter,
}: {
  worldPath: string;
  jump?: { nodeId: number } | null;
  // Rendered at the top of the sidebar (World title, close, search).
  head?: ReactNode;
  // A request from the settings dialog (a refused or deleted Label) that moves the Label filter.
  labelFilter?: LabelFilterRequest | null;
}) {
  // Every Node: the list, the card, the Target dropdown and the canvas use this.
  const [allNodes, setAllNodes] = useState<NodeData[]>([]);
  const [labels, setLabels] = useState<LabelData[]>([]);
  // The Label chip that filters the list, or null for all Nodes.
  const [filterLabelId, setFilterLabelId] = useState<number | null>(null);
  // The one search field: its text, its mode, the Include DM Secrets switch (meaning mode only) and the last results.
  const [query, setQuery] = useState("");
  const [mode, setMode] = useState<SearchMode>("title");
  const [includeSecrets, setIncludeSecrets] = useState(false);
  const [titleSearch, setTitleSearch] = useState<TitleSearch | null>(null);
  const [meaningSearch, setMeaningSearch] = useState<MeaningSearch | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [newTitle, setNewTitle] = useState("");
  // True while the inline child creator is open under the selected Node.
  const [childOpen, setChildOpen] = useState(false);
  const [error, setError] = useState("");
  // Every view reloads when the World revision moves; writes go through mutate.
  const { revision, mutate } = useWorldRevision();
  const { blocked } = useLabelHighlight();

  // The newest refresh wins, so an answer to an earlier revision cannot overwrite a later one.
  const latestRefresh = useRef(0);
  // The same for search by meaning: only the newest submitted search may show.
  const latestMeaning = useRef(0);
  async function refresh() {
    const mine = ++latestRefresh.current;
    const labelList = await invoke<LabelData[]>("list_labels", { worldPath });
    // The Label chip narrows the list in nodeListView; the card and the canvas still see every Node.
    const everyNode = await invoke<NodeData[]>("list_nodes", { worldPath });
    if (mine !== latestRefresh.current) return;
    setLabels(labelList);
    setAllNodes(everyNode);
    // An undone creation or a deletion (including by undo of a deletion's inverse) can leave the selection on a gone Node.
    setSelectedId((previous) => selectionAfterReload(previous, everyNode.map((n) => n.id)));
  }

  useEffect(() => {
    refresh().catch((e) => setError(String(e)));
  }, [worldPath, revision]);

  // Title mode asks the engine as the DM types; the answer is tagged with the query it was asked for.
  useEffect(() => {
    if (mode !== "title" || query.trim() === "") return;
    let current = true;
    const asked = query;
    invoke<ListNode[]>("search_nodes", { worldPath, query: asked, labelId: null })
      .then((hits) => {
        if (current) setTitleSearch({ query: asked, hits });
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, query, mode, revision]);

  // Meaning mode searches only on Enter; the keyword fallback and the index progress come from the shell.
  async function searchByMeaning() {
    const asked = query;
    const mine = ++latestMeaning.current;
    logUi("lore.search", { includeSecrets });
    try {
      const result = await invoke<LoreSearchResult>("search_lore", { worldPath, query: asked, includeSecrets });
      if (mine !== latestMeaning.current) return;
      setMeaningSearch({ query: asked, result });
      setError("");
    } catch (e) {
      if (mine === latestMeaning.current) setError(String(e));
    }
  }

  // Switching mode keeps the text and clears the results; Include DM Secrets goes back to off.
  function changeMode(next: SearchMode) {
    setMode(next);
    setIncludeSecrets(false);
    setTitleSearch(null);
    setMeaningSearch(null);
  }

  // What the list shows: the Node list, or the results of the search, both narrowed by the Label chip.
  const view = nodeListView({
    nodes: allNodes,
    labelId: filterLabelId,
    query,
    mode,
    titleSearch,
    meaningSearch,
  });

  // A jump opens the Node's card, clearing the Label filter so the Node is listed.
  useEffect(() => {
    if (jump) {
      setFilterLabelId(null);
      setSelectedId(jump.nodeId);
    }
  }, [jump]);

  // A settings request moves the Label filter the same way the old dropdown does.
  useEffect(() => {
    if (labelFilter) setFilterLabelId((current) => labelFilterAfter(current, labelFilter));
  }, [labelFilter]);

  async function createNode() {
    try {
      const node = await mutate<NodeData>("create_node", { title: newTitle });
      setNewTitle("");
      setError("");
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
  function childCreated(child: NodeData) {
    setChildOpen(false);
    // A Label filter could hide the new child, so it is cleared. The lists reload with the revision.
    setFilterLabelId(null);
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
      const onCanvas = el?.closest("[data-testid='ego-graph'], [data-testid='tree-canvas']") != null;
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
      <aside className="pane pane-side" aria-label="Sidebar">
        {head}
        <h2>Nodes</h2>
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
        <NodeSearch
          worldPath={worldPath}
          query={query}
          onQueryChange={setQuery}
          mode={mode}
          onModeChange={changeMode}
          onSubmitMeaning={() => void searchByMeaning()}
          includeSecrets={includeSecrets}
          onIncludeSecrets={setIncludeSecrets}
          labels={labels}
          labelId={filterLabelId}
          onLabel={setFilterLabelId}
        />
        {view.emptyMessage && <p>{view.emptyMessage}</p>}
        {view.notices.map((notice) => (
          <p key={notice.kind} role="status" className={notice.kind === "fallback" ? "lore-fallback" : "secrets-on"}>
            {notice.text}
          </p>
        ))}
        <ul className="node-list" aria-label={view.showingResults ? "Search results" : "Node list"}>
          {view.rows.map((n) => (
            <li
              key={n.id}
              data-node-item="true"
              className={blocked.has(n.id) ? "node-row blocked-by-label" : "node-row"}
            >
              <div className="node-row-title">
                <button onClick={() => setSelectedId(n.id)} aria-pressed={n.id === selectedId}>
                  {n.title}
                </button>
                {n.stub && <span className="chip chip-stub">Stub</span>}
                {blocked.has(n.id) && <span className="chip chip-blocked">Blocks delete</span>}
                {n.labels.map((l) => (
                  <span key={l.id} className="chip">
                    {l.name}
                  </span>
                ))}
                {n.score != null && <span className="muted">{matchPercent(n.score)}</span>}
              </div>
              {n.hook && <div className="node-row-hook">{n.hook}</div>}
            </li>
          ))}
        </ul>
        <Stubs worldPath={worldPath} onOpen={(id) => setSelectedId(id)} />
        {error && <p role="alert">{error}</p>}
      </aside>
      <main className="pane pane-canvas" aria-label="Canvas">
        <EgoGraph
          worldPath={worldPath}
          focusId={selectedId}
          onRecentre={(id) => setSelectedId(id)}
          onOpenCard={openCard}
        />
      </main>
      <section className="pane pane-card" aria-label="Index card">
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
            worldPath={worldPath}
            onOpenNode={openCard}
            onDeleted={async () => {
              setSelectedId(null);
            }}
          />
        ) : (
          <p className="empty">Select a Node to open its index card.</p>
        )}
      </section>
    </>
  );
}
function NodeCard({
  node,
  labels,
  others,
  worldPath,
  onOpenNode,
  onDeleted,
}: {
  node: NodeData;
  labels: LabelData[];
  others: NodeData[];
  worldPath: string;
  onOpenNode: (id: number) => void;
  onDeleted: () => Promise<void>;
}) {
  const { mutate } = useWorldRevision();
  const [title, setTitle] = useState(node.title);
  const [hook, setHook] = useState(node.hook);
  const [traits, setTraits] = useState(node.traits.join("\n"));
  const [secrets, setSecrets] = useState(node.secrets);
  const [nudge, setNudge] = useState(node.over_trait_nudge);
  const [hookLength, setHookLength] = useState<HookLength | null>(null);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");

  const text: CardText = { title, hook, traits, secrets };
  const key = JSON.stringify(text);
  // The newest text, read by the save paths that run outside a render (the timer and unmount).
  const latest = useRef({ text, key });
  latest.current = { text, key };
  // The text the engine last accepted. It starts as the text the card was opened with.
  const accepted = useRef({ text: cardText(node), key: JSON.stringify(cardText(node)) });
  const gone = useRef(false);

  // Saves run one after another. A flush that starts during an autosave waits for it, then saves what is still unsaved.
  const saveQueue = useRef<Promise<void>>(Promise.resolve());
  function persist(): Promise<void> {
    const next = saveQueue.current.then(savePending);
    saveQueue.current = next;
    return next;
  }

  async function savePending() {
    const current = latest.current;
    if (gone.current || current.key === accepted.current.key) return;
    setStatus("Saving…");
    try {
      // Typing in one field then pausing is one undo step: the group key names the field that changed.
      const group = autosaveGroup(node.id, accepted.current.text, current.text) ?? null;
      const saved = await mutate<NodeData>("update_node", { id: node.id, content: toContent(current.text), group });
      accepted.current = current;
      setNudge(saved.over_trait_nudge);
      setStatus("Saved.");
      setError("");
    } catch (e) {
      setStatus("");
      setError(String(e));
    }
  }

  // Autosave: once typing pauses, save the card.
  useEffect(() => {
    if (key === accepted.current.key) return;
    const timer = setTimeout(() => void persist(), AUTOSAVE_MS);
    return () => clearTimeout(timer);
  }, [key]);

  // An undo or redo (or any write that changes this Node) shows on the card. Unsaved edits here win:
  // the autosave saves them over the new text.
  useEffect(() => {
    const fromNode = cardText(node);
    const fromNodeKey = JSON.stringify(fromNode);
    if (fromNodeKey === accepted.current.key || key !== accepted.current.key) return;
    accepted.current = { text: fromNode, key: fromNodeKey };
    setTitle(fromNode.title);
    setHook(fromNode.hook);
    setTraits(fromNode.traits);
    setSecrets(fromNode.secrets);
    setNudge(node.over_trait_nudge);
  }, [node]);

  // Undo, Redo, Restore, Close World and window close save pending typing first (see FlushContext).
  useRegisterFlush(() => persist());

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
    <article
      id="index-card"
      className="card"
      onBlur={(e) => {
        // Leaving the card (focus moves outside it) saves pending typing.
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) void persist();
      }}
    >
      <h2>Index card</h2>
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
      {node.is_session_log && (
        <SessionProposalsSection node={node} worldPath={worldPath} onOpenNode={onOpenNode} />
      )}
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
      <LabelPicker node={node} labels={labels} />
      {status && <span role="status"> {status}</span>}
      {error && <p role="alert">{error}</p>}
      <Edges node={node} worldPath={worldPath} others={others} />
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

// The card's text as the engine stores it, with traits one per line.
function cardText(node: NodeData): CardText {
  return { title: node.title, hook: node.hook, traits: node.traits.join("\n"), secrets: node.secrets };
}

// The content update_node takes: traits as a list.
function toContent(text: CardText) {
  return { title: text.title, hook: text.hook, traits: text.traits.split("\n"), secrets: text.secrets };
}

// Labels are plain tags: toggling one just saves the Node's new Label set.
function LabelPicker({ node, labels }: { node: NodeData; labels: LabelData[] }) {
  const { mutate } = useWorldRevision();
  const [newLabel, setNewLabel] = useState("");
  const [error, setError] = useState("");
  const onNode = new Set(node.labels.map((l) => l.id));

  async function setLabelIds(ids: number[]) {
    try {
      await mutate("set_node_labels", { id: node.id, labelIds: ids });
      setError("");
    } catch (e) {
      setError(String(e));
    }
  }

  async function createAndAdd() {
    try {
      const created = await mutate<LabelData>("create_label", { name: newLabel });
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
