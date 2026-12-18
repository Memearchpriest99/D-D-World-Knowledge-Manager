# Checkpoints are automatic, invisible and restored by time

status: pending

What is missing: the duplicate-identity rule is not built. A copied World file keeps the original's identity, and nothing gives the newer copy a new one (`crates/world-engine/src/checkpoint.rs`). A restore also does not mark the Node embedding vectors stale (`restore_checkpoint` copies the file over the World with no vector change). The rest of the decision is built and covered by `crates/world-engine/tests/checkpoints.rs`.

The DM never takes or names a backup. The engine takes a consistent full-file copy of the World (SQLite online backup) automatically: when a World is opened and has changed since its last checkpoint; before the next write once about 30 minutes have passed since the last checkpoint (checked on writes, so no background timer is needed); when the World is closed, either with its Close World control or by closing the app window with the X button, if it has changed since its last checkpoint (the app holds the window open just long enough to finish the copy); and before any upgrade or restore. The newest 20 are kept. Checkpoints live in the app-data folder keyed by a World identity stored in the file, so they survive the World file being moved. Restoring is "Restore an earlier version" from a list described by time and number of changes, and always checkpoints the current state first. This replaces the README's "snapshot on session log save plus manual snapshot", which does not suit autosave.

**World identity on copy.** If a World file is copied, both files carry one identity and would share and prune each other's Checkpoints. On open, the engine detects a duplicate (another World file recorded under the same identity at a different path) and gives the newer file a new identity.

**Failure.** A failed Checkpoint never blocks editing or closing the World. An upgrade or restore is refused if its pre-step Checkpoint cannot be taken. A restore marks every Node's embedding vectors stale (ADR 0012).

## Known gaps

- Retention is by count only (20). Each session adds about two Checkpoints plus one per 30 minutes of editing, so recovery reaches back only a few sessions. Keeping the oldest Checkpoint per day is an option not yet decided.
- Each Checkpoint is a full copy, and ADR 0012's vectors make it larger, so disk use of 20 copies is not stated.
