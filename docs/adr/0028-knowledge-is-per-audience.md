# Edges can be known by an Audience, not only canon or rumor

status: built (audiences tickets 01 to 04). Edge Audiences (schema 16), the View as picker, the Proposal Audience and the close-out are built. Amended 2026-12-21 after a design review. Changed by the amendment of ADR 0034 (built): Known by is a stored choice, not a list.

Certainty (ADR 0004) is global. It says a fact is established or unconfirmed, not who knows it, and a secret text is per Node. Many Worlds turn on who knows what: only a ruling line knows where a relic is, the public knows six gods while a cult knows there were seven.

An Edge may name Audiences: Nodes (a Faction, a Person, a place) that know it. An Edge's Known by is Everyone, Only these (named Nodes) or Nobody, stored as a choice (ADR 0034); Only these is known only to those Nodes. Certainty stays independent, so a cult can hold a canon fact the public lacks, and the public can hold a rumor the cult knows is false. The canvas can show the World "as known to" a chosen Audience through a **View as** picker (below), and the assistant can answer "what does X know" from the same data. The DM always sees everything.

Nodes and secrets have Known by too (ADR 0034). Audience filtering is a separate, query-time filter and adds no embeddings.

Until then, model a belief as a Faction Node with a rumor Edge ("believes").

**Setting an Audience.** A "Known by" field in the Edge editor, with a Node picker that takes several Nodes, is the only manual way. Edges made from `@` mentions in public text start as Everyone; one made in a secret follows that secret (ADR 0034). An Edge with an Audience shows a small badge on the canvas.

**View as.** A picker beside the filter toggles, default "DM (everything)", working in Graph and Tree mode. The DM chooses whether Edges the Audience does not know are **hidden** or **ghosted** (the faded style of past and rumor Edges); the default is hidden, and the choice is remembered as an app preference, not per World. A small "N hidden" chip shows what was left out, and one click returns to everything. The same hidden-or-ghosted choice applies to the "as of a date" view (ADR 0031), and the two filters combine.

**Proposals.** A suggested Edge starts as Everyone when both ends are Public, otherwise with the knowers both ends share, or Nobody (ADR 0034). The model may add one only when the source text (a Session Log bullet or the DM's message) says explicitly who knows it, such as "only the cult knows this", and it must name a Node; if that Node does not exist, the Proposal also creates a Stub for it. The Audience shows as an editable field in the review, so the DM can change or clear it before accepting. The model never infers an Audience from tone or context.

**Deleting or merging an Audience** must never widen who knows an Edge. Deleting a Node that is an Edge's only Audience is no longer refused: the fact becomes known to nobody, and the confirmation says how many (ADR 0034). It still never widens.

**Visibility in a filtered view.** The audience filter applies before anything is shown or sent to the model, never as an instruction to the model. A Node appears "as known to" X when it has no Edges, or at least one Edge X knows. Its hook and traits are shown as they are, because Node text is not audience-scoped; a DM who needs a Node's text hidden sets the Node's own Known by (ADR 0034). The assistant's 2-hop expansion (ADR 0027) applies the same filter when answering "what does X know".

**No inheritance.** Knowledge does not flow along containment or membership Edges. If a Faction knows a fact, its members do not unless they are named too. The containment loop check (ADR 0016) ignores Audiences.

**Everyone, Only these and Nobody are stored** (ADR 0034). An empty list means nothing by itself. "Everyone except the cult" cannot be expressed yet.

## Known gaps

- Knowledge cannot change over time ("learned in session 12"). Edge since and until dates (ADR 0026) say when a fact is true, not when an Audience learned it, so this still waits for per-Edge versioning.
- A secret Era's secret text (ADR 0026) has no Audience.
- There is no Node merge in the engine yet, so "merging never widens who knows an Edge" has no rule behind it. When a merge is added, it must keep each Edge's Audiences and must never add a Node to them.

## Built beyond the text

Recorded at close-out (audiences ticket 04). Where this list and the text above differ, this list is what ships.

- **"N hidden" count** covers the whole World: Nodes and Edges the view leaves out, not only Edges.
- **The chip also clears the as-of date**: one click returns to everything, the date included.
- **Hide-or-ghost control** appears in both the View as picker and the as-of scrubber. The two share one app preference, and the engine's hidden set (`hidden_in_view`) drives ghosting for both filters, so the canvas fades what either filter leaves out.
- **Proposal Audience is checked against the notes.** The Audience's title must appear in the Session Log's own text, or the answer is rejected. A Proposal's Audience that names a Node not yet in the World creates its Stub at accept, in one undo step.
- **Known gap: merging.** There is no Node merge in the engine, so "merging never widens who knows an Edge" has no rule behind it yet. When a merge is added it must keep each Edge's Audiences and must never add a Node to them.
- **"What does X know" waits for the World Agent (ADR 0032).** The assistant does not answer it yet; the engine's audience filter is ready for it and applies the same rule (no inference, filter before the model sees anything).
