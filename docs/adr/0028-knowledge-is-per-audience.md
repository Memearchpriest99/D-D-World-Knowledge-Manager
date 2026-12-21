# Edges can be known by an Audience, not only canon or rumor

status: pending

Not built yet; planned after ADR 0026 (it does not depend on it; the order only follows the implementation plan). Amended 2026-12-21 after a design review.

Certainty (ADR 0004) is global. It says a fact is established or unconfirmed, not who knows it, and a DM Secret is per Node. Many Worlds turn on who knows what: only a ruling line knows where a relic is, the public knows six gods while a cult knows there were seven.

An Edge may name Audiences: Nodes (a Faction, a Person, a place) that know it. An Edge with no Audience is known to everyone in the World; one with Audiences is known only to them. Certainty stays independent, so a cult can hold a canon fact the public lacks, and the public can hold a rumor the cult knows is false. The canvas can show the World "as known to" a chosen Audience through a **View as** picker (below), and the assistant can answer "what does X know" from the same data. The DM always sees everything.

Audience applies to Edges only at first. DM Secrets stay free text, and their opt-in search rule (ADR 0012) is unchanged. Audience filtering is a separate, query-time filter and adds no embeddings.

Until then, model a belief as a Faction Node with a rumor Edge ("believes").

**Setting an Audience.** A "Known by" field in the Edge editor, with a Node picker that takes several Nodes, is the only manual way. Edges made from `@` mentions start with no Audience. An Edge with an Audience shows a small badge on the canvas.

**View as.** A picker beside the filter toggles, default "DM (everything)", working in Graph and Tree mode. The DM chooses whether Edges the Audience does not know are **hidden** or **ghosted** (the faded style of past and rumor Edges); the default is hidden, and the choice is remembered as an app preference, not per World. A small "N hidden" chip shows what was left out, and one click returns to everything. The same hidden-or-ghosted choice applies to the "as of a date" view (ADR 0031), and the two filters combine.

**Proposals.** A Proposal (session or World Agent) starts with no Audience. The model may add one only when the source text (a Session Log bullet or the DM's message) says explicitly who knows it, such as "only the cult knows this", and it must name a Node; if that Node does not exist, the Proposal also creates a Stub for it. The Audience shows as an editable field in the review, so the DM can change or clear it before accepting. The model never infers an Audience from tone or context.

**Deleting or merging an Audience** must never widen who knows an Edge. Deleting a Node that is an Edge's only Audience is refused until the Edge is given another Audience or cleared on purpose; "no Audience" is then a choice the DM makes, not a side effect.

**Visibility in a filtered view.** The audience filter applies before anything is shown or sent to the model, never as an instruction to the model. A Node appears "as known to" X when it has no Edges, or at least one Edge X knows. Its hook and traits are shown as they are, because Node text is not audience-scoped; a DM who needs a Node's text hidden uses a DM Secret. The assistant's 2-hop expansion (ADR 0027) applies the same filter when answering "what does X know".

**No inheritance.** Knowledge does not flow along containment or membership Edges. If a Faction knows a fact, its members do not unless they are named too. The containment loop check (ADR 0016) ignores Audiences.

**"Everyone" is the empty Audience**, not a Node. "Everyone except the cult" cannot be expressed yet.

## Known gaps

- Knowledge cannot change over time ("learned in session 12"). Edge since and until dates (ADR 0026) say when a fact is true, not when an Audience learned it, so this still waits for per-Edge versioning.
- A secret Era's DM Secret (ADR 0026) has no Audience.
- There is no Node merge in the engine yet, so "merging never widens who knows an Edge" has no rule behind it. When a merge is added, it must keep each Edge's Audiences and must never add a Node to them.
