import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Edges } from "./Edges";
import { EgoGraph } from "./EgoGraph";
import { DeleteNode } from "./DeleteNode";
import { MentionEditor } from "./Mentions";
import { Stubs } from "./Stubs";
import { NeedsDetailList } from "./NeedsDetailList";
import { Hint, VocabHint } from "./VocabHint";
import { ChildCreator } from "./ChildCreator";
import { tabStartsChild } from "./tabScope";
import { autosaveGroup, selectionAfterReload, type CardText } from "./undo";
import type { KnownByContent } from "./knownBy";
import { useWorldRevision } from "./WorldRevision";
import { useRegisterFlush } from "./FlushContext";
import { SessionProposalsSection } from "./SessionProposals";
import { useLabelHighlight } from "./LabelHighlight";
import { labelFilterAfter, type LabelFilterRequest } from "./settingsSections";
import {
  keepLabelFilter,
  keepLevelFilter,
  levelFilterFor,
  nodeListView,
  type ListNode,
  type MeaningSearch,
  type Notice,
  type SearchMode,
  type TitleSearch,
} from "./nodeList";
import { NodeSearch } from "./NodeSearch";
import { matchPercent, type LoreSearchResult } from "./loreIndex";
import { logUi } from "./diagnostics";
import { CardLabels } from "./CardLabels";
import { InWorldDateSection } from "./InWorldDateSection";
import { DEFAULT_OPEN, toggleOpen, type OpenState } from "./cardSections";
import { cardPrompt, listShowsFirstStep } from "./emptyStates";
import { FirstStepPrompt, focusNewNode } from "./FirstStepPrompt";
import { CardSecrets } from "./CardSecrets";
import { NodeKnownBy } from "./NodeKnownBy";
import {
  hiddenFocusText,
  hiddenFromView,
  proposalsShown,
  publicMentionWarning,
  secretMentionWarning,
  secretsInView,
  showsKnownBy,
} from "./secretNodes";
import { LEVELS, levelBadge, levelWords, type KnownBy, type KnownByLevel } from "./knownBy";
import { DM_EVERYTHING, type ViewAs } from "./viewAs";
import type { AudienceNode } from "./audiences";
import {
  HAS_SECRETS,
  HAS_SECRETS_NOTE,
  HAS_SECRETS_QUESTION,
  addSecretRow,
  badgedIds,
  editSecretText,
  forgetMissingSecrets,
  holdsSecrets,
  mergeSavedSecrets,
  removeSecretRow,
  secretContent,
  secretRows,
  secretsFilterOn,
  setSecretKnownBy,
  showsHasSecrets,
  type SecretData,
  type SecretRow,
} from "./secrets";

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
  // Every secret of the Node, in order, with the Nodes that know it (ADR 0034).
  secrets: SecretData[];
  stub: boolean;
  over_trait_nudge: boolean;
  // True when the World Engine sees the Session Log Label (ignoring case).
  is_session_log: boolean;
  // Who knows the Node, with its level (ADR 0034). Null only in an answer for an Audience (View as).
  known_by: KnownBy | null;
  // How widely the Node is known. Drawn the same in View as: a level names nobody.
  level: KnownByLevel;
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
  // The has secrets filter (ticket 08): only Nodes with a saved secret are listed and drawn. Off during View as.
  const [secretsOnly, setSecretsOnly] = useState(false);
  // The level filter (known-by ticket 07): only Nodes at this level are listed, or every level when null. Off during View as.
  const [level, setLevel] = useState<KnownByLevel | null>(null);
  // The one search field: its text, its mode and the last results.
  const [query, setQuery] = useState("");
  const [mode, setMode] = useState<SearchMode>("title");
  const [titleSearch, setTitleSearch] = useState<TitleSearch | null>(null);
  const [meaningSearch, setMeaningSearch] = useState<MeaningSearch | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  // The card's Edges and Labels open state. It lives here, not in the card, so it survives selecting other Nodes.
  const [sectionsOpen, setSectionsOpen] = useState<OpenState>(DEFAULT_OPEN);
  // The search error, kept apart from the refresh error so a successful search does not clear it.
  const [searchError, setSearchError] = useState("");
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
    // A Label filter whose Label was undone away would hide every Node with no chip to show why, so it is cleared.
    setFilterLabelId((current) => keepLabelFilter(current, labelList));
    setAllNodes(everyNode);
    // An undone creation or a deletion (including by undo of a deletion's inverse) can leave the selection on a gone Node.
    setSelectedId((previous) => selectionAfterReload(previous, everyNode.map((n) => n.id)));
  }

  useEffect(() => {
    refresh().catch((e) => setError(String(e)));
  }, [worldPath, revision]);

  // Title mode asks the engine as the DM types, with the Label chip, so the engine's limit applies to the narrowed matches.
  // The answer is tagged with the query and chip it was asked for.
  useEffect(() => {
    if (mode !== "title" || query.trim() === "") return;
    let current = true;
    const asked = query;
    const askedLabel = filterLabelId;
    invoke<ListNode[]>("search_nodes", { worldPath, query: asked, labelId: askedLabel })
      .then((hits) => {
        if (current) setTitleSearch({ query: asked, labelId: askedLabel, hits });
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, query, mode, revision, filterLabelId]);

  // Meaning mode searches only on Enter; the keyword fallback and the index progress come from the shell.
  async function searchByMeaning() {
    const asked = query;
    const mine = ++latestMeaning.current;
    logUi("lore.search");
    try {
      const result = await invoke<LoreSearchResult>("search_lore", { worldPath, query: asked });
      if (mine !== latestMeaning.current) return;
      setMeaningSearch({ query: asked, result });
      setSearchError("");
    } catch (e) {
      if (mine === latestMeaning.current) setSearchError(String(e));
    }
  }

  // Switching mode keeps the text and clears the results.
  function changeMode(next: SearchMode) {
    setMode(next);
    setTitleSearch(null);
    setMeaningSearch(null);
  }

  // A jump opens the Node's card, clearing the Label filter so the Node is listed.
  useEffect(() => {
    if (jump) {
      revealNode(jump.nodeId);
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
  // "View as" (ADR 0028) is held here, so the card and the canvas read the same Audience. A World starts on everything.
  const [viewAs, setViewAs] = useState<ViewAs>(DM_EVERYTHING);
  useEffect(() => {
    setViewAs(DM_EVERYTHING);
    setSecretsOnly(false);
    setLevel(null);
  }, [worldPath]);
  // What the list shows: the Node list, or the results of the search, narrowed by the Label chip, the level and the secrets filter.
  const view = nodeListView({
    nodes: allNodes,
    labelId: filterLabelId,
    secretsOnly: secretsFilterOn(secretsOnly, viewAs),
    level: levelFilterFor(level, viewAs),
    query,
    mode,
    titleSearch,
    meaningSearch,
  });
  // The badge of each Node that holds a secret: none during View as.
  const badged = badgedIds(allNodes, viewAs);
  // The focus, when the Audience does not know it, is named instead of drawn (ADR 0034). Null when it is shown.
  const hiddenFocus =
    selected !== null && viewAs !== null && hiddenFromView(selected, viewAs)
      ? hiddenFocusText(allNodes.find((n) => n.id === viewAs)?.title ?? "This Audience")
      : null;
  // A focus the Audience does not know is not drawn, so no child form can be opened on it (ADR 0034).
  const selectedVisible = selected !== null && hiddenFocus === null;

  // Any selection change, or the focus going out of sight, closes an open child creator. It stays closed until chosen again.
  useEffect(() => {
    setChildOpen(false);
  }, [selectedId, selectedVisible]);

  // A Node that is listed after a jump, an open card or a new child: the Label chip goes, and so does the secrets filter
  // when the Node holds no secret. A Node not loaded yet (a new child) holds none.
  function revealNode(id: number) {
    setFilterLabelId(null);
    const target = allNodes.find((n) => n.id === id);
    if (!target || !holdsSecrets(target)) setSecretsOnly(false);
    setLevel((current) => keepLevelFilter(current, target));
  }

  // A jump to a Node's card: clears the Label filter so the Node is listed, then scrolls to the card.
  function openCard(id: number) {
    revealNode(id);
    setSelectedId(id);
    setTimeout(() => document.getElementById("index-card")?.scrollIntoView({ behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" }), 0);
  }

  // The child is listed and selected; the canvas re-centres on it through its focus Node.
  function childCreated(child: NodeData) {
    setChildOpen(false);
    // A Label filter or the secrets filter could hide the new child, so they are cleared. The lists reload with the revision.
    revealNode(child.id);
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
  }, [selectedId, selectedVisible, childOpen, filterLabelId, allNodes]);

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
          <button type="submit" className="primary" disabled={newTitle.trim() === ""}>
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
          labels={labels}
          labelId={filterLabelId}
          onLabel={setFilterLabelId}
        />
        {viewAs === null && (
          <div className="label-chips" role="group" aria-label="Filter by level">
            {LEVELS.map((l) => (
              <button
                key={l}
                type="button"
                className="chip chip-filter"
                aria-pressed={level === l}
                onClick={() => setLevel(level === l ? null : l)}
              >
                {levelWords(l)}
              </button>
            ))}
          </div>
        )}
        {searchError && <p role="alert">{searchError}</p>}
        {listShowsFirstStep({ nodeCount: allNodes.length, showingResults: view.showingResults }) ? (
          <FirstStepPrompt onCreate={focusNewNode} />
        ) : (
          view.emptyMessage && <p>{view.emptyMessage}</p>
        )}
        {view.notices.map((notice) => (
          <p key={notice.kind} role="status" className={noticeClass(notice.kind)}>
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
                {badged.has(n.id) && (
                  <span className="chip chip-has-secrets" title={HAS_SECRETS_NOTE}>
                    {HAS_SECRETS}
                  </span>
                )}
                {n.stub && <VocabHint term="Stub" className="chip chip-stub">Stub</VocabHint>}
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
        <NeedsDetailList worldPath={worldPath} onOpen={(id) => setSelectedId(id)} />
        {error && <p role="alert">{error}</p>}
      </aside>
      <main className="pane pane-canvas" aria-label="Canvas">
        <EgoGraph
          worldPath={worldPath}
          focusId={selectedId}
          nodeCount={allNodes.length}
          onCreateFirst={focusNewNode}
          onRecentre={(id) => setSelectedId(id)}
          onOpenCard={openCard}
          viewAs={viewAs}
          onViewAs={setViewAs}
          hiddenFocus={hiddenFocus}
          secretsOnly={secretsOnly}
          onSecretsOnly={setSecretsOnly}
        />
      </main>
      <section className="pane pane-card" aria-label="Index card">
        {selectedVisible && childOpen && (
          <ChildCreator
            parent={selected}
            worldPath={worldPath}
            onCreated={childCreated}
            onCancel={() => setChildOpen(false)}
          />
        )}
        {selected && hiddenFocus !== null ? (
          <p className="empty">{hiddenFocus}</p>
        ) : selected ? (
          <NodeCard
            key={selected.id}
            node={selected}
            labels={labels}
            others={allNodes.filter((n) => n.id !== selected.id)}
            worldPath={worldPath}
            onOpenNode={openCard}
            sectionsOpen={sectionsOpen}
            onToggleSection={(section) => setSectionsOpen((o) => toggleOpen(o, section))}
            viewAs={viewAs}
            onDeleted={async () => {
              setSelectedId(null);
            }}
          />
        ) : (
          <p className="empty">
            {cardPrompt({ nodeCount: allNodes.length, selected: false }) === "createFirst"
              ? "Create your first Node in the sidebar to open its index card."
              : "Select a Node in the list or on the canvas to open its index card."}
          </p>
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
  sectionsOpen,
  onToggleSection,
  viewAs,
  onDeleted,
}: {
  node: NodeData;
  labels: LabelData[];
  others: NodeData[];
  worldPath: string;
  onOpenNode: (id: number) => void;
  sectionsOpen: OpenState;
  // "View as" (ADR 0028): what the card shows of the secrets and the Known by lists for this Audience.
  viewAs: ViewAs;
  onToggleSection: (section: keyof OpenState) => void;
  onDeleted: () => Promise<void>;
}) {
  const { mutate } = useWorldRevision();
  const [title, setTitle] = useState(node.title);
  const [hook, setHook] = useState(node.hook);
  const [traits, setTraits] = useState(node.traits.join("\n"));
  const [secrets, setSecrets] = useState<SecretRow[]>(() => secretRows(node.secrets));
  // Numbers the keys of new secret rows, so no two rows on screen share one.
  const newSecrets = useRef(0);
  const [nudge, setNudge] = useState(node.over_trait_nudge);
  const [hookLength, setHookLength] = useState<HookLength | null>(null);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");

  const text: CardText = { title, hook, traits, secrets };
  const key = textKey(text);
  // The newest text, read by the save paths that run outside a render (the timer and unmount).
  const latest = useRef({ text, key });
  latest.current = { text, key };
  // The text the engine last accepted. It starts as the text the card was opened with.
  const accepted = useRef({ text: cardText(node), key: textKey(cardText(node)) });
  const gone = useRef(false);

  // Saves run one after another. A flush that starts during an autosave waits for it, then saves what is still unsaved.
  const saveQueue = useRef<Promise<void>>(Promise.resolve());
  // Queues one job behind the saves already running, and returns its result.
  function queued<T>(job: () => Promise<T>): Promise<T> {
    const next = saveQueue.current.then(job);
    saveQueue.current = next.then(
      () => undefined,
      () => undefined,
    );
    return next;
  }
  function persist(): Promise<void> {
    return queued(savePending).then(() => undefined);
  }

  // Saves the card. Returns whether the engine accepted it (true also when there is nothing to save).
  async function savePending(): Promise<boolean> {
    const current = latest.current;
    if (gone.current || current.key === accepted.current.key) return true;
    setStatus("Saving…");
    try {
      // Typing in one field then pausing is one undo step: the group key names the field that changed.
      const group = autosaveGroup(node.id, accepted.current.text, current.text) ?? null;
      const sent = current.text.secrets;
      const saved = await mutate<NodeData>("save_card", { id: node.id, content: toContent(current.text), group });
      // The engine now holds the sent secrets with their ids. Record that here, before the next queued save starts,
      // so it updates those secrets rather than making them again. Rows typed while the save ran get their ids too.
      const acceptedText = { ...current.text, secrets: mergeSavedSecrets(sent, sent, saved.secrets) };
      accepted.current = { text: acceptedText, key: textKey(acceptedText) };
      const liveRows = mergeSavedSecrets(latest.current.text.secrets, sent, saved.secrets);
      const liveText = { ...latest.current.text, secrets: liveRows };
      latest.current = { text: liveText, key: textKey(liveText) };
      // The functional form keeps an edit made since the last render, which the state still lacks.
      setSecrets((rows) => mergeSavedSecrets(rows, sent, saved.secrets));
      setNudge(saved.over_trait_nudge);
      setStatus("Saved.");
      setError("");
      return true;
    } catch (e) {
      setStatus("");
      setError(String(e));
      return false;
    }
  }

  // One secret's Known by is a step of its own, also right after typing and after another quick choice. The typing is
  // saved first, then the choice is applied and saved, all in one queued job. A refused choice puts the row's old
  // Known by back, so it does not block the saves after it.
  function saveKnownBy(rowKey: string, content: KnownByContent): Promise<boolean> {
    return queued(async () => {
      if (!(await savePending())) return false;
      const previous = latest.current.text.secrets.find((r) => r.key === rowKey)?.knownBy;
      if (previous === undefined) return true;
      const candidates = [node, ...others];
      const applied = setSecretKnownBy(latest.current.text.secrets, rowKey, content, candidates);
      const appliedText = { ...latest.current.text, secrets: applied };
      latest.current = { text: appliedText, key: textKey(appliedText) };
      setSecrets((rows) => setSecretKnownBy(rows, rowKey, content, candidates));
      if (await savePending()) return true;
      const back = (rows: SecretRow[]) => rows.map((r) => (r.key === rowKey ? { ...r, knownBy: previous } : r));
      const restored = { ...latest.current.text, secrets: back(latest.current.text.secrets) };
      latest.current = { text: restored, key: textKey(restored) };
      setSecrets(back);
      return false;
    });
  }

  // Autosave: once typing pauses, save the card.
  useEffect(() => {
    if (key === accepted.current.key) return;
    const timer = setTimeout(() => void persist(), AUTOSAVE_MS);
    return () => clearTimeout(timer);
  }, [key]);

  // An undo or redo (or any write that changes this Node) shows on the card. Unsaved edits here win:
  // the autosave saves them over the new text.
  // The whole text is compared, knowers' titles included, so a renamed Node shows on the card.
  useEffect(() => {
    const fromNode = cardText(node, accepted.current.text.secrets);
    if (key !== accepted.current.key) {
      // Unsaved edits keep the card, but a row whose secret the Node lost must save as a new secret. Only the typed
      // rows change: the accepted rows keep their ids, so the next save sees a change and sends them.
      const liveText = { ...latest.current.text, secrets: forgetMissingSecrets(latest.current.text.secrets, node.secrets) };
      if (textKey(liveText) === latest.current.key) return;
      latest.current = { text: liveText, key: textKey(liveText) };
      setSecrets((rows) => forgetMissingSecrets(rows, node.secrets));
      return;
    }
    if (JSON.stringify(fromNode) === JSON.stringify(accepted.current.text)) return;
    accepted.current = { text: fromNode, key: textKey(fromNode) };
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

  // Public text that names a Node that is not Public is warned about, and saved as written (ADR 0034). Read from the live text.
  const allNodes = [node, ...others];
  const hookWarning = publicMentionWarning(hook, node, allNodes, viewAs);
  const traitsWarning = publicMentionWarning(traits, node, allNodes, viewAs);
  // The level of the Node on its card: none for Public, in the DM's view and in View as alike.
  const levelChip = levelBadge(node.level);

  return (
    <article
      id="index-card"
      className="card scroll-frame scroll-frame--wide"
      onBlur={(e) => {
        // Leaving the card (focus moves outside it) saves pending typing.
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) void persist();
      }}
    >
      {/* The card is headed by the Node's own title, live as the DM types. */}
      <h2 className="card-heading">{title.trim() === "" ? "Untitled Node" : title}</h2>
      {levelChip && <span className="chip chip-level">{levelChip}</span>}
      {showsHasSecrets(node, viewAs) && (
        <Hint name={HAS_SECRETS_QUESTION} text={HAS_SECRETS_NOTE} className="chip chip-has-secrets">
          {HAS_SECRETS}
        </Hint>
      )}
      {status && <span role="status"> {status}</span>}
      {error && <p role="alert">{error}</p>}
      <label>
        Title
        <input className="card-title" value={title} onChange={(e) => setTitle(e.target.value)} />
      </label>
      <MentionEditor label="Hook" hint="Hook" value={hook} onChange={setHook} worldPath={worldPath} excludeId={node.id} />
      {hookLength && (
        <p aria-live="polite">
          {hookLength.length}/{hookLength.limit} characters
        </p>
      )}
      {hookWarning && (
        <p role="note" aria-label="Nodes that are not Public, named in the hook">
          {hookWarning}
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
      {traitsWarning && (
        <p role="note" aria-label="Nodes that are not Public, named in the traits">
          {traitsWarning}
        </p>
      )}
      {nudge && <p role="note">More than 5 traits. Consider splitting this card; it was saved anyway.</p>}
      {proposalsShown(node.is_session_log, viewAs) && (
        <SessionProposalsSection
          node={node}
          nodes={[node, ...others]}
          worldPath={worldPath}
          onOpenNode={onOpenNode}
        />
      )}
      <Edges
        node={node}
        worldPath={worldPath}
        others={others}
        viewAs={viewAs}
        open={sectionsOpen.edges}
        onToggle={() => onToggleSection("edges")}
      />
      <CardLabels node={node} labels={labels} open={sectionsOpen.labels} onToggle={() => onToggleSection("labels")} />
      <InWorldDateSection node={node} worldPath={worldPath} />
      {node.known_by && showsKnownBy(viewAs) && (
        <NodeKnownBy nodeId={node.id} knownBy={node.known_by} candidates={[node, ...others]} />
      )}
      <CardSecrets
        worldPath={worldPath}
        nodeId={node.id}
        // During View as the card draws only the secrets this Audience knows. The state keeps every row, so a save
        // sends the whole list and the engine deletes nothing the DM has not removed.
        rows={secretsInView(secrets, viewAs)}
        knownBy={showsKnownBy(viewAs)}
        // The Node itself is offered too: a Node may know its own secret.
        candidates={[node, ...others]}
        onText={(rowKey, value) => setSecrets((rows) => editSecretText(rows, rowKey, value))}
        onKnownBy={saveKnownBy}
        warningOf={(row) => secretMentionWarning(row, allNodes, viewAs)}
        onAdd={() => {
          const n = ++newSecrets.current;
          setSecrets((rows) => addSecretRow(rows, n));
        }}
        // Pending edits are saved first, so the removal is an Undo step of its own and undoing it brings back all of it.
        onRemove={(rowKey) => void persist().then(() => setSecrets((rows) => removeSecretRow(rows, rowKey)))}
      />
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

// The class of a notice above the list: a fallback is a warning, a truncation is quiet text.
function noticeClass(kind: Notice["kind"]): string {
  if (kind === "fallback") return "lore-fallback";
  return "muted";
}

// The card's text as the engine stores it, with traits one per line. `shown` keeps the rows already on screen.
function cardText(node: NodeData, shown: SecretRow[] = []): CardText {
  return {
    title: node.title,
    hook: node.hook,
    traits: node.traits.join("\n"),
    secrets: secretRows(node.secrets, shown),
  };
}

// The text that counts as unsaved: a blank secret is not a secret, so it does not count.
function textKey(text: CardText): string {
  return JSON.stringify({ title: text.title, hook: text.hook, traits: text.traits, secrets: secretContent(text.secrets) });
}

// The content save_card takes: the title, the hook, traits as a list, and the whole list of secrets with their Known by.
function toContent(text: CardText) {
  return {
    title: text.title,
    hook: text.hook,
    traits: text.traits.split("\n"),
    secrets: secretContent(text.secrets),
  };
}

