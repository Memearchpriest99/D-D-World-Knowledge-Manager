import cytoscape from "cytoscape";
import { withBadge } from "./labelBlock";

// Reads one design token from tokens.css as the browser resolved it for the current scheme.
export function token(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(`--${name}`).trim();
}

// The Cytoscape stylesheet, drawn from the same tokens as the rest of the UI. Read when a graph
// is built; the canvas is rebuilt when the contrast preference changes.
export function graphStyle(): cytoscape.StylesheetStyle[] {
  const surface = token("surface");
  const content = token("content");
  const muted = token("content-muted");
  const node = token("node");
  const accent = token("accent");
  const edge = token("graph-edge");
  const danger = token("danger");
  return [
    {
      selector: "node",
      style: {
        label: "data(label)",
        "text-wrap": "wrap",
        "text-max-width": "110px",
        "font-family": token("font-body"),
        "font-size": 12,
        "text-valign": "bottom",
        "text-margin-y": 4,
        "text-outline-color": surface,
        "text-outline-width": 2,
        width: 24,
        height: 24,
        "background-color": node,
        color: content,
        "border-width": 1,
        "border-color": muted,
      },
    },
    {
      // The focus Node: accent fill with a double ring (border plus outline).
      selector: "node.focus",
      style: {
        width: 36,
        height: 36,
        "background-color": accent,
        "border-width": 2,
        "border-color": content,
        "outline-width": 2,
        "outline-color": accent,
        "outline-offset": 3,
        "font-weight": "bold",
      },
    },
    {
      selector: "edge",
      style: {
        width: 1.5,
        "line-color": edge,
        "target-arrow-shape": "triangle",
        "target-arrow-color": edge,
        "curve-style": "bezier",
        label: "data(label)",
        "font-family": token("font-body"),
        "font-size": 12,
        // Horizontal, wrapped, on a pill in the surface colour so the text stays readable over lines.
        "text-rotation": "none",
        "text-wrap": "wrap",
        "text-max-width": "120px",
        "text-valign": "center",
        "text-halign": "center",
        color: content,
        "text-background-color": surface,
        "text-background-opacity": 1,
        "text-background-shape": "roundrectangle",
        "text-background-padding": "4px",
      },
    },
    // Above the label threshold, Predicates are hidden until a Node is hovered or the view is zoomed in.
    { selector: "edge.hide-label", style: { "text-opacity": 0, "text-background-opacity": 0 } },
    { selector: "edge.hide-label.show-label", style: { "text-opacity": 1, "text-background-opacity": 1 } },
    // Edges at the Secret level: a fine dash, with "(secret)" in the label (edgeState.ts) so the mark is not colour alone. Before past
    // and rumor, so a rumored secret link stays dotted and a past one stays muted.
    { selector: "edge.secret", style: { "line-style": "dashed", "line-dash-pattern": [2, 4] } },
    // Edges known to some or to nobody (ADR 0034): a fine dash, with the level in brackets in the label. Also before past
    // and rumor, so a rumored or past one keeps its own style.
    { selector: "edge.little-known", style: { "line-style": "dashed", "line-dash-pattern": [1, 3] } },
    { selector: "edge.unknown", style: { "line-style": "dashed", "line-dash-pattern": [1, 3] } },
    // Past Edges: dashed and desaturated. Rumors: dotted, with a "?" in the label.
    { selector: "edge.past", style: { "line-style": "dashed", "line-color": muted, "target-arrow-color": muted, color: muted } },
    { selector: "edge.rumor", style: { "line-style": "dotted" } },
    // The selected Edge takes the accent colour, so the action bar's Edge is easy to find.
    { selector: "edge:selected", style: { width: 3, "line-color": accent, "target-arrow-color": accent } },
    // A Node not known to everyone (ADR 0034): a dotted outline, and its level in words on the canvas (secretNodes.ts).
    { selector: "node.not-public", style: { "border-width": 2, "border-style": "dotted" } as cytoscape.Css.Node },
    { selector: "node.far", style: { opacity: 0.35 } },
    { selector: "edge.far", style: { opacity: 0.3 } },
    // Ghosted by the "as of a date" view (ADR 0031): faded with a dashed outline and dashed line, so the cue is not colour alone.
    { selector: "node.as-of-ghost", style: { opacity: 0.3, "border-style": "dashed" } as cytoscape.Css.Node },
    { selector: "edge.as-of-ghost", style: { opacity: 0.3, "line-style": "dashed" } },
    // Hovering a dimmed Node restores it, with its neighbours and their Edges.
    { selector: "node.far.lit, edge.far.lit", style: { opacity: 1 } },
    // Semantic zoom (ADR 0015): folded Nodes are hidden, a hub says how many it holds, and a plain line stands in for
    // the Edges that left a folded Node.
    { selector: "node.folded, edge.folded", style: { display: "none" } },
    { selector: "node.hub", style: { label: "data(foldLabel)" } },
    { selector: "edge.fold-line", style: { "target-arrow-shape": "none", events: "no" } },
    // A Node that blocks a Label delete: a steady red ring and halo (no animation), plus a text badge (labelBlock.ts).
    {
      selector: "node.blocked",
      style: {
        "border-color": danger,
        "border-width": 3,
        "underlay-color": danger,
        "underlay-opacity": 0.4,
        "underlay-padding": 8,
        label: (ele: cytoscape.NodeSingular) => withBadge(ele.data("foldLabel") ?? ele.data("label"), true),
      } as cytoscape.Css.Node,
    },
  ];
}

// The tree-mode stylesheet: the graph style, with Nodes as plain circles (a lower-Tier container is a
// diamond with a "(!)" label, so the warning is not colour alone), grabbing off, and labels from the
// tree's own label text. Past and rumored links keep their ghosted line styles, as in graph mode.
export function treeStyle(): cytoscape.StylesheetStyle[] {
  return [
    ...graphStyle(),
    { selector: "node", style: { label: "data(label)", shape: "ellipse", grabbable: false } as cytoscape.Css.Node },
    { selector: "node.mismatch", style: { shape: "diamond", "border-width": 2 } as cytoscape.Css.Node },
    // Tree labels keep their "(!)" and "(+N more)" markers, so the badge is added to the tree text.
    {
      selector: "node.blocked",
      style: { label: (ele: cytoscape.NodeSingular) => withBadge(ele.data("label"), true) } as cytoscape.Css.Node,
    },
  ];
}

// Cytoscape reads a font-family when a style is set, and the bundled faces may still be loading then. Once the page's
// fonts have loaded, the stylesheet is set again so the canvas labels use the real face (ticket 09).
export function restyleWhenFontsLoad(cy: cytoscape.Core, style: () => cytoscape.StylesheetStyle[]): void {
  void document.fonts.ready.then(() => {
    if (!cy.destroyed()) cy.style(style());
  });
}

// Calls onChange when the contrast preference changes. The app has one dark scheme (ticket 09), so the colour
// scheme is not watched.
export function watchTheme(onChange: () => void): () => void {
  const queries = ["(prefers-contrast: more)"].map((q) => window.matchMedia(q));
  queries.forEach((mq) => mq.addEventListener("change", onChange));
  return () => queries.forEach((mq) => mq.removeEventListener("change", onChange));
}
