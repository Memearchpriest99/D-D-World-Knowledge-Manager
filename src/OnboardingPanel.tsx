import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useAiStatus } from "./AiPanel";
import { logUi } from "./diagnostics";
import { useWorldRevision } from "./WorldRevision";
import type { ConversationSummary } from "./assistant";
import {
  acceptedNodeIds,
  canSaveSummary,
  checklist,
  createdNodesLine,
  finishStep,
  formFromProposal,
  linkText,
  nextStage,
  onboardingView,
  proposalFromForm,
  skippedNote,
  stageLine,
  stageSteps,
  summaryDismissLabel,
  summaryRecord,
  type AcceptedProposal,
  type ChatMessage,
  type CreatedNode,
  type NodeProposal,
  type OnboardingMode,
  type ProposalForm,
  type TurnReply,
} from "./onboarding";

// One proposal in the list and what the DM is doing with it.
interface Item {
  key: number;
  proposal: NodeProposal;
  state: "open" | "editing" | "sendingBack" | "redoing" | "accepted";
  form?: ProposalForm;
  note?: string;
  message?: string | null;
  /** The Node an accept created. */
  nodeId?: number;
}

// The summary step after onboarding (ADR 0023): the model's draft or the DM's own words, and the Nodes
// onboarding created. Nothing is saved until the DM saves it; the chat itself is never saved.
interface SummaryStep {
  text: string;
  nodes: CreatedNode[];
  drafting: boolean;
  /** True once the model wrote a draft, so leaving without saving discards it. */
  drafted: boolean;
  saving: boolean;
  error: string;
}

let nextKey = 1;

