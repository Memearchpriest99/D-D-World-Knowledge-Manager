# Each Node has one embedding, over its full text

status: changed by the amendment of ADR 0034 (built, schema 19). It was: two embeddings, with and without DM Secrets.

Node vectors are built once per Node, over its title, Labels, hook, traits and secrets. Until schema 19 there were two: a public one without the secrets, and a full one with them, and the assistant searched the public one unless the DM ticked "include secrets". That was never needed: the DM is the only reader, so nothing is hidden from the DM or the AI. The upgrade kept the full vectors and dropped the public ones, so nothing was indexed again. The vector is regenerated in the background after a short idle debounce when a Node's content changes.

## Amendment (Phase 3 ticket 04)

- Stored in the World file in the derived table `node_vectors` (schema 10): 1024 dimensions, 32-bit floats, unit length, each tagged with the embedding model id and a sha256 of the text it was made from. A different model or text marks it stale. Labels are part of the text ("Type: ..."), and mentions read as the title they show.
- Vectors are derived data: storing one bumps no revision and records no undo step (ADR 0020); a Node delete removes them; Checkpoints copy them with the file (ADR 0019).
- The refresh runs at background priority, so foreground generation goes first. A Node is re-embedded once its text has been unchanged for about 5 seconds. Vectors stale when a World opens (none yet, or another model) are embedded at once and shown as a backfill.
- All tiers share one embedding model, so changing GPU or tier never re-embeds.
- When the embedding model is unavailable, or nothing is embedded yet, search falls back to keywords in titles and hooks (never traits or secrets), and the UI says so. Every Node can be found so, whatever its level.

