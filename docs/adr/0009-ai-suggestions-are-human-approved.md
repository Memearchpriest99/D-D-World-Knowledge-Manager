# Canon changes from AI are suggestions the DM approves, never automatic

status: completed

Session Log processing is hybrid: mentions alone produce proposals by rule (new Edges between Nodes mentioned in the log's bullets, ending a mentioned Node's current Edges, and converting the log to a Historical Event), and when a local model is available it also proposes Predicates and Edge flips to past (Time State changes).

A new-Edge proposal is one per unordered Node pair, however many bullets mention the pair. It sits under the first bullet that mentions the pair and lists every bullet that mentions it as evidence. The Convert proposal is hidden once a Historical Event Node points "recorded in" at the log; that match ignores case, as does the match of the Label "Historical Event/War". Dismissals made under the old per-bullet fingerprint are not migrated, so those pairs are proposed once more. Every proposed change is shown as a one-click suggestion; nothing changes canon without the DM's click. The rule-based proposals work with or without a GPU (see ADR 0010).

## Known gaps

- Rules do not propose candidate Nodes; they only propose Edges between Nodes that are already mentioned.

_Closed in H07: the model-assisted proposals (Predicates and Time State flips) were built in Phase 3 (`crates/world-engine/src/session_ai.rs`), so the gap is removed._
