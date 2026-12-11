# Edges can be known by an Audience, not only canon or rumor

Not built yet; planned after the local AI work.

Certainty (ADR 0004) is global. It says a fact is established or unconfirmed, not who knows it, and a DM Secret is per Node. Many Worlds turn on who knows what: only a ruling line knows where a relic is, the public knows six gods while a cult knows there were seven.

An Edge may name Audiences: Nodes (a Faction, a Person, a place) that know it. An Edge with no Audience is known to everyone in the World; one with Audiences is known only to them. Certainty stays independent, so a cult can hold a canon fact the public lacks, and the public can hold a rumor the cult knows is false. The canvas can show the World "as known to" a chosen Audience, and the assistant can answer "what does X know" from the same data. The DM always sees everything.

Audience applies to Edges only at first. DM Secrets stay free text, and their opt-in search rule (ADR 0012) is unchanged. Audience filtering is a separate, query-time filter and adds no embeddings.

Until then, model a belief as a Faction Node with a rumor Edge ("believes").
