# Undo and redo are captured once, in the shared write path

status: completed

Every command that writes goes through one shared write path that records the row-level changes it made (before and after values, captured with triggers into a connection-local journal and then pushed onto an in-process undo stack for that World). Undo applies the inverse change set in a single transaction and bumps the revision; redo reapplies it. The stack is session-only (cleared when the World closes or is restored), repeated edits to one text field within a short pause are grouped into one step, and a command that touches many rows is one step. Because capture is generic, every existing and future writing command is undoable without per-command code; the revision-counter test that enumerates writing commands is extended to check undo for each.

Clarification (Phase 2): saved hop buttons are view preferences, not World content, so they are deliberately written outside the shared write path and are not undoable or counted in the World revision.

**What the journal captures.** Only World content tables. Derived data (the embedding vectors of ADR 0012), Checkpoints, view preferences and window state are outside the journal, so a background embedding job is never an undo step and undoing a Node edit never restores stale vectors. Undo relies on strict last-in, first-out order, so no background job may write World content; if one is ever added it must be journaled or be defined to conflict-check.

## Known gaps

- The undo stack has no memory cap (it is capped at 500 steps by count), and a bulk delete stores before-values for every row it touches.

_Closed in H07: the grouping pause exists (1.5 seconds, `GROUP_WINDOW_MS` in `crates/world-engine/src/undo.rs`) and a depth cap exists (500 steps, `UNDO_LIMIT`). Only the memory part of the gap above is still open._
