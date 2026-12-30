# Each Node has two embeddings: with and without DM Secrets

status: completed. To be undone by the amendment of ADR 0034 (DM, 2026-12-30): one index per Node over its full text, and no "include secrets" switch. Not built yet, so the text below is still what ships.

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

## Amendment (ADR 0034, secrets-and-knowers ticket 05)

- With the toggle on, keyword results also include `Secret` Nodes, by their title and hook. The sentence above holds only with the toggle off. DM Secret text and traits are still never searched by keyword.

## Known gaps

_Closed: search skips a stale vector until the Node is re-embedded, and a Checkpoint restore marks every vector stale (ticket 14). A test covers that DM Secrets reach the prompt context only with the toggle on._

- A Node with no DM Secrets still gets two vectors. Storing only the public one for it would halve that Node's cost.
