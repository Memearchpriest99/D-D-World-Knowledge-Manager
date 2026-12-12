# Implementer brief

Shared preamble for implementer subagents. Your task brief names the ticket and the worktree; this file holds everything else.

## Process

1. The worktree already exists, created by `scripts/new-worktree.sh`. Confirm it is your branch and based on the integration tip: `git merge-base HEAD <integration-branch>` must equal that branch's tip.
2. Use the `tdd` skill. Write a failing test, see it fail, then make it pass.
3. Commit in small logical commits.
4. Merge the integration tip into your branch.
5. Run `scripts/check.sh` and fix until it passes.
6. Report in the shape below.

## Seams are pre-agreed

Do not ask the user to confirm seams. They are fixed:

- Engine behaviour: test the World Engine's public command interface against real temporary `.world` files (`crates/world-engine/tests/`).
- UI logic: pure-function tests in `tests/ui/`.

## Where state lives

- One SQLite file per World is the source of truth (ADR 0002). The graph is an in-memory cache keyed by revision (ADR 0008).
- Every writing command goes through the shared write path in `crates/world-engine/src/undo.rs`. Undo is captured there (ADR 0020).
- The revision test table in `crates/world-engine/tests/revision.rs` lists each public command as Writes, Reads or NoWorldData. A new command goes in it.
- The World revision context in `src/WorldRevision.tsx`.

## UI checks

UI checks: `npm run e2e` drives the real app; do not launch it by hand. It runs in the background on a hidden desktop and must never appear on the user's screen, so never start the suite another way. Run only one e2e at a time on the machine. When it fails, follow `docs/agents/ui-failures.md`.

## Test hygiene

In your report, say which tests you wrote red first and saw fail, and which you wrote after the code. Do not describe a test as red-first unless you saw it fail.

## Build cache

Rust builds are slow when cold. Before the first cargo command, run the `export CARGO_TARGET_DIR=...` line that `scripts/new-worktree.sh` printed, so all worktrees share one target directory. When a check is piped through `tee` or `grep`, run `set -o pipefail` first so a failing check still fails.

## Report

Keep it short, in this order:

1. Branch and commit list.
2. What changed, by file.
3. `scripts/check.sh` result, and the red-first note from Test hygiene.
4. Judgement calls, and anything you could not verify.
