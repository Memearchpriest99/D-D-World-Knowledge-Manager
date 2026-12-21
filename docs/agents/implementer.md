# Implementer brief

Shared preamble for implementer subagents. Your task brief names the ticket and the worktree; this file holds everything else.

## Process

1. The worktree already exists, created by `scripts/new-worktree.sh`. Confirm it is your branch and based on the integration tip: `git merge-base HEAD <integration-branch>` must equal that branch's tip.
2. Use the `tdd` skill. Write a failing test, see it fail, then make it pass.
3. Commit in small logical commits.
4. Merge the integration tip into your branch.
5. Run only fast scoped checks (see Slow CI seam), fix what they show, then report in the shape below.

## Seams are pre-agreed

Do not ask the user to confirm seams. They are fixed:

- Engine behaviour: test the World Engine's public command interface against real temporary `.world` files (`crates/world-engine/tests/`).
- UI logic: pure-function tests in `tests/ui/`.

## Where state lives

- One SQLite file per World is the source of truth (ADR 0002). The graph is an in-memory cache keyed by revision (ADR 0008).
- Every writing command goes through the shared write path in `crates/world-engine/src/undo.rs`. Undo is captured there (ADR 0020).
- The revision test table in `crates/world-engine/tests/revision.rs` lists each public command as Writes, Reads or NoWorldData. A new command goes in it.
- The World revision context in `src/WorldRevision.tsx`.

## Slow CI seam: the main Claude runs it, you do not

Only the orchestrating (main) Claude runs `cargo test`, `scripts/check.sh` and `npm run e2e`. You write the tests, including e2e specs, and run only fast scoped checks:

- UI logic: `node --test tests/ui/<file>.test.ts`; typecheck: `npm run build`.
- Rust: `cargo check -p <crate>` and `cargo clippy -p <crate> --all-targets -- -D warnings` on the crates you touched.

Tests you wrote but could not run are reported as such. The orchestrator's first CI run is their first run, so write them with that in mind. When the orchestrator sends you a failure, follow `docs/agents/ui-failures.md`.

## Test hygiene

Test first, as the `tdd` skill says. In your report, name each test as red-first (you saw it fail), written after the code, or written but not run. Rust and e2e tests you cannot run are never red-first.

- Every serde type that crosses the Tauri wire is camelCase and is added to `crates/world-engine/tests/wire_names.rs`. A missing rename reads as `undefined` in the UI, and only e2e shows it.
- Define wire types in the engine. `scan.rs` forbids a serde type in `src-tauri/` for an engine value.
- A component mounted per list row reads no data of its own. Read shared data once in the parent (a hook such as `useCalendar`) and batch per-row reads into one command. One-per-row requests once sent about 1,200 requests for a 599-Edge Node and starved the canvas.
- e2e specs: seed the structure the mode draws (Tree draws containment only and opens on one level, so click All). Start from a fresh view; depend on an earlier selection only when it is the subject.
- Schema: extend the version that is still unreleased in place instead of adding one per ticket. Golden and frozen-fixture changes are deliberate and reviewed.

## Build cache

Rust builds are slow when cold. Before the first cargo command, run the `export CARGO_TARGET_DIR=...` line that `scripts/new-worktree.sh` printed, so all worktrees share one target directory. When a check is piped through `tee` or `grep`, run `set -o pipefail` first so a failing check still fails.

## Report

Keep it short, in this order:

1. Branch and commit list.
2. What changed, by file.
3. Which fast checks you ran, and the test note from Test hygiene (red-first, after the code, not run).
4. Judgement calls, and anything you could not verify.
