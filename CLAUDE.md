# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Current state

Pre-implementation. `README.md` (public, committed) is the product/architecture overview; `GLOSSARY.md` defines the domain language and `docs/adr/` records the decisions. Both are gitignored along with all other `.md` files except `README.md`. Where the README and an ADR disagree, check the ADR. Use glossary terms (Label, Time State, Certainty, Proposal...) and add build/lint/test commands here once the project is scaffolded.

## Commands

- Install: `npm install`
- Engine tests (no UI needed): `cargo test --workspace`
- Frontend typecheck and build: `npm run build`
- Run the app in dev: `npm run tauri:dev`
- Production bundle: `npm run tauri:build`

Layout: Cargo workspace with `crates/world-engine` (library; all rules live here, tested through its public commands against a temp `.world` file) and `src-tauri` (thin Tauri shell that only converts types and errors). Frontend is Vite + React + TypeScript in `src/`. Rust-analyzer needs `rustup component add rust-analyzer`.

Work is tracked in `.scratch/<feature>/` (spec + numbered tickets with Status lines); implementation happens on branch `integration/phase-1`.

## What is being built

A local-first, DM-only D&D worldbuilding and session-logging desktop app. World lore is a temporal knowledge graph (not wiki pages), shown in a clutter-free mind-map canvas, and structured so a GraphRAG assistant can query it later.

## Key decisions (details in docs/adr/)

- Tauri shell; one SQLite file per world (graph + FTS5 + sqlite-vec); one in-memory graph as the only traversal engine (canvas and retrieval).
- Nodes are index cards with plain, user-extendable Labels (no per-label behaviour; only `Session Log` is special). Hierarchy for semantic zoom lives on containment-flagged edges.
- Edges have separate `time` (current|past) and `certainty` (canon|rumor); flips are in-place, no edge history in v1. `@mentions` create ordinary edges with default predicate "is mentioned"; mentions reference node IDs.
- All AI is local-only (bundled llama.cpp, Vulkan), GPU required for AI but not for the rest of the app. Model chosen from a data-file list by free VRAM; total GPU footprint (model + embeddings + KV cache) capped at 4 GB; Apache-2.0/MIT models only; models delivered by our installer from our own release assets (files < 2 GiB each).
- Two embeddings per node (with/without DM secrets); a per-conversation, default-off tickbox includes secrets.
- Onboarding modes (Top-Down, Bottom-Up, Conversational) share one AI harness; the harness owns stages, and the model sees only the prompt, current stage, a graph summary and recent messages. All AI output is a Proposal the DM accepts, edits or sends back for retry; nothing is written unapproved.
- Backups: full-file snapshot on session log save (keep 10). Undo is session-only.

## Scope guardrails

- Out of scope for v1: map/cartography tools, stat-block builders/combat trackers, procedural name generators.
- Deferred to v1.5+: custom calendar/date tracking (v1 uses sequential order or free-text era labels).
- Phases: (1) schema, file picker, index cards, Tab creation, @mentions, ego-graph; (2) onboarding wizards (top-down, bottom-up), temporal filtering, session-log canon updater; (3) conversational architect + GraphRAG assistant.

## Agent skills

### Issue tracker

Issues are tracked as local markdown under `.scratch/`. See `docs/agents/issue-tracker.md`.

### Triage labels

Default vocabulary (needs-triage, needs-info, ready-for-agent, ready-for-human, wontfix), recorded as a `Status:` line in each local issue file. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.
