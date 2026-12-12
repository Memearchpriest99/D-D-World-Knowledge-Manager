import type { ReactNode } from "react";

// Fit, zoom in and zoom out, shared by graph and tree mode: one group of icon buttons with accessible names
// and tooltips, so both canvases offer the same controls. Fit also re-lays out the Nodes, which is what
// the old Reset button did, so there is no separate Reset.
export function CanvasControls({
  disabled,
  onFit,
  onZoomIn,
  onZoomOut,
}: {
  disabled: boolean;
  onFit: () => void;
  onZoomIn: () => void;
  onZoomOut: () => void;
}) {
  return (
    <div role="group" aria-label="Canvas controls" className="canvas-controls">
      <IconButton label="Fit" tip="Fit: re-lay out the Nodes and fit them to the canvas" disabled={disabled} onClick={onFit}>
        <path d="M2 6V2h4M10 2h4v4M14 10v4h-4M6 14H2v-4" />
      </IconButton>
      <IconButton label="Zoom in" tip="Zoom in" disabled={disabled} onClick={onZoomIn}>
        <path d="M8 3v10M3 8h10" />
      </IconButton>
      <IconButton label="Zoom out" tip="Zoom out" disabled={disabled} onClick={onZoomOut}>
        <path d="M3 8h10" />
      </IconButton>
    </div>
  );
}

function IconButton({
  label,
  tip,
  disabled,
  onClick,
  children,
}: {
  label: string;
  tip: string;
  disabled: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button type="button" className="canvas-control" aria-label={label} title={tip} disabled={disabled} onClick={onClick}>
      <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
        {children}
      </svg>
    </button>
  );
}
