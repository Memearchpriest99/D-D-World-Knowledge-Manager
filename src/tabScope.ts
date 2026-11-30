// Decides whether a Tab keypress creates a child Node (ticket 10). Kept free of the DOM so the
// rule can be tested directly; Nodes.tsx works out where focus is and passes those flags in.
export interface TabContext {
  key: string;
  shiftKey: boolean;
  // Focus is in a text field, select or other editable element: Tab always behaves normally there.
  editing: boolean;
  // Focus is on the ego-graph canvas.
  onCanvas: boolean;
  // Focus is on a Node list item (or its selection button).
  onNodeItem: boolean;
  // Nothing is focused, so the key is going to the document body.
  onBody: boolean;
  nodeSelected: boolean;
  childOpen: boolean;
}

export function tabStartsChild(c: TabContext): boolean {
  return (
    c.key === "Tab" &&
    !c.shiftKey &&
    !c.editing &&
    c.nodeSelected &&
    !c.childOpen &&
    (c.onCanvas || c.onNodeItem || c.onBody)
  );
}
