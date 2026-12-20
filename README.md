# DM World Knowledge Graph

A free, local-first worldbuilding and session-logging tool for Dungeon Masters. Instead of a sprawling wiki, your world is a **knowledge graph**: small, structured cards connected by named relationships, shown as a clutter-free mind map. Everything runs on your own machine, including the optional AI assistant, which uses a small local model on your GPU. No accounts, no subscriptions, no API keys.

> **Status:** v1 release candidate. All three roadmap phases are built, pinned World Rules (ADR 0027) included, and the full automated check passes. Before v1 is declared done: a clean-machine test of the installer and model download (see [docs/clean-machine-checklist.md](docs/clean-machine-checklist.md)), and a human UI/UX evaluation. Everything the automated suite cannot prove, tagged by what it needs, is listed in [docs/manual-checks.md](docs/manual-checks.md).

## Why

Wikis cause "wiki-fatigue" and blank-canvas paralysis: too much prose to write, nowhere to begin. This app keeps lore as short, atomic facts and relationships, helps you start with guided AI-assisted onboarding, and keeps the data clean enough that an assistant can answer questions about your world without inventing things.

## How a world is modelled

**Nodes** are index cards, not documents. Each has:

- a title and one or more **Labels** (Town, Faction, Person, Artifact, Session Log, or any label you create). Labels are free tags with no rules attached, so a Town can become a City at any time. Every Node keeps at least one Label; a Node created without one gets the built-in `Unsorted` Label. Custom Labels can be renamed and deleted, but built-in Labels cannot, and a Label still on Nodes can only be deleted after those Nodes are relabelled.
- a **one-line hook** (max 200 characters, a hard limit), used on hover-cards and as the search anchor
- **3–5 trait bullets** (a soft guideline)
- **DM secrets**, a separate section kept apart from the rest of the card

**Edges** are directed, named relationships: `King Aldric --[secretly funds]--> The Red Hand`. Each edge has two independent properties:

| Property | Values | Meaning |
|---|---|---|
| Time state | current, past | true now, or true once ("was married to") |
| Certainty | canon, rumor | established lore, or unconfirmed |

Typing `@Name` in any text field is the quickest way to create an edge: it links the two nodes with the default predicate **"is mentioned"**, which you can rename later to something meaningful. Mentions follow the node's internal ID, so renaming a node updates every mention. A mention makes its edge only when a save adds it; if you delete that edge by hand, it stays deleted until you add the mention again.

Containment edges ("located in", "part of") define the hierarchy used when you zoom out. Only a current, canon containment edge counts: a past or rumored one is drawn as a ghosted link and places nothing. A containment edge cannot close a loop, so a node can never be located inside something it contains.

Any edge can be reversed with **Reverse direction** on its action bar. It swaps the source and target and keeps the predicate, time state and certainty. A reversed mention edge is no longer a mention edge. Existing edges are not changed automatically; a containment edge that now points the wrong way across height tiers is flagged.

## The experience

**Onboarding.** With a GPU, a new world starts from one of three AI-guided modes; without one, it starts blank with a checklist of stage names (ADR 0014). The modes are: **Top-Down** (cosmology, magic, continents, kingdoms), **Bottom-Up** (a starting town, its economy, families, key NPCs), or **Conversational** (brain-dump and answer follow-ups). They share one engine and differ in their prompts and stages. Whatever the AI proposes appears as a proposal you can accept, edit by hand, or send back with a note ("make this a Faction") to redo just that item. Nothing enters your graph until you accept it.

**Canvas.** Clicking a node shows it with its 1–2 hop neighbours and fades the rest. Zooming out collapses children into their parent hub. Current edges look normal; past and rumored edges each have their own ghosted style so they are easy to tell apart, and filters let you show or hide them. The interface is keyboard-first: `Tab` spawns a connected child node, and `@` autocompletes existing nodes (showing labels and hook, since titles may repeat) or creates a stub on the fly. Stubs are listed so you can fill them in later. A Node the DM marks `Needs detail` (a built-in Label, ADR 0030) is listed beside them until the Label is removed.

**Session logs.** After a session, write short bullets with `@mentions`. The app turns them into one-click proposals: flip an edge to past, add a new edge, or convert the session into a permanent historical event. Mentions alone produce candidates; if the local model is available it also proposes predicates and flips. Nothing changes canon without your click.

