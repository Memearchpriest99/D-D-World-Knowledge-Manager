# A containment Edge points from the child to its container

status: pending

What is missing: the warning checks only a Node's first container, and Tree mode draws an untiered container in the same row as its child, not above it.

A containment Edge reads "child, located in or part of, container": its source is the contained Node and its target is the container ("Harasia located in The Sapphire Empire"). This matches how DMs write relationships and the examples in the README. `Tab` child creation therefore creates the new child as the source and the selected Node as the target, with the default Predicate "located in". Tree mode places the target above the source. This clarifies ADR 0015 and underlies the acyclic rule in ADR 0016. Existing Edges are not rewritten; the tier warning (ADR 0017) flags any that now read backwards.

## Known gaps

_Closed in H07: the "reverse direction" action exists (hardening decision 6, ticket H04, `reverse_edge` in `crates/world-engine/src/lib.rs`). "Located in" is the default Predicate and is editable by design, so that bullet is removed as a statement of the text, not a gap._
