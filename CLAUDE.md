# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

A local-first, DM-only desktop app for D&D worldbuilding: lore is a temporal knowledge graph shown as a mind-map canvas, and session logs propose canon changes that the DM approves. The Rust engine in `crates/world-engine` holds all rules, `src-tauri/` is a thin Tauri shell, and the React UI is in `src/`.

## Where things are

- Specs and tickets: `.scratch/<feature>/`. Private and gitignored, so it may be absent in a clone.
- Decisions: `docs/adr/`. Vocabulary: `GLOSSARY.md`. Product overview: `README.md`. Where the README and an ADR disagree, the ADR wins.
- Process docs for agents: `docs/agents/` (implementer and reviewer briefs, issue tracker, triage labels, domain docs).
- Review judgement calls: `CODING_STANDARDS.md`.

## Before you start

- Create your worktree before any work: `scripts/new-worktree.sh <name>`.
- Only the main (orchestrating) Claude runs the slow CI seam: `cargo test`, `scripts/check.sh` and `npm run e2e`. Subagents write tests, run fast scoped checks and report what they could not run (`docs/agents/implementer.md`).
- Dev loop: grill-with-docs, to-spec, to-tickets, implement-spec (agents implement tickets, no CI), then loop (main runs the CI seam, agents fix failures) until green, then a code-review agent over the whole spec, then a retro agent updates standards and context files.
- Before cutting an integration branch, check the schema number on its base. Two branches that both bump it must be merged first.
- `scripts/check.sh` on a branch: set `INTEGRATION=<integration branch>` first. The commit-trailer step checks the commits since it, and unset means `main`. `scripts/new-worktree.sh` does not set it; it only reads it as the default base.
- UI checks: `npm run e2e` drives the real app. On failure, follow `docs/agents/ui-failures.md`.
- e2e runs must happen in the background and never appear on the user's screen. Always start them with `npm run e2e` (or `scripts/check.sh --e2e`), which runs the suite on a hidden Windows desktop. Never run `npx playwright test` directly or launch the app by hand for a test, and never set `E2E_SHOW_WINDOW` unless the user asks to watch a run.
- Only one e2e run at a time on this machine: worktrees can share the build folder, and a busy machine makes waits time out.
- Preview `.exe` for the user: `scripts/build-preview.sh "<label>"`. It builds, copies to the Desktop and deletes older previews, so only the newest stays.

## Commands

- `scripts/check.sh` runs everything (fmt, clippy `-D warnings`, cargo test, version check, UI tests, build, no-e2e-probe-in-prod check). Flags: `--fail-fast`, `--rust-only`, `--ui-only`, `--e2e`, `--e2e-affected`. Logs go to `target/check-logs/`.
- Affected e2e files only: `npm run e2e -- --affected` runs the specs that the changed paths need, from `tests/e2e/affected.json`; an unknown path runs the whole suite. `npm run e2e -- --affected --dry-run` prints the choice without starting anything. The full `--e2e` stays the gate.
- One Rust test file: `cargo test -p world-engine --test undo`. One test by name: add `-- <name>`.
- One UI test file: `node --test tests/ui/undo.test.ts` (`npm run test:ui` runs all; these are pure-logic tests of `src/*.ts` modules).
- Dev app: `npm run tauri:dev`. Frontend only: `npm run dev`. Typecheck + bundle: `npm run build`.

## Architecture

- `crates/world-engine` is the single owner of persistence and rules. One SQLite file per World (ADR 0002). On open, the graph is loaded into an in-memory cache keyed by the World's revision; every write bumps the revision, so the next query sees it (ADR 0008). All writes, including undo/redo, go through one shared write path (ADR 0020). Tests live in `crates/world-engine/tests/`.
- `crates/world-bench` is the lore benchmark (ADR 0033): a library and the `world-bench` CLI that measure the local models on invented Worlds. The app does not depend on it. `check`, `export` and `score` need no GPU; `run` and `sweep` load real models and need `DM_AI_REAL=1`. Only the main Claude runs those two, one at a time.
- `src-tauri/src/main.rs` only wraps engine functions as Tauri commands and owns window/close handling. Put no rules there.
- `src/` is React plus Cytoscape. Pure logic lives in plain `.ts` modules (`treeModel.ts`, `edgeFilter.ts`, `undo.ts`, ...) so it is testable under `tests/ui/`; components are the `.tsx` files. `src/e2eProbe.ts` exists only in e2e builds and must not reach the production bundle.
- AI features are local-only and every AI suggestion needs DM approval (ADRs 0006, 0009).
- Three promises to users (ADR 0006): no content leaves the machine, the only download source is the project's model release, and diagnostic bundles are never uploaded. Add no network call, download source or upload without an ADR and a change to the end-user agreement.

## Gotchas

- The project folder path contains spaces. Quote every path in shell loops and arguments.
- The host is Windows and shell commands run in Git Bash: use Unix syntax and forward slashes.
- Window close and Checkpoints (automatic copies, restore): read ADR 0019 before changing either.
- Commit trailers: agent commits end with `Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>` (`scripts/check-trailers.sh`). A commit the DM wrote by hand carries the line `Authored-By: human` instead, and the check exempts it unless it also names a Claude model. `CHECK_TRAILER` overrides the expected trailer. Agent commits must not use the human line.
- `Khazan.world` in the app-data folder is a test World you may use. Copy it to `Khazan.world.bak` before editing it, and never commit it.

## Agent skills

- Issue tracker: local markdown under `.scratch/`. See `docs/agents/issue-tracker.md`.
- Triage labels: the default vocabulary. See `docs/agents/triage-labels.md`.
- Domain docs: single context (`GLOSSARY.md`, `docs/adr/`). See `docs/agents/domain.md`.
