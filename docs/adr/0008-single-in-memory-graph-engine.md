# One in-memory graph is the only traversal engine

status: pending

On world open the graph is loaded from SQLite into memory and cached per World, rebuilt when the World's revision changes (see the revision counter). A write is therefore visible to the next query without per-command sync code. Both the canvas (ego-graph) and GraphRAG traversal use it; SQL is used only for persistence, full-text search and vector lookup, not recursive CTE traversal. At the target scale (200 to 10,000 nodes) this avoids maintaining two traversal implementations.
