# Each Node has two embeddings: with and without DM Secrets

status: pending

What is missing: a changed Node's stale vectors stay searchable until re-embedded. `semantic_search` (`crates/world-engine/src/embeddings.rs`, ~L252) reads every vector for the model and ignores staleness, so text moved into DM Secrets can still match through its old public vector. The intended rule (leave a stale Node out of retrieval) is not built.

Node vectors are built twice: a public one from title + hook + traits, and a full one that also includes DM Secrets. Retrieval searches the public index unless the user ticks "include secrets" for that call, so secrets cannot surface through semantic search by accident. Both are regenerated in the background after a short idle debounce when a Node's content changes. The cost is double the embedding work and storage.

## Amendment (Phase 3 ticket 04)

- Stored in the World file in the derived table `node_vectors` (schema 10): 1024 dimensions, 32-bit floats, unit length, each tagged with the embedding model id and a sha256 of the text it was made from. A different model or text marks it stale. Labels are part of both texts ("Type: ..."), and mentions read as the title they show.
- Vectors are derived data: storing one bumps no revision and records no undo step (ADR 0020); a Node delete removes them; Checkpoints copy them with the file (ADR 0019).
- The refresh runs at background priority, so foreground generation goes first. A Node is re-embedded once its text has been unchanged for about 5 seconds. Vectors stale when a World opens (none yet, or another model) are embedded at once and shown as a backfill.
- All tiers share one embedding model, so changing GPU or tier never re-embeds.
- When the embedding model is unavailable, or nothing is embedded yet, search falls back to keywords in titles and hooks (never traits or secrets), and the UI says so.

## Amendment (Phase 3 ticket 05)

- The lore assistant's "include secrets" toggle belongs to the conversation, not to each call. It is off when a conversation starts and the panel is marked while it is on. While on, retrieval searches the full index and the retrieved Nodes' DM Secrets go into the model's context.
- Earlier turns of a conversation go back to the model as history, except turns answered with secrets while secrets are now off, so turning the toggle off also keeps earlier secret answers out of the next prompt.
- Without AI the assistant gives keyword results over titles and hooks, which never read secrets whatever the toggle says.

## Known gaps

- A changed Node's old public vector stays in search until it is re-embedded (about 5 seconds after the last edit). Text moved from the public section into DM Secrets could therefore still match through the old public vector for that window. The intended rule is to mark both vectors stale at once on any change (edit, undo, redo, Checkpoint restore) and leave a stale Node out of retrieval until re-embedded; whether the implementation does so has not been checked.
- A Node with no DM Secrets still gets two vectors. Storing only the public one for it would halve that Node's cost.
- The text of retrieved Nodes that goes into the prompt must omit DM Secrets unless the conversation's toggle is on; this is stated above but has no dedicated test named in the tickets.