// Onboarding at World creation (ADR 0014): with AI, pick a mode and talk; every proposal is accepted,
// edited or sent back with a note, and only an accept writes (through mutate, so it is undoable). Without
// AI, a blank World and a checklist of each mode's stage names.
export function Onboarding({ worldPath, onDone }: { worldPath: string; onDone: () => void }) {
  const status = useAiStatus();
  const { mutate } = useWorldRevision();
  const [modes, setModes] = useState<OnboardingMode[]>([]);
  const [mode, setMode] = useState<OnboardingMode | null>(null);
  const [stage, setStage] = useState(0);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [items, setItems] = useState<Item[]>([]);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [summary, setSummary] = useState<SummaryStep | null>(null);

  useEffect(() => {
    invoke<OnboardingMode[]>("onboarding_modes")
      .then(setModes)
      .catch((e) => setError(String(e)));
  }, []);

  const view = onboardingView(status);

  function finish(event: string) {
    logUi(event);
    onDone();
  }

  // Ends the chat (or the no-AI checklist): a chat that created Nodes, or the checklist, goes on to the summary
  // step; with AI on and Nodes created, the model drafts it from those Nodes alone.
  async function end(path: "chat" | "checklist") {
    const ids = acceptedNodeIds(items);
    if (finishStep(path, ids.length) === "done") {
      finish("onboarding.finish");
      return;
    }
    const draft = path === "chat" && status?.state === "ready";
    logUi("onboarding.summary-step", { nodes: ids.length, draft });
    setSummary({ text: "", nodes: [], drafting: draft, drafted: false, saving: false, error: "" });
    let nodes: CreatedNode[] = [];
    try {
      nodes = ids.length > 0 ? await invoke<CreatedNode[]>("onboarding_created_nodes", { worldPath, nodeIds: ids }) : [];
      setSummary((s) => (s ? { ...s, nodes } : s));
    } catch (e) {
      setSummary((s) => (s ? { ...s, error: String(e) } : s));
    }
    if (!draft || !mode) return;
    try {
      const text = await invoke<string>("onboarding_summary", { worldPath, mode: mode.id, stage, nodeIds: ids });
      logUi("onboarding.summary-drafted", { nodes: nodes.length, chars: text.length });
      setSummary((s) => (s ? { ...s, text, drafting: false, drafted: true } : s));
    } catch (e) {
      setSummary((s) => (s ? { ...s, drafting: false, error: String(e) } : s));
    }
  }

  async function saveSummary() {
    if (!summary) return;
    const record = summaryRecord(mode, summary.text, summary.nodes);
    setSummary({ ...summary, saving: true, error: "" });
    logUi("onboarding.summary-save", { nodes: record.nodes.length, chars: record.text.length, drafted: summary.drafted });
    try {
      await invoke<ConversationSummary>("save_onboarding_summary", { worldPath, summary: record });
      onDone();
    } catch (e) {
      setSummary((s) => (s ? { ...s, saving: false, error: String(e) } : s));
    }
  }

  function start(m: OnboardingMode) {
    logUi("onboarding.start", { mode: m.id });
    setMode(m);
    setStage(0);
    setMessages([{ role: "assistant", content: m.stages[0].opener }]);
  }

  function update(key: number, change: Partial<Item>) {
    setItems((list) => list.map((item) => (item.key === key ? { ...item, ...change } : item)));
  }

  async function send() {
    if (!mode) return;
    const said = text.trim();
    setBusy(true);
    setError("");
    logUi("onboarding.turn", { mode: mode.id, stage, chars: said.length });
    try {
      // The opener is the app's words, not the model's: the history starts with the DM.
      const history = messages.slice(1);
      const reply = await invoke<TurnReply>("onboarding_turn", { worldPath, mode: mode.id, stage, history, text: said });
      setMessages((list) => [...list, { role: "user", content: said }, { role: "assistant", content: reply.reply }]);
      setItems((list) => [...list, ...reply.proposals.map((proposal) => ({ key: nextKey++, proposal, state: "open" as const }))]);
      setText("");
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function accept(item: Item, proposal: NodeProposal, event: string) {
    logUi(event, { links: proposal.links.length });
    try {
      const done = await mutate<AcceptedProposal>("accept_node_proposal", { proposal });
      update(item.key, { proposal, state: "accepted", nodeId: done.node.id, message: skippedNote(done.skippedLinks) });
    } catch (e) {
      update(item.key, { message: String(e) });
    }
  }

  async function sendBack(item: Item) {
    if (!mode) return;
    logUi("onboarding.send-back");
    update(item.key, { state: "redoing", message: null });
    try {
      const proposal = await invoke<NodeProposal>("onboarding_redo", {
        worldPath,
        mode: mode.id,
        stage,
        proposal: item.proposal,
        note: item.note ?? "",
      });
      update(item.key, { proposal, state: "open", note: "", message: null });
    } catch (e) {
      update(item.key, { state: "sendingBack", message: String(e) });
    }
  }

  function advance() {
    if (!mode) return;
    const next = nextStage(mode, stage);
    if (next === null) return;
    logUi("onboarding.next-stage", { mode: mode.id, stage: next });
    setStage(next);
    setMessages((list) => [...list, { role: "assistant", content: mode.stages[next].opener }]);
  }

  if (summary) {
    return (
      <section className="onboarding" aria-label="Onboarding">
        <h2>Onboarding summary</h2>
        <p className="muted">
          The chat itself is not kept. {summary.drafting ? "The assistant is writing a summary of what you set up." : "Edit this summary, then save it in your World, or leave without one."}
        </p>
        <p className="muted" aria-label="Nodes created">
          {createdNodesLine(summary.nodes)}
        </p>
        {summary.drafting && <p role="status">Writing a summary…</p>}
        <textarea
          aria-label="Summary"
          rows={6}
          value={summary.text}
          disabled={summary.drafting || summary.saving}
          placeholder="What did this onboarding establish?"
          onChange={(e) => setSummary({ ...summary, text: e.target.value })}
        />
        <div className="onboarding-actions">
          <button type="button" disabled={summary.drafting || summary.saving || !canSaveSummary(summary.text)} onClick={() => void saveSummary()}>
            Save summary
          </button>
          <button type="button" disabled={summary.saving} onClick={() => finish(summary.drafted ? "onboarding.summary-discard" : "onboarding.summary-skip")}>
            {summaryDismissLabel(summary.drafted)}
          </button>
        </div>
        {summary.error && <p role="alert">{summary.error}</p>}
      </section>
    );
  }

  return (
    <section className="onboarding" aria-label="Onboarding">
      <h2>{mode ? `Onboarding: ${mode.name}` : "Start your World"}</h2>
      {!mode && view === "starting" && <p role="status">AI is starting…</p>}
      {!mode && view === "modes" && (
        <>
          <p className="muted">Pick how to begin. Nothing enters your World until you accept it.</p>
          <ul className="onboarding-modes">
            {modes.map((m) => (
              <li key={m.id}>
                <button type="button" onClick={() => start(m)}>
                  {m.name}
                </button>
                <span className="muted"> {m.description}</span>
              </li>
            ))}
          </ul>
          <button type="button" onClick={() => finish("onboarding.blank")}>
            Start blank
          </button>
        </>
      )}
      {!mode && view === "checklist" && (
        <>
          <p>AI is off, so your World starts blank. These stages can guide you:</p>
          <div aria-label="Onboarding checklist">
            {checklist(modes).map((entry) => (
              <fieldset key={entry.mode} className="onboarding-checklist">
                <legend>{entry.mode}</legend>
                {entry.stages.map((name) => (
                  <label key={name}>
                    <input type="checkbox" /> {name}
                  </label>
                ))}
              </fieldset>
            ))}
          </div>
          <button type="button" onClick={() => void end("checklist")}>
            Done
          </button>
        </>
      )}
      {mode && (
        <>
          <p className="muted" role="status" aria-label="Onboarding stage">
            {stageLine(mode, stage)}
          </p>
          {mode.stages.length > 1 && (
            <ol className="onboarding-stages" aria-label="All stages">
              {stageSteps(mode, stage).map((s) => (
                <li key={s.id} className={`onboarding-stage-${s.state}`} aria-current={s.state === "current" ? "step" : undefined}>
                  {s.name}
                </li>
              ))}
            </ol>
          )}
          <ol className="onboarding-chat" aria-label="Onboarding conversation">
            {messages.map((m, i) => (
              <li key={i} className={`onboarding-${m.role}`}>
                {m.content}
              </li>
            ))}
          </ol>
          {items.length > 0 && (
            <ul className="onboarding-proposals" aria-label="Proposals">
              {items.map((item) => (
                <ProposalCard
                  key={item.key}
                  item={item}
                  onAccept={(p, event) => void accept(item, p, event)}
                  onChange={(change) => update(item.key, change)}
                  onSendBack={() => void sendBack(item)}
                />
              ))}
            </ul>
          )}
          <textarea
            aria-label="Your message"
            rows={3}
            value={text}
            disabled={busy}
            onChange={(e) => setText(e.target.value)}
          />
          <div className="onboarding-actions">
            <button type="button" disabled={busy || text.trim() === "" || status?.state !== "ready"} onClick={() => void send()}>
              Send
            </button>
            {nextStage(mode, stage) !== null && (
              <button type="button" disabled={busy} onClick={advance}>
                Next stage
              </button>
            )}
            <button type="button" disabled={busy} onClick={() => void end("chat")}>
              Finish onboarding
            </button>
          </div>
          {busy && <p role="status">Thinking…</p>}
        </>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}

function ProposalCard({
  item,
  onAccept,
  onChange,
  onSendBack,
}: {
  item: Item;
  onAccept: (proposal: NodeProposal, event: string) => void;
  onChange: (change: Partial<Item>) => void;
  onSendBack: () => void;
}) {
  const p = item.proposal;
  const form = item.form;
  if (item.state === "editing" && form) {
    const set = (field: keyof ProposalForm) => (e: { target: { value: string } }) =>
      onChange({ form: { ...form, [field]: e.target.value } });
    return (
      <li className="onboarding-proposal" aria-label={`Proposal ${p.title}`}>
        <label>
          Title <input value={form.title} onChange={set("title")} />
        </label>
        <label>
          Label <input value={form.label} onChange={set("label")} />
        </label>
        <label>
          Hook <textarea rows={2} value={form.hook} onChange={set("hook")} />
        </label>
        <label>
          Traits, one per line <textarea rows={3} value={form.traits} onChange={set("traits")} />
        </label>
        <button type="button" disabled={form.title.trim() === ""} onClick={() => onAccept(proposalFromForm(form, p), "onboarding.accept-edited")}>
          Accept edited
        </button>
        <button type="button" onClick={() => onChange({ state: "open" })}>
          Cancel
        </button>
        {item.message && <p role="alert">{item.message}</p>}
      </li>
    );
  }
  return (
    <li className={`onboarding-proposal${item.state === "accepted" ? " accepted" : ""}`} aria-label={`Proposal ${p.title}`}>
      <strong>{p.title}</strong>
      {p.label && <span className="onboarding-label"> {p.label}</span>}
      {p.hook && <p>{p.hook}</p>}
      {p.traits.length > 0 && (
        <ul>
          {p.traits.map((t) => (
            <li key={t}>{t}</li>
          ))}
        </ul>
      )}
      {p.links.map((l) => (
        <p key={`${l.predicate}:${l.target}`} className="muted">
          → {linkText(l)}
        </p>
      ))}
      {item.state === "open" && (
        <div className="onboarding-actions">
          <button type="button" onClick={() => onAccept(p, "onboarding.accept")}>
            Accept
          </button>
          <button type="button" onClick={() => onChange({ state: "editing", form: formFromProposal(p), message: null })}>
            Edit
          </button>
          <button type="button" onClick={() => onChange({ state: "sendingBack", note: "", message: null })}>
            Send back
          </button>
        </div>
      )}
      {(item.state === "sendingBack" || item.state === "redoing") && (
        <div className="onboarding-actions">
          <input
            aria-label="Note"
            placeholder="What should change?"
            value={item.note ?? ""}
            disabled={item.state === "redoing"}
            onChange={(e) => onChange({ note: e.target.value })}
          />
          <button type="button" disabled={item.state === "redoing" || (item.note ?? "").trim() === ""} onClick={onSendBack}>
            Redo with note
          </button>
          <button type="button" disabled={item.state === "redoing"} onClick={() => onChange({ state: "open", message: null })}>
            Cancel
          </button>
          {item.state === "redoing" && <span role="status">Redoing…</span>}
        </div>
      )}
      {item.state === "accepted" && <p role="status">Accepted.</p>}
      {item.message && <p role={item.state === "accepted" ? "status" : "alert"}>{item.message}</p>}
    </li>
  );
}
