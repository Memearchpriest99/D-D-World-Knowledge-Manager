# Implementer brief

Shared preamble for implementer subagents. Your task brief names the ticket and the worktree; this file holds everything else.

## Process

1. The worktree already exists, created by `scripts/new-worktree.sh`. Confirm it is your branch and based on the integration tip: `git merge-base HEAD <integration-branch>` must equal that branch's tip.
2. Use the `tdd` skill. Write a failing test, see it fail, then make it pass.
3. Commit in small logical commits. End every commit message with this exact line, whatever model you are (copy it as is, do not put your own model name in it):

   ```
   Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>
   ```

   `scripts/check.sh` fails on any commit since `$INTEGRATION` (main when it is unset) that lacks it, merge commits included. `scripts/new-worktree.sh` does not set `INTEGRATION`; it only reads it as the default base. Set it yourself on your ticket branch, to the integration branch, before each check.
   A commit the DM writes by hand is not an agent commit: it carries the line `Authored-By: human` instead of the trailer, and the check exempts it unless the commit also names a Claude model. Do not use that line on an agent commit. The expected trailer can be overridden with `CHECK_TRAILER` (its default is the line above); the check's fix text prints both.
4. Merge the integration tip into your branch.
5. Run `INTEGRATION=<integration branch> scripts/check.sh` and fix until it passes. The shell tests in `tests/scripts/` run as one step of it. A check run in the background (`scripts/run-check-bg.sh`) counts only when its output holds the `RESULT:` line, which is printed last; a completed notification without that line means the check is still running or died.
6. Report in the shape below.

Process steps for the whole spec (overlap check, review gate, worktree removal, the `RESULT:` line) are in `docs/agents/implement-spec.md`, the tracked copy of the implement-spec skill.

## Seams are pre-agreed

Do not ask the user to confirm seams. They are fixed:

- Engine behaviour: test the World Engine's public command interface against real temporary `.world` files (`crates/world-engine/tests/`).
- UI logic: pure-function tests in `tests/ui/`.

## Where state lives

- One SQLite file per World is the source of truth (ADR 0002). The graph is an in-memory cache keyed by revision (ADR 0008).
- Every writing command goes through the shared write path in `crates/world-engine/src/undo.rs`. Undo is captured there (ADR 0020).
- The revision test table in `crates/world-engine/tests/revision.rs` lists each public command as Writes, Reads or NoWorldData. A new command goes in it.
- The World revision context in `src/WorldRevision.tsx`.

## Schema migrations

Raising the World schema takes these steps and no others:

1. Bump `CURRENT_SCHEMA_VERSION` in `crates/world-engine/src/lib.rs` and add the upgrade step to the migration loop there.
2. Add `crates/world-engine/tests/schema_vN.rs` for the new step. It is the one test that names the new version.
3. Freeze a World at the old version: extend `frozen_world` in `crates/world-engine/tests/support/mod.rs` with the step that writes it.
4. Recapture the goldens with `GOLDEN_CAPTURE=1` (for example `crates/world-engine/tests/golden/world_info.json`, which records the version).
5. Nothing else. The guard (`crates/world-engine/tests/schema_guard.rs` and `tests/ui/schemaGuard.test.ts`) fails on any other hard-coded number and names the file and line. A line that must keep an old version (a frozen World, a Checkpoint copy from before an upgrade) takes the marker `schema-guard: frozen`.

## UI checks

UI checks: `npm run e2e` drives the real app; do not launch it by hand. It runs in the background on a hidden desktop and must never appear on the user's screen, so never start the suite another way. Run only one e2e at a time on the machine. When it fails, follow `docs/agents/ui-failures.md`.

## Test hygiene

Bug-fix tickets are red-first: write the test that reproduces the bug, run it and see it fail, then fix the code. The report quotes the failing assertion from that run. Feature tickets list which tests were seen failing before the code existed. Say which tests you wrote red first and saw fail, and which you wrote after the code. Do not describe a test as red-first unless you saw it fail.

## Build cache

Rust builds are slow when cold. Before the first cargo command, run the `export CARGO_TARGET_DIR=...` line that `scripts/new-worktree.sh` printed, so all worktrees share one target directory. When a check is piped through `tee` or `grep`, run `set -o pipefail` first so a failing check still fails.

## Removing worktrees

Remove a ticket worktree only after its agent's final report has been handed back. Never remove it on an interim notice such as "waiting on its own background work": that is not final. Removing it early makes the agent recreate it, and an empty locked folder is left behind.

To clear finished worktrees, run `scripts/clean-worktrees.sh --dry-run <integration-branch>` first, then the same command without `--dry-run`. It removes a worktree only when its branch is merged into the integration branch and strictly behind its tip (a worktree at the tip with no commits of its own is kept, since it may be in use), its tree is clean, it is not locked, and no running process has its path in its command line. It keeps every other worktree and prints why. Branches are never removed.

## Report

Keep it short, in this order:

1. Branch and commit list.
2. What changed, by file.
3. `scripts/check.sh` result, and the red-first note from Test hygiene.
4. Judgement calls, and anything you could not verify.
