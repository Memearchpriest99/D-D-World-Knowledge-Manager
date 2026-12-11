# Each Node has two embeddings: with and without DM Secrets

status: pending

Node vectors are built twice: a public one from title + hook + traits, and a full one that also includes DM Secrets. Retrieval searches the public index unless the user ticks "include secrets" for that call (ADR 0006), so secrets cannot surface through semantic search by accident. The tickbox is off by default and applies to one call only; it does not carry across turns of a conversation. Both vectors are regenerated in the background after a short idle debounce when a Node's content changes. The cost is double the embedding work and storage, reduced by storing no separate full vector for a Node that has no DM Secrets (it reuses the public one).

**No window for stale vectors.** The debounce delays only the re-embedding, not the invalidation. Any change to a Node (edit, undo, redo, Checkpoint restore) marks both of its vectors stale at once, and a stale Node is left out of retrieval until re-embedded. Otherwise text moved from the public section into DM Secrets would still match through the old public vector.

**Index rows record the embedding model id**, so changing the embedding model marks every vector stale and triggers a re-embed.

**Ranking is not the only boundary.** Choosing the public index stops secrets influencing which Nodes are retrieved. The text of the retrieved Nodes that goes into the prompt must also omit DM Secrets unless the tickbox is ticked.

## Known gaps

- With no usable GPU (ADR 0010) embedding cannot run. Whether jobs queue until a GPU is available or are skipped is not decided.
- Where the vectors are stored in the World file, and whether exports or backups include them, is not specified.
