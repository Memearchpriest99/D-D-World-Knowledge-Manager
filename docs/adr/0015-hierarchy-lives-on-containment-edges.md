# Hierarchy lives on containment edges, not Labels

status: pending

Semantic zoom collapses children into parent hubs, but Labels carry no behaviour (ADR 0003), so hierarchy cannot be inferred from a "Town" or "City" Label. Instead each Edge has a containment flag. An Edge made by `Tab` child creation has it set by default; an Edge made any other way has it off. The direction of a containment Edge is child to container (ADR 0018). Clustering follows containment Edges only. A Node with no containment container is a top-level hub.

**One container for display.** A Node may have several containers (ADR 0016 allows a DAG). Semantic zoom and Tree mode place it under its first container: the target of its earliest current containment Edge. Only current, non-past Edges count for clustering; a past containment Edge is history and does not place a Node (ADR 0016).

**Deleting a container** leaves its children in place with no container from that Edge; a child with no other container becomes a top-level hub.

## Known gaps

- Whether a rumored containment Edge counts for clustering is undecided.
- The engine today picks the first container from all containment Edges, past ones included. It must be changed to match "current only".
