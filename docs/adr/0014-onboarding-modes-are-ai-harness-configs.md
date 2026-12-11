# Top-Down, Bottom-Up and Conversational onboarding share one AI harness

status: pending

All three onboarding modes are AI-driven rather than static forms: each is the same harness around the local model, differing only in its system prompt and stage guidance. Their output is subject to ADR 0009 (proposed items are accepted, edited or sent back for a retry with a note, and are never written to the graph unapproved). The harness, not the model, owns a fixed stage list per mode and advances stages (the Conversational mode is a single open-ended stage), and each turn sends the model only the system prompt, the pinned World Rules (ADR 0027), the current stage, a compact summary of accepted graph content and the last few messages. The summary is built by the harness from accepted Nodes and Edges, not written by the model, and it leaves out DM Secrets unless the call's Secrets tickbox is ticked (ADR 0006, ADR 0012).

Onboarding needs a GPU (see ADR 0010). Without one, a new World is not left empty: the app creates the chosen mode's stage names as stub Nodes (a checklist the DM fills in by hand), so no model is needed. If the GPU or the inference process is lost mid-onboarding (ADR 0007), accepted items and the current stage are kept, AI is reported as unavailable, and the DM can continue by hand or resume once inference is restarted.

A retry for one proposed item is capped (three per item); after that the DM edits it by hand or rejects it.

## Known gaps

- The stage lists for the three modes are not written down. They are the content of the no-GPU stub checklist, so they need recording.
- "The last few messages" and the summary have no size budget. It depends on the context length ADR 0010 has not yet chosen, and the Small VRAM class is a 0.8B to 2B model.
