# Edges carry Time State and Certainty as separate fields

Instead of a single Active/Historical/Rumored enum, each Edge has `time` (current | past) and `certainty` (canon | rumor), because the two vary independently (e.g. "rumored to have been married to"). Flipping an Edge is an in-place update with no per-edge version history in v1; the Session Log records why it changed. True edge versioning is deferred alongside the calendar work (v1.5+, ADR 0021). Certainty says whether a fact is established, not who knows it; that is ADR 0023.
