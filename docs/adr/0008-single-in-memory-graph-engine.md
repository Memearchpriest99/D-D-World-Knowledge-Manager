# One in-memory graph is the only traversal engine

On world open the graph is loaded from SQLite into memory and kept in sync on writes. Both the canvas (ego-graph) and GraphRAG traversal use it; SQL is used only for persistence, full-text search and vector lookup, not recursive CTE traversal. At the target scale (200 to 10,000 nodes) this avoids maintaining two traversal implementations.

Update (Phase 1.5): rather than being synced on every write, the graph is cached and rebuilt lazily when the World's revision changes (see the revision counter), which gives the same guarantee, a write is visible to the next query, without per-command sync code.
