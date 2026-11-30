# CLAUDE.md

A local-first, DM-only desktop app for D&D worldbuilding: lore is a temporal knowledge graph shown as a mind-map canvas, and session logs propose canon changes that the DM approves. The Rust engine in `crates/world-engine` holds all rules, `src-tauri/` is a thin Tauri shell, and the React UI is in `src/`.

## Where things are

- Specs and tickets: `.scratch/<feature>/`. Private and gitignored, so it may be absent in a clone.
- Decisions: `docs/adr/`. Vocabulary: `GLOSSARY.md`. Product overview: `README.md`. Where the README and an ADR disagree, the ADR wins.
- Process docs for agents: `docs/agents/` (implementer and reviewer briefs, issue tracker, triage labels, domain docs).
- Review judgement calls: `CODING_STANDARDS.md`.

## Before you start

- Create your worktree before any work: `scripts/new-worktree.sh <name>`.
- Run `scripts/check.sh` before reporting done.
- UI checks: `npm run e2e` drives the real app. On failure, follow `docs/agents/ui-failures.md`.
- Preview `.exe` for the user: `scripts/build-preview.sh "<label>"`. It builds, copies to the Desktop and deletes older previews, so only the newest stays.

## Gotchas

- The project folder path contains spaces. Quote every path in shell loops and arguments.
- The host is Windows and shell commands run in Git Bash: use Unix syntax and forward slashes.
- Window close and Checkpoints (automatic copies, restore): read ADR 0019 before changing either.
- `Khazan.world` in the app-data folder is a test World you may use. Copy it to `Khazan.world.bak` before editing it, and never commit it.

## Agent skills

- Issue tracker: local markdown under `.scratch/`. See `docs/agents/issue-tracker.md`.
- Triage labels: the default vocabulary. See `docs/agents/triage-labels.md`.
- Domain docs: single context (`GLOSSARY.md`, `docs/adr/`). See `docs/agents/domain.md`.
