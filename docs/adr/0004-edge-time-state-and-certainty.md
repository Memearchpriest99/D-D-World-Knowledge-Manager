# Edges carry Time State and Certainty as separate fields

status: completed

Instead of a single Active/Historical/Rumored enum, each Edge has `time_state` (current | past) and `certainty` (canon | rumor), because the two vary independently (e.g. "rumored to have been married to"). Flipping an Edge is an in-place update with no per-edge version history in v1. The engine stores no reason or Session Log link for a flip; by convention the DM notes why in the Session Log text. True edge versioning is deferred alongside the calendar work (v1.5+, ADR 0021). Certainty says whether a fact is established, not who knows it; that is ADR 0023.
