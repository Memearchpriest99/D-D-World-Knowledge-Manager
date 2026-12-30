# Implementer brief

Shared preamble for test writers and implementers. Your task brief names your role, the ticket and the worktree; this file holds everything else.

- **Test writer**: write the tests only, from the spec. They are the contract, so name in your report every function, label and text they assume.
- **Implementer**: the tests are already committed. Make them pass and leave them as they are. When one looks wrong, stop and report it.

## Process

1. The worktree already exists, created by `scripts/new-worktree.sh`. Confirm it is your branch and based on the integration tip: `git merge-base HEAD <integration-branch>` must equal that branch's tip.
2. Do your role's part of red-green. With no separate test writer (a small fix), use the `tdd` skill and do both.
3. Commit in small logical commits. End every commit message with this exact line, whatever model you are (copy it as is, do not put your own model name in it):

   ```
   Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>
   ```

   The orchestrator's `scripts/check.sh` fails on any commit since `$INTEGRATION` (main when it is unset) that lacks it, merge commits included. The orchestrator sets `INTEGRATION` to the integration branch when it checks a ticket branch.
   A commit the DM writes by hand is not an agent commit: it carries the line `Authored-By: human` instead of the trailer, and the check exempts it unless the commit also names a Claude model. Do not use that line on an agent commit. The expected trailer can be overridden with `CHECK_TRAILER` (its default is the line above); the check's fix text prints both.
4. Merge the integration tip into your branch.
5. Run only fast scoped checks (see Slow CI seam), fix what they show, then report in the shape below.

Process steps for the whole spec (overlap check, review gate, worktree removal, the `RESULT:` line) are in `docs/agents/implement-spec.md`.

## Seams are pre-agreed

Do not ask the user to confirm seams. They are fixed:

- Engine behaviour: test the World Engine's public command interface against real temporary `.world` files (`crates/world-engine/tests/`).
- UI logic: pure-function tests in `tests/ui/`.
- Lore benchmark: the public operations of `crates/world-bench` over the fake backend.

Never set `DM_AI_REAL`: it loads real models on the one GPU, which only the orchestrator does.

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

## Slow CI seam: the main Claude runs it, you do not

Only the orchestrating (main) Claude runs `cargo test`, `scripts/check.sh` and `npm run e2e`. You write the tests, including e2e specs, and run only fast scoped checks:

- UI logic: `node --test tests/ui/<file>.test.ts`; typecheck: `npm run build` for `src/`, `npm run check:test-types` for `tests/`.
- Rust: `cargo check -p <crate>` and `cargo clippy -p <crate> --all-targets -- -D warnings` on the crates you touched.

Tests you wrote but could not run are reported as such. The orchestrator's first CI run is their first run, so write them with that in mind. When the orchestrator sends you a failure, follow `docs/agents/ui-failures.md`.

## Test hygiene

Bug-fix tickets are red-first: write the test that reproduces the bug, run it and see it fail, then fix the code. The report quotes the failing assertion from that run. Feature tickets list which tests were seen failing before the code existed.

In your report, name each test as red-first (you saw it fail), written after the code, or written but not run. Rust and e2e tests you cannot run are never red-first.

- Take expected values from the spec's own words, not from a ticket's summary of them. A test once pinned scoring one of three runs where the spec said their mean.
- A scan test that bans a word matches whole words (`curl` also matched `curly`) and walks subfolders (splitting a module broke a flat listing).
- When you implement a stub, remove the how-to notes and `#[expect(dead_code)]` written for it.
- Every serde type that crosses the Tauri wire is camelCase and is added to `crates/world-engine/tests/wire_names.rs`. A missing rename reads as `undefined` in the UI, and only e2e shows it.
- Define wire types in the engine. `scan.rs` forbids a serde type in `src-tauri/` for an engine value.
- A component mounted per list row reads no data of its own. Read shared data once in the parent (a hook such as `useCalendar`) and batch per-row reads into one command. One-per-row requests once sent about 1,200 requests for a 599-Edge Node and starved the canvas.
- e2e specs: seed the structure the mode draws (Tree draws containment only and opens on one level, so click All). Start from a fresh view; depend on an earlier selection only when it is the subject.
- Schema: extend the version that is still unreleased in place instead of adding one per ticket. Golden and frozen-fixture changes are deliberate and reviewed.

## Build cache

Rust builds are slow when cold. Before the first cargo command, run the `export CARGO_TARGET_DIR=...` line that `scripts/new-worktree.sh` printed, so all worktrees share one target directory. If your brief names another directory, use that one. When a check is piped through `tee` or `grep`, run `set -o pipefail` first so a failing check still fails.

## Removing worktrees

Remove a ticket worktree only after its agent's final report has been handed back. Never remove it on an interim notice such as "waiting on its own background work": that is not final. Removing it early makes the agent recreate it, and an empty locked folder is left behind.

To clear finished worktrees, run `scripts/clean-worktrees.sh --dry-run <integration-branch>` first, then the same command without `--dry-run`. It removes a worktree only when its branch is merged into the integration branch and strictly behind its tip (a worktree at the tip with no commits of its own is kept, since it may be in use), its tree is clean, it is not locked, and no running process has its path in its command line. It keeps every other worktree and prints why. Branches are never removed.

## Report

Keep it short, in this order:

1. Branch and commit list.
2. What changed, by file.
3. Which fast checks you ran, and the test note from Test hygiene (red-first, after the code, not run).
4. Judgement calls, and anything you could not verify.
