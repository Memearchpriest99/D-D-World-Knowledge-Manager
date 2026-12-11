# World Rules are Nodes that are always in the AI's context

status: pending

Not built yet; lands with the local AI work (Phase 3).

Retrieval (vector search, then a 2-hop expansion) reaches only Nodes near the question, so setting-wide premises such as "there is no spellcasting", "opposite elements never combine" or "one attuner per relic" would never reach the model, which would fill the gap with defaults from its training. A built-in Label `World Rules`, recognised by name like `Session Log` (ADR 0003), marks Nodes whose hook and traits are sent on every AI turn: each onboarding turn (ADR 0014), each lore assistant answer and each model-assisted session proposal (ADR 0009). Only the public text is sent; DM Secrets keep their opt-in (ADR 0012).

The pinned text has a fixed token budget set at implementation, so rules must be short, and the app warns when a World is over it.

The engine does not enforce a rule. A rule is text for the DM and the model, and an unmet rule is the DM's call, so "one attuner per relic" is a World Rule, not a constraint on Edges. This follows ADR 0003: structure stays free and rules live in prose.

**Details.**
- The pinned text is identical on every turn and placed at the start of the prompt, so the inference process can reuse its cache of it. A rule that is also retrieved by search is sent once.
- If the pinned text is over the budget, rules are included in a stable order (the DM's own order, then id) until the budget is full, and the rest are left out. The warning names the rules left out.
- The budget is set per VRAM class (ADR 0010), because tokens differ by model and the Small class has little context. It is measured with the active model's tokenizer.
- With the Secrets tickbox ticked (ADR 0012), a rule's DM Secrets are included like any other Node's. A rule marked `Needs detail` (ADR 0030) is marked provisional in the pinned text.
- On upgrading a World that already has a custom Label named `World Rules`, that Label becomes the built-in one and keeps its Nodes.

## Known gaps

- The per-class budget numbers depend on the context length ADR 0010 has not yet chosen.
