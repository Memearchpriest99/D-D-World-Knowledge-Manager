# Hierarchy lives on containment edges, not Labels

status: pending

What is missing: Tree mode places a child under the earliest container shown in its view (`TreeNode.parent_id`, `crates/world-engine/src/graph.rs`, ~L605), not under its first container as this ADR says. Either the ADR or the view must change.

Semantic zoom collapses children into parent hubs, but Labels carry no behaviour (ADR 0003), so hierarchy cannot be inferred from a "Town" or "City" Label. Instead each Edge has a containment flag. An Edge made by `Tab` child creation has it set by default; an Edge made any other way has it off. The direction of a containment Edge is child to container (ADR 0018). Clustering follows containment Edges only. A Node with no containment container is a top-level hub.

**One container for display.** A Node may have several containers (ADR 0016 allows a DAG). Semantic zoom and Tree mode place it under its first container: the target of its earliest current, canon containment Edge. Only current, canon containment Edges are structural: they place Nodes, cluster and take part in the loop rule (ADR 0016). A past containment Edge is history and a rumored one is hearsay, so neither places a Node; both may still be drawn as ghosted links. A Node whose only container Edges are past or rumored is a top-level hub.

**Deleting a container** leaves its children in place with no container from that Edge; a child with no other container becomes a top-level hub.

## Known gaps

- Tree mode with a focus Node places a child under the earliest container that is shown in that view (`TreeNode.parent_id` in `crates/world-engine/src/graph.rs`), not always its first container as this ADR says. Tier placement uses the earliest container overall. Either this ADR or the view must change; the code is not changed by H07.
