import { useEffect, useRef, useState, type CSSProperties } from "react";
import {
  findNodeName,
  knowsName,
  pickerChoices,
  toggleAudience,
  type AudienceNode,
} from "./audiences";
import {
  contentOf,
  HIDING_WORDS,
  hidingName,
  isComplete,
  knownBySentence,
  PICK_SOMEONE,
  SCOPES,
  sameKnownBy,
  scopeName,
  scopeWords,
  withBeingHidden,
  withKnower,
  withScope,
  type KnownBy,
  type KnownByContent,
} from "./knownBy";

// How close to the screen a waiting list is filled in: about two window heights, so scrolling and Tab meet it filled.
const NEAR_SCREEN = "2000px";

// The Known by list of one secret or one Secret Node (ADR 0034). `subject` names which, such as "secret 2". Each Node is a
// native checkbox, so Tab and Space work from the keyboard with no extra handling. Several Nodes may be chosen. `summary`
// words the line under the picker for the chosen Nodes. Saving is the caller's job: onSave receives the whole new list and
// returns whether the engine accepted it. With `waits`, the checkboxes are left out until the picker comes near the screen,
// and their room is kept. A card with hundreds of Edges otherwise puts 50 checkboxes per Edge in the page at once.
export function KnownByPicker({
  subject,
  nodes,
  audiences,
  onSave,
  summary,
  waits = false,
}: {
  subject: string;
  nodes: AudienceNode[];
  audiences: AudienceNode[];
  onSave: (audienceIds: number[]) => Promise<boolean>;
  summary: (audiences: AudienceNode[]) => string;
  waits?: boolean;
}) {
  const [query, setQuery] = useState("");
  const selected = audiences.map((a) => a.id);
  const choices = pickerChoices(nodes, selected, query);
  const list = useRef<HTMLUListElement>(null);
  // Once filled in, a list stays, also when its row moves down past the first ones.
  const [reached, setReached] = useState(!waits);
  const waiting = waits && !reached;

  useEffect(() => {
    if (!waiting || !list.current) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) setReached(true);
      },
      // The card scrolls inside its own pane, which scrollMargin covers; rootMargin covers the stacked narrow layout.
      { rootMargin: NEAR_SCREEN, scrollMargin: NEAR_SCREEN },
    );
    observer.observe(list.current);
    return () => observer.disconnect();
  }, [waiting]);

  return (
    <fieldset className="known-by">
      <legend>Known by</legend>
      <p className="known-by-summary">{summary(audiences)}</p>
      <label>
        Find a Node for Known by
        <input
          type="search"
          aria-label={findNodeName(subject)}
          value={query}
          onChange={(ev) => setQuery(ev.target.value)}
        />
      </label>
      <ul
        ref={list}
        className={waiting ? "known-by-waiting" : undefined}
        style={waiting ? ({ "--choices": choices.length } as CSSProperties) : undefined}
      >
        {(waiting ? [] : choices).map((node) => (
          <li key={node.id}>
            <label>
              <input
                type="checkbox"
                aria-label={knowsName(node.title, subject)}
                checked={selected.includes(node.id)}
                onChange={() => void onSave(toggleAudience(selected, node.id))}
              />{" "}
              {node.title}
            </label>
          </li>
        ))}
      </ul>
    </fieldset>
  );
}

// The Known by field of one Edge (ADR 0034, amendment of 2026-12-30): Everyone, Only these or Nobody, and with Only these
// whether they are hiding it. The boxes show what is saved. A choice that cannot be saved yet (Only these with nobody
// picked) is shown but not sent, and the field says why. `subject` names the Edge or secret, such as "edge 7" or "secret 2".
export function KnownByField({
  subject,
  nodes,
  knownBy,
  onSave,
  waits = false,
}: {
  subject: string;
  nodes: AudienceNode[];
  knownBy: KnownBy;
  onSave: (content: KnownByContent) => Promise<boolean>;
  waits?: boolean;
}) {
  const [query, setQuery] = useState("");
  // The choice the DM has made and that is not yet on screen as saved. It is dropped when the saved Known by reloads.
  const [draft, setDraft] = useState<KnownByContent | null>(null);
  // A reload with the same Known by keeps the unsaved choice; a different one drops it.
  const saved = useRef(knownBy);
  useEffect(() => {
    if (!sameKnownBy(saved.current, knownBy)) setDraft(null);
    saved.current = knownBy;
  }, [knownBy]);
  const shown = draft ?? contentOf(knownBy);
  const complete = isComplete(shown);
  const choices = pickerChoices(nodes, shown.knowerIds, query);
  const list = useRef<HTMLUListElement>(null);
  const [reached, setReached] = useState(!waits);
  const waiting = waits && !reached;

  useEffect(() => {
    if (!waiting || !list.current) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) setReached(true);
      },
      { rootMargin: NEAR_SCREEN, scrollMargin: NEAR_SCREEN },
    );
    observer.observe(list.current);
    return () => observer.disconnect();
  }, [waiting, shown.scope === "some"]);

  async function change(next: KnownByContent) {
    setDraft(next);
    if (!isComplete(next)) return;
    if (!(await onSave(next))) setDraft(null);
  }

  return (
    <fieldset className="known-by">
      <legend>Known by</legend>
      <p className="known-by-summary">{complete ? knownBySentence(knownBy) : PICK_SOMEONE}</p>
      {SCOPES.map((scope) => (
        <label key={scope}>
          <input
            type="radio"
            name={`known-by ${subject}`}
            aria-label={scopeName(scope, subject)}
            checked={shown.scope === scope}
            onChange={() => void change(withScope(shown, scope))}
          />{" "}
          {scopeWords(scope)}
        </label>
      ))}
      {shown.scope === "some" && (
        <>
          <label>
            <input
              type="checkbox"
              aria-label={hidingName(subject)}
              checked={shown.beingHidden}
              onChange={(ev) => void change(withBeingHidden(shown, ev.target.checked))}
            />{" "}
            {HIDING_WORDS}
          </label>
          <label>
            Find a Node for Known by
            <input
              type="search"
              aria-label={findNodeName(subject)}
              value={query}
              onChange={(ev) => setQuery(ev.target.value)}
            />
          </label>
          <ul
            ref={list}
            className={waiting ? "known-by-waiting" : undefined}
            style={waiting ? ({ "--choices": choices.length } as CSSProperties) : undefined}
          >
            {(waiting ? [] : choices).map((node) => (
              <li key={node.id}>
                <label>
                  <input
                    type="checkbox"
                    aria-label={knowsName(node.title, subject)}
                    checked={shown.knowerIds.includes(node.id)}
                    onChange={() => void change(withKnower(shown, node.id))}
                  />{" "}
                  {node.title}
                </label>
              </li>
            ))}
          </ul>
        </>
      )}
    </fieldset>
  );
}
