# Top-Down, Bottom-Up and Conversational onboarding share one AI harness

status: pending

All three onboarding modes are AI-driven rather than static forms: each is the same harness around the local model, differing only in its system prompt and stage guidance. Their output is subject to ADR 0009 (proposed items are accepted, edited or sent back for a retry with a note, and are never written to the graph unapproved). The harness, not the model, owns a fixed stage list per mode and advances stages (the Conversational mode is a single open-ended stage), and each turn sends the model only the system prompt, the current stage, a compact summary of accepted graph content and the last few messages. The cost is that onboarding needs a GPU (see ADR 0010); without a GPU the app offers a blank world and a plain checklist of stage names.