**Safety.** Checkpoints are automatic and kept outside the World file: one is taken when a World opens (if it changed since its last Checkpoint), during long sessions (about every 30 minutes of editing), when it closes (Close World, or the window's X button) if it changed, and before any upgrade or restore. The newest 20 are kept. **Restore an earlier version** (in the World header) lists them by time and number of changes; restoring first keeps your current work as a Checkpoint, so restoring can itself be undone. There are no backup or save buttons. Undo and redo cover all graph edits within a session. Deleting a node asks for confirmation and tells you how many edges go with it.

## Local AI

- **Local only.** All generation and embedding happens on your GPU. Nothing is sent to a remote service.
- **GPU required for AI features.** The rest of the app (graph, cards, canvas, session logging) works on any machine.
- **VRAM-tiered models.** When a model loads, the app measures the free VRAM of the GPU you chose and picks the largest tier that fits a budget of the smaller of 4 GB and half of that free VRAM, so it can sit alongside other software. If no tier fits, AI features are unavailable.
- **Installed for you.** The installer sets up the app. On first launch the app detects your GPU and offers to download the matching backend and models from this project's own release assets; if your free VRAM later calls for a different model, the AI panel offers that download too. Once downloaded, everything works offline (ADR 0011). You never have to find or install a model yourself.
- **Apache-2.0 / MIT models only.** The project is Apache-2.0, and only equally permissive models are shipped.
- **Secrets are opt-in.** Each node gets two embeddings, one with DM secrets and one without. The assistant searches the public one unless you tick "include secrets" for that conversation (off by default, clearly marked when on).

### Models

The list lives in `data/ai/model-tiers.json` and can be updated without a new release; the measurements are in `docs/ai/model-tier-spike.md`. Footprints were measured with llama.cpp b12900 on both backends (CUDA and Vulkan) at a 4096-token context.

| Tier | Needs free VRAM | Generation model | Footprint (measured) |
|---|---|---|---|
| Small | about 3.9 GB | Qwen3.5-2B (Q4_K_M) | about 1.9 GB |
| Large | about 7.2 GB | Qwen3.5-4B (Q4_K_M) | about 3.6 GB |
| Embeddings (all tiers) | | Qwen3-Embedding-0.6B (Q5_K_M) | included above |

All of these are Apache-2.0 (ADR 0013). **Gemma 4** (also Apache-2.0) was considered, but its models do not fit the budget with an embedding model and context. This can be revisited as new releases arrive.

## Architecture

| Concern | Choice |
|---|---|
| Desktop shell | Tauri (Rust core, TypeScript UI) |
| Storage | One SQLite file per world (`.world`) holding the graph, full-text index (FTS5) and vectors (`sqlite-vec`). Move, back up or share a world by copying one file |
| Graph engine | One in-memory graph loaded from SQLite and kept in sync; used by both the canvas and retrieval |
| Canvas | Cytoscape.js |
| Local inference | Bundled llama.cpp (prebuilt binaries) in a separate process. Two backends: CUDA for NVIDIA GPUs (llama.cpp b12900, CUDA 13.5 build), which is preferred on NVIDIA when its self-test passes, and Vulkan for NVIDIA, AMD and Intel GPUs, the fallback. The CUDA files are not yet published with the model release, so a fresh install cannot download them until they are (ADR 0007). Metal is out of scope (no macOS support) |
| Retrieval | Vector search finds entry nodes, the in-memory graph expands 2 hops along current edges, and the result is formatted as compact `[subject] -> [predicate] -> [object]` triples plus hooks |

Worlds live in the OS app-data directory by default, and any `.world` file can be opened from anywhere. Reference images are stored as paths or URLs, never inside the file.

## Scope

**Not in v1:** map drawing or battlemaps, monster stat blocks and combat trackers, random name generators.

**Later (v1.5+):** custom calendars with in-universe dates and edge version history (ADR 0026); per-audience knowledge, meaning who knows an Edge (ADR 0028); maps as an image with Node pins (ADR 0029). For v1, use free-text era labels such as "Age of Ash".

## Roadmap

1. **Core data and canvas.** SQLite schema, open/save, index cards, `Tab` creation, `@mentions`, the 2-hop ego-graph.
2. **Time and sessions.** Time state and certainty filtering, rule-based session log proposals, checkpoints and restore, undo.
3. **Local AI.** The inference engine and installer, VRAM tiering, the three onboarding modes, model-assisted session proposals, the lore assistant, and pinned World Rules the model always sees (ADR 0027).

## License

Apache-2.0. See [LICENSE](LICENSE).

Bundled fonts (Nodesto Caps Condensed, CC BY-SA 4.0; Alegreya, SIL OFL 1.1) and their licence texts are in [docs/third-party-fonts.md](docs/third-party-fonts.md).
