# Top-Down, Bottom-Up and Conversational onboarding share one AI harness

status: superseded by ADR 0037 (onboarding is removed until Guides exist; the removal is built, so the code and data file named below are gone). Before that, superseded in part by ADR 0032 (onboarding modes become World Agent Guides: the harness, stage rules and data file carry over; the separate panel, "only right after Create World" and the unstored chat do not)

Pinned World Rules (ADR 0027) open each turn's system message. The three modes, stage lists in `data/onboarding/modes.json` and the one harness (`crates/inference/src/onboarding.rs`) are built.

All three onboarding modes are AI-driven rather than static forms: each is the same harness around the local model, differing only in its system prompt and stage guidance. Their output is subject to ADR 0009 (proposed items are accepted, edited or sent back for a retry with a note, and are never written to the graph unapproved). The harness, not the model, owns a fixed stage list per mode and advances stages (the Conversational mode is a single open-ended stage), and each turn sends the model only the system prompt, the pinned World Rules (ADR 0027), the current stage, a compact summary of accepted graph content and the last few messages. The cost is that onboarding needs a GPU (see ADR 0010); without a GPU the app offers a blank world and a plain checklist of stage names.

**Where it lives (ticket 06).** Modes, stage lists and every prompt are in `data/onboarding/modes.json`; a mode is added or a stage corrected there, without code changes. The harness is `inference::Onboarding` (`turn`, `redo`, `stage_after`). A Proposal is `world_engine::NodeProposal`: a Node with a Label, hook, traits and links to other Nodes by title. The model may link only to Nodes in the World or in the same reply; anything else is retried once (ADR 0022). Accepting is `accept_node_proposal`, one undo step that creates a new Label when needed and skips, and reports, links whose target is not in the World yet. The summary the model sees is `graph_summary(path, subset)`: titles, Labels, hooks and Edges, never traits or DM Secrets. The UI offers onboarding only right after Create World.

**Top-Down and Bottom-Up (ticket 07).** Both are entries in the data file, with draft stage lists (Top-Down: cosmology, magic, continents, kingdoms; Bottom-Up: starting town, economy, families, key NPCs) for the DM to correct there. The panel shows the stage line and every stage with the current one marked; only Next stage moves on, never a model reply. Tests read stage names from the data file, so correcting a list needs no test change.

## Known gaps

- Without a GPU, ADR 0010 and the Phase 3 build give a blank World plus a checklist of stage names. The README says "a new world never starts empty". Creating the stage names as stub Nodes instead would satisfy both; not decided.
- A retry for one proposed item is not capped (the DM can send it back repeatedly). A cap such as three per item, after which the DM edits by hand or rejects, is not decided.
- What happens to accepted items and the current stage if the GPU or inference process is lost mid-onboarding (ADR 0022 supervises and restarts the sidecar) has not been checked.
- "The last few messages" and the summary have no stated size budget.
