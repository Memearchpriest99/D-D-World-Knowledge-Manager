import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import {
  STORAGE_KEY,
  clampWidths,
  dragTo,
  nudge,
  parseWidths,
  serializeWidths,
  type Edge,
  type PaneWidths,
} from "./paneLayout";

function loadWidths(): PaneWidths {
  try {
    return parseWidths(window.localStorage.getItem(STORAGE_KEY));
  } catch {
    return parseWidths(null);
  }
}

function saveWidths(widths: PaneWidths) {
  try {
    window.localStorage.setItem(STORAGE_KEY, serializeWidths(widths));
  } catch {
    // Storage can be unavailable; the layout then lasts for this run only.
  }
}

// The three panes with a draggable splitter between each pair. The layout is remembered between launches.
export function WorldPanes({ children }: { children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null);
  const [widths, setWidths] = useState<PaneWidths>(loadWidths);
  const widthsRef = useRef(widths);
  widthsRef.current = widths;
  const [dragging, setDragging] = useState<Edge | null>(null);

  const total = () => root.current?.clientWidth ?? window.innerWidth;

  const apply = useCallback((next: PaneWidths, persist: boolean) => {
    setWidths(next);
    if (persist) saveWidths(next);
  }, []);

  // A smaller window pulls the panes in so the canvas keeps its room. Not saved: the DM's choice stays.
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    const fit = () => setWidths((w) => {
      const next = clampWidths(w, el.clientWidth);
      return next.side === w.side && next.card === w.card ? w : next;
    });
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // The graph canvas only listens for window resizes, so tell it when its pane changed width.
  useEffect(() => {
    const frame = requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
    return () => cancelAnimationFrame(frame);
  }, [widths]);

  // While dragging, the pointer drives the width; releasing saves it.
  useEffect(() => {
    if (!dragging) return;
    const edge = dragging;
    function move(ev: PointerEvent) {
      const left = root.current?.getBoundingClientRect().left ?? 0;
      apply(dragTo(widthsRef.current, edge, ev.clientX - left, total()), false);
    }
    function end() {
      setDragging(null);
      saveWidths(widthsRef.current);
    }
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
    document.body.classList.add("pane-dragging");
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      document.body.classList.remove("pane-dragging");
    };
  }, [dragging, apply]);

  function splitter(edge: Edge, label: string) {
    const value = edge === "side" ? widths.side : widths.card;
    return (
      <div
        className={`pane-splitter pane-splitter-${edge}${dragging === edge ? " dragging" : ""}`}
        role="separator"
        aria-orientation="vertical"
        aria-label={label}
        aria-valuenow={value}
        tabIndex={0}
        onPointerDown={(ev) => {
          ev.preventDefault();
          setDragging(edge);
        }}
        onDoubleClick={() => apply(clampWidths({ ...widths, [edge]: edge === "side" ? 280 : 380 }, total(), edge), true)}
        onKeyDown={(ev) => {
          const next = nudge(widths, edge, ev.key, ev.shiftKey, total());
          if (next) {
            ev.preventDefault();
            apply(next, true);
          }
        }}
      />
    );
  }

  const style = { "--sidebar-width": `${widths.side}px`, "--card-width": `${widths.card}px` } as CSSProperties;
  return (
    <div className="world" ref={root} style={style}>
      {children}
      {splitter("side", "Resize sidebar")}
      {splitter("card", "Resize index card")}
    </div>
  );
}
