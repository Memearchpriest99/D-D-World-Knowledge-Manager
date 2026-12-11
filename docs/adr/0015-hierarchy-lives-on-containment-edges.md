# Hierarchy lives on containment edges, not Labels

status: pending

Semantic zoom collapses children into parent hubs, but Labels carry no behaviour (ADR 0003), so hierarchy cannot be inferred from a "Town" or "City" Label. Instead each Edge has a containment flag, set by default on edges created via `Tab` child creation, and clustering follows containment edges only. A Node with no containment parent is a top-level hub.
