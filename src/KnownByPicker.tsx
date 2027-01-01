import { useEffect, useId, useRef, useState, type CSSProperties } from "react";
import {
  findNodeName,
  knowsName,
  pickerChoices,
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

// The Known by field itself (ADR 0034, amendment of 2026-12-30): Everyone, Only these or Nobody, and with Only these
// whether they are hiding it. It shows the choice it is given and reports every change to onChange, an unfinished one
// included; it saves nothing. `subject` names what it is for, such as "edge 7" or "secret 2". `sentence` is the line under
// the field. With `waits`, the checkboxes are left out until the field comes near the screen, and their room is kept.
export function KnownByChoice({
  subject,
  nodes,
  content,
  sentence,
  onChange,
  waits = false,
}: {
  subject: string;
  nodes: AudienceNode[];
  content: KnownByContent;
  sentence: string;
  onChange: (content: KnownByContent) => void;
  waits?: boolean;
}) {
  const [query, setQuery] = useState("");
  // One name per field: two fields with the same words must not share a radio group.
  const group = useId();
  // Only Only these lists Nodes, and every row of a long log has this field, so the list is worked out on demand.
  const choices = content.scope === "some" ? pickerChoices(nodes, content.knowerIds, query) : [];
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
  }, [waiting, content.scope === "some"]);

  return (
    <fieldset className="known-by">
      <legend>Known by</legend>
      <p className="known-by-summary">{sentence}</p>
      {SCOPES.map((scope) => (
        <label key={scope}>
          <input
            type="radio"
            name={group}
            aria-label={scopeName(scope, subject)}
            checked={content.scope === scope}
            onChange={() => onChange(withScope(content, scope))}
          />{" "}
          {scopeWords(scope)}
        </label>
      ))}
      {content.scope === "some" && (
        <>
          <label>
            <input
              type="checkbox"
              aria-label={hidingName(subject)}
              checked={content.beingHidden}
              onChange={(ev) => onChange(withBeingHidden(content, ev.target.checked))}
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
                    checked={content.knowerIds.includes(node.id)}
                    onChange={() => onChange(withKnower(content, node.id))}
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

// The Known by field of one Edge (ADR 0034, amendment of 2026-12-30). The boxes show what is saved. A choice that cannot
// be saved yet (Only these with nobody picked) is shown but not sent, and the field says why. `subject` names the Edge or
// secret, such as "edge 7" or "secret 2".
export function KnownByField({
  subject,
  nodes,
  knownBy,
  onSave,
  waits = false,
}: {
  subject: string;
  nodes: AudienceNode[];
  knownBy: Omit<KnownBy, "level">;
  onSave: (content: KnownByContent) => Promise<boolean>;
  waits?: boolean;
}) {
  // The choice the DM has made and that is not yet on screen as saved. It is dropped when the saved Known by reloads.
  const [draft, setDraft] = useState<KnownByContent | null>(null);
  // A reload with the same Known by keeps the unsaved choice; a different one drops it.
  const saved = useRef(knownBy);
  useEffect(() => {
    if (!sameKnownBy(saved.current, knownBy)) setDraft(null);
    saved.current = knownBy;
  }, [knownBy]);
  const shown = draft ?? contentOf(knownBy);

  async function change(next: KnownByContent) {
    setDraft(next);
    if (!isComplete(next)) return;
    if (!(await onSave(next))) setDraft(null);
  }

  return (
    <KnownByChoice
      subject={subject}
      nodes={nodes}
      content={shown}
      sentence={isComplete(shown) ? knownBySentence(knownBy) : PICK_SOMEONE}
      onChange={(next) => void change(next)}
      waits={waits}
    />
  );
}
