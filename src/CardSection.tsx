import type { ReactNode } from "react";

// A titled card section that folds. The heading holds the toggle, so the section keeps a level-3 heading.
// The body stays mounted when folded (hidden), so its data loads and its pending writes are not lost.
export function CardSection({
  id,
  title,
  open,
  onToggle,
  children,
}: {
  id: string;
  title: string;
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
}) {
  const bodyId = `card-section-${id}`;
  return (
    <section aria-label={title} className="card-section">
      <h3>
        <button type="button" className="card-section-toggle" aria-expanded={open} aria-controls={bodyId} onClick={onToggle}>
          {title}
        </button>
      </h3>
      <div id={bodyId} hidden={!open}>
        {children}
      </div>
    </section>
  );
}
