# Canon changes from AI are suggestions the DM approves, never automatic

status: pending

Session Log processing is hybrid: mentions alone produce proposals by rule (new Edges between Nodes mentioned in one bullet, ending a mentioned Node's current Edges, and converting the log to a Historical Event), and when a local model is available it also proposes Predicates and Edge flips to past (Time State changes). Every proposed change is shown as a one-click suggestion; nothing changes canon without the DM's click. The rule-based proposals work with or without a GPU (see ADR 0010).

## Known gaps

- The model-assisted proposals (Predicates and Time State flips) are Phase 3 and not built.
- Rules do not propose candidate Nodes; they only propose Edges between Nodes that are already mentioned.
