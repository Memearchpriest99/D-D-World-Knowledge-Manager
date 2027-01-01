// A domain term that explains itself in one line on hover or keyboard focus (ticket 08). The text comes from
// vocabulary.ts. The bubble is always in the DOM and linked with aria-describedby, so screen readers announce it
// on focus; it is hidden (not removed) when closed. Escape dismisses it without closing an enclosing dialog.
import { useId, useState, type KeyboardEvent, type ReactNode } from "react";
import { vocabHintName, vocabularyHint, type VocabTerm } from "./vocabulary";

// The trigger is a button named by its question ("What is a Hook?"), so a bare "?" is not its only name.
export function VocabHint({ term, className, children }: { term: VocabTerm; className?: string; children: ReactNode }) {
  return (
    <Hint name={vocabHintName(term)} text={vocabularyHint(term)} className={className}>
      {children}
    </Hint>
  );
}

/** A hint with its own name and text, such as a question about a badge. The same behaviour as a vocabulary hint. */
export function Hint({
  name,
  text,
  className,
  children,
}: {
  name: string;
  text: string;
  className?: string;
  children: ReactNode;
}) {
  const id = useId();
  const [open, setOpen] = useState(false);

  function onKeyDown(e: KeyboardEvent<HTMLSpanElement>) {
    if (e.key !== "Escape" || !open) return;
    e.preventDefault();
    e.stopPropagation();
    setOpen(false);
  }

  return (
    <span
      className={className ? `vocab-hint ${className}` : "vocab-hint"}
      role="button"
      aria-label={name}
      tabIndex={0}
      aria-describedby={id}
      onMouseEnter={() => setOpen(true)}
      onMouseLeave={() => setOpen(false)}
      onFocus={() => setOpen(true)}
      onBlur={() => setOpen(false)}
      onKeyDown={onKeyDown}
    >
      {children}
      <span role="tooltip" id={id} className="vocab-hint-bubble" hidden={!open}>
        {text}
      </span>
    </span>
  );
}
