# One in-memory graph is the only traversal engine

status: completed

On world open the graph is loaded from SQLite into memory and cached per World, rebuilt when the World's revision changes (see the revision counter). A write is therefore visible to the next query without per-command sync code. The cache is also keyed on the World file's stamp (length and modification time), so a file replaced by a restore or a copy is reloaded even when its revision number happens to match; it holds at most 4 Worlds and drops the least recently used first. The canvas (ego-graph) uses it today, and GraphRAG traversal will. SQL is used only for persistence, full-text search and (once Phase 3 adds it) vector lookup, not recursive CTE traversal. At the target scale (200 to 10,000 nodes) this avoids maintaining two traversal implementations.

## Known gaps

- GraphRAG traversal and vector lookup do not exist yet (Phase 3).
